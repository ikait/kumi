package dev.pine

import android.net.Uri
import dev.pine.sample.NativeAction
import dev.pine.sample.PineNativeRendererSample

/** 章から取り出した注。[PineTextView.show] に渡すと、ルビ、リンク、縦中横を保って表示する。 */
class PineNote internal constructor(
    val id: String,
    /** 注がある章。章を指定せずに表示した本文から取り出した場合は null。 */
    val chapter: String?,
    /** 注の先頭の原文位置。 */
    val offset: Int,
    /** ルビの読みと書式を除いた本文。段落は改行で分ける。 */
    val text: String,
    internal val source: String,
) {
    val position: PinePosition? get() = chapter?.let { PinePosition(it, offset) }
}

/**
 * 注の参照に対応する注を探す。見つからなければ null。
 *
 * [reference] には onAction で受け取った注の識別子か、`notes.xhtml#n1` のようなリンク先を渡す。
 * 識別子だけなら、指定した章、後続の章、先行する章の順に探す。読み込めない章は飛ばす。
 * 組版を伴うため、章の多い文書では背景のスレッドで呼ぶ。
 */
fun PineDocument.note(reference: String, from: String): PineNote? {
    if (format != PineDocument.Format.XHTML || from !in chapters) return null
    return NoteFinder(chapters, from) { chapter -> chapter?.let { runCatching { sourceFor(it) }.getOrNull() } }
        .find(reference)
}

/** 参照の解決。章の本文は [load] で受け取り、差し替え済みの本文も同じ手順で探せるようにする。 */
internal class NoteFinder(
    private val chapters: List<String>,
    private val current: String?,
    private val load: (String?) -> String?,
) {
    sealed class Target {
        class Note(val note: PineNote) : Target()
        /** 注から本文の参照元へ戻るリンク。 */
        data object Back : Target()
    }

    private class Place(val chapters: List<String?>, val ids: List<String>)

    fun find(reference: String, markedOnly: Boolean = false): PineNote? {
        val place = locate(reference, everywhere = !markedOnly) ?: return null
        for (chapter in place.chapters) {
            val source = load(chapter) ?: continue
            for (id in place.ids) extract(id, chapter, source, markedOnly)?.let { return it }
        }
        return null
    }

    /** 普通のリンクは注と明記された要素へのものだけを注として扱う。目次や見出しへの移動はホストに残す。 */
    fun resolve(action: NativeAction): Target? {
        val reference = when (val kind = action.kind) {
            is NativeAction.Kind.Note -> kind.id
            is NativeAction.Kind.Link -> kind.target.takeIf { '#' in it && !SCHEME.containsMatchIn(it) } ?: return null
        }
        val source = load(current) ?: return null
        val marked = accepts(source, "probe=\"noteref\" at=\"${action.sourceStart}\"")
        find(reference, markedOnly = !marked)?.let { return Target.Note(it) }
        if (marked) return null
        val place = locate(reference, everywhere = false) ?: return null
        val back = place.chapters.any { chapter ->
            val text = load(chapter)
            text != null && place.ids.any { accepts(text, "probe=\"backlink\" note=\"${PineTextStyle.escape(it)}\"") }
        }
        return if (back) Target.Back else null
    }

    private fun locate(reference: String, everywhere: Boolean): Place? {
        val path = reference.substringBefore('#', "")
        val id = reference.substringAfter('#')
        if (id.isEmpty()) return null
        // href の識別子は百分率で符号化されることがある。
        val ids = listOf(id, Uri.decode(id)).distinct()
        if (path.isNotEmpty()) return chapterFor(path)?.let { Place(listOf(it), ids) }
        val index = chapters.indexOf(current)
        if (!everywhere || '#' in reference || index < 0) return Place(listOf(current), ids)
        return Place(chapters.drop(index) + chapters.take(index), ids)
    }

    /** リンク先のファイルに当たる章。章の識別子をファイルの場所とみなし、参照元からの相対指定も解決する。 */
    private fun chapterFor(link: String): String? {
        for (path in listOf(link, Uri.decode(link)).distinct()) {
            val parts = if (path.startsWith("/")) mutableListOf() else current.orEmpty().split('/').dropLast(1).toMutableList()
            for (part in path.split('/')) {
                if (part == "..") parts.removeLastOrNull() else if (part.isNotEmpty() && part != ".") parts.add(part)
            }
            listOf(parts.joinToString("/"), path).firstOrNull { it in chapters }?.let { return it }
        }
        return null
    }

    private fun <T> layout(source: String, query: String, style: String = "", read: (PineNativeRendererSample, Long) -> T): T? {
        val renderer = PineNativeRendererSample()
        val input = """<pine-source format="xhtml" $query style="$style"/>$source"""
        // 段落ごとに一行へ収まる幅で組み、行の違いを段落の違いとして読む。
        val handle = try {
            renderer.layoutSource(input.toByteArray(), PineNativeRendererSample.SOURCE_FORMAT_XHTML,
                WIDTH, 1_000f, PineNativeRendererSample.AndroidPaintHostShaper(1f))
        } catch (_: IllegalStateException) {
            // 当てはまる要素がない場合と、読み込めない章の場合に起きる。
            return null
        }
        if (handle == 0L) return null
        return try { read(renderer, handle) } finally { renderer.freeLayout(handle) }
    }

    private fun accepts(source: String, query: String) = layout(source, query) { _, _ -> true } == true

    private class Run(val start: Int, val text: String, val x: Float, val y: Float, val height: Float)

    private fun extract(id: String, chapter: String?, source: String, markedOnly: Boolean): PineNote? {
        val query = "note=\"${PineTextStyle.escape(id)}\"" + if (markedOnly) " note-type=\"required\"" else ""
        return layout(source, query, "writing-mode:horizontal-tb") { renderer, handle ->
            val bottom = renderer.contentHeight(handle) + 1
            val start = renderer.readingAnchor(handle, -1f, -1f, WIDTH + 1, bottom, -1, null)
            if (start < 0) return@layout null
            val runs = ArrayList<Run>()
            renderer.visitSelectionRuns(handle, -1f, -1f, WIDTH + 1, bottom) { from, _, text, x, y, _, height, _ ->
                runs.add(Run(from, text, x, y, height))
            }
            val text = StringBuilder()
            var line = Float.POSITIVE_INFINITY
            for (run in runs.sortedWith(compareBy({ it.start }, { it.x }))) {
                if (run.y + run.height / 2 > line) text.append('\n')
                line = maxOf(if (line.isInfinite()) run.y else line, run.y + run.height)
                text.append(run.text)
            }
            PineNote(id, chapter, start, text.toString(), source)
        }
    }

    private companion object {
        const val WIDTH = 1_000_000f
        val SCHEME = Regex("^[A-Za-z][A-Za-z0-9+.-]*:")
    }
}

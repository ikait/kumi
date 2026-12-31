package dev.kumi

import dev.kumi.sample.KumiNativeRendererSample

/**
 * 章をまたぐ通しページ。番号はすべて 0 始まり。
 *
 * 章ごとのページの原文範囲だけを持ち、本文の組版結果は表示中のビューが持つ。
 * 作成と差し替えは背景のスレッドで行える。差し替えの組版中も、ほかのスレッドから直前の結果を参照できる。
 * 使い終えたら [close] を呼ぶ。以後の操作は IllegalStateException になる。
 *
 * [width] と [height] は一ページの寸法（px）で、表示するビューと同じにする。[density] は displayMetrics の値。
 * 端末の文字サイズに合わせるときは [KumiTextStyle.resolvingSystemTextSize] の結果を渡し、設定が変わったら作り直す。
 * 全章を順に組版する。[style] の pageExtent は無視する。スレッドの割り込みには章の区切りで応じる。
 * EPUB では、表示できない章を一ページの案内に置き換え、理由を [failedChapters] に残す。
 * すべての章を表示できない場合は、最初の章の例外を投げる。
 */
class KumiBook(
    val document: KumiDocument,
    val style: KumiTextStyle = KumiTextStyle(),
    val width: Int,
    val height: Int,
    density: Float,
) : AutoCloseable {
    data class Page(
        /** 本の先頭から数えた番号。 */
        val number: Int,
        val numberInChapter: Int,
        /** ページの先頭にある原文の位置。 */
        val position: KumiPosition,
        val isVertical: Boolean,
    )

    /** 画面の左右に置くページの番号。空きは null。 */
    data class Spread(val left: Int?, val right: Int?)

    internal class Content(val page: Page, val source: String?, val revision: Int)
    private class Replacement(val source: String, val revision: Int)

    // 画面密度の下限は本文のビューと同じ。違う値で割ると改ページの位置がずれる。
    private val density = density.coerceAtLeast(1f)
    /** 番号と差し替え後の原文を、常に同じ時点の組で読み書きする。解放もこの中で行う。 */
    private val state = Any()
    /** 差し替えを呼び出し順に反映する。組版中も state は塞がない。 */
    private val replacement = Any()
    private val replaced = HashMap<Int, Replacement>()
    private val failures = LinkedHashMap<String, Exception>()
    private var index = 0L

    init {
        require(width > 0 && height > 0)
        // 本はビューを持たず、設定の変更も受け取れない。番号と表示の倍率が食い違わないよう、確定した値だけを使う。
        require(!style.followsSystemTextSize) { "resolvingSystemTextSize を先に呼んでください" }
        index = KumiBookIndex.create()
        try {
            document.chapters.forEachIndexed { number, chapter ->
                if (Thread.interrupted()) throw InterruptedException()
                check(KumiBookIndex.setChapter(index, number, layoutOrPlaceholder(number, chapter)))
            }
            if (failures.size == document.chapters.size) throw failures.values.first()
        } catch (error: Throwable) {
            close()
            throw error
        }
    }

    /** 表示できず、案内のページに置き換えた章と理由。[replaceChapter] に成功すると消える。 */
    val failedChapters: Map<String, Exception> get() = locked { LinkedHashMap(failures) }

    /** 外部の本では一章だけが壊れていることがあり、残りの章まで読めなくなるのを防ぐ。 */
    private fun layoutOrPlaceholder(number: Int, chapter: String): IntArray {
        val placeholder = document.placeholder ?: return layout(document.sourceFor(chapter))
        val error = try {
            val source = document.sourceFor(chapter)
            try {
                return layout(source)
            } catch (error: IllegalStateException) {
                error
            }
        } catch (error: KumiEpubException) {
            // ファイル自体を読めないときは、ほかの章も同じ理由で失敗する。
            if (error.reason == KumiEpubException.Reason.UNREADABLE) throw error
            error
        }
        return layout(placeholder).also {
            failures[chapter] = error
            replaced[number] = Replacement(placeholder, 1)
        }
    }

    val pageCount: Int get() = locked { KumiBookIndex.pageCount(it) }

    fun page(number: Int): Page? = locked { pageLocked(it, number) }

    /** 原文の位置を含むページ。本文のない章や、未知の章では null。 */
    fun pageNumber(at: KumiPosition): Int? = locked {
        KumiBookIndex.pageAt(it, document.chapters.indexOf(at.chapter), at.offset).takeIf { page -> page >= 0 }
    }

    /** 右綴じなら、番号の小さいページが画面の右に来る。先頭のページが縦書きの本を右綴じとみなす。 */
    val isRightBound: Boolean get() = page(0)?.isVertical ?: false

    /** 指定したページを含む見開き。綴じ方を省略すると [isRightBound] に従う。 */
    fun spread(containing: Int, rightBound: Boolean? = null): Spread? = locked {
        val right = rightBound ?: pageLocked(it, 0)?.isVertical ?: false
        KumiBookIndex.spread(it, containing, right)?.let { pages ->
            Spread(pages[0].takeIf { page -> page >= 0 }, pages[1].takeIf { page -> page >= 0 })
        }
    }

    /**
     * 一章だけを組み直し、後続の番号を更新する。以後の表示には [document] ではなく [source] を使う。
     * 失敗した場合は例外を投げ、番号も原文も直前のまま残す。
     */
    fun replaceChapter(chapter: String, source: String) {
        val number = document.chapters.indexOf(chapter)
        require(number >= 0)
        synchronized(replacement) {
            locked { }
            val pages = layout(source)
            // 組版の間に閉じられた場合は、解放済みの本に触れず例外にする。
            locked {
                check(KumiBookIndex.setChapter(it, number, pages))
                replaced[number] = Replacement(source, (replaced[number]?.revision ?: 0) + 1)
                failures.remove(chapter)
            }
        }
    }

    /** 繰り返し呼んでもよい。背景で組版中でも待たずに戻る。 */
    override fun close() = synchronized(state) {
        if (index != 0L) KumiBookIndex.free(index)
        index = 0L
    }

    /** 閉じ忘れた本の領域も回収する。 */
    protected fun finalize() = close()

    /** 差し替えた章の原文。差し替えていなければ null。 */
    internal fun sourceOf(chapter: String): String? = locked { replaced[document.chapters.indexOf(chapter)]?.source }

    internal fun content(number: Int): Content? = locked {
        val page = pageLocked(it, number) ?: return@locked null
        val current = replaced[document.chapters.indexOf(page.position.chapter)]
        Content(page, current?.source, current?.revision ?: 0)
    }

    internal fun pageStyle(vertical: Boolean) =
        style.copy(pageExtent = (if (vertical) width else height) / density)

    private fun layout(source: String): IntArray {
        // 書式の渡し方を表示と同じにしないと、改ページの位置がずれる。
        val (content, format) = style.copy(pageExtent = null).input(source, document.format.native)
        return KumiBookIndex.layoutPages(content.toByteArray(), format, width / density, height / density,
            KumiNativeRendererSample.AndroidPaintHostShaper(density))
    }

    private fun pageLocked(index: Long, number: Int): Page? {
        val value = KumiBookIndex.page(index, number) ?: return null
        return Page(number, value[1], KumiPosition(document.chapters[value[0]], value[2]), value[3] == 1)
    }

    private inline fun <T> locked(body: (Long) -> T): T = synchronized(state) {
        check(index != 0L) { "KumiBook is closed" }
        body(index)
    }
}

internal val KumiDocument.Format.native: Int
    get() = when (this) {
        KumiDocument.Format.TEXT -> KumiNativeRendererSample.SOURCE_FORMAT_PLAIN_TEXT
        KumiDocument.Format.MARKDOWN -> KumiNativeRendererSample.SOURCE_FORMAT_MARKDOWN
        KumiDocument.Format.XHTML -> KumiNativeRendererSample.SOURCE_FORMAT_XHTML
    }

/** C ABI の本。渡すポインターの有効性と排他は [KumiBook] が守る。 */
internal object KumiBookIndex {
    init {
        KumiNativeRendererSample().validateAbiVersion()
    }

    external fun create(): Long
    external fun free(book: Long)
    external fun layoutPages(content: ByteArray, format: Int, width: Float, height: Float,
                             host: KumiNativeRendererSample.HostShaper): IntArray
    external fun setChapter(book: Long, chapter: Int, pages: IntArray): Boolean
    external fun pageCount(book: Long): Int
    external fun page(book: Long, number: Int): IntArray?
    external fun pageAt(book: Long, chapter: Int, offset: Int): Int
    external fun spread(book: Long, number: Int, rightBound: Boolean): IntArray?
}

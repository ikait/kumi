package dev.pine.aozora

import android.graphics.RectF
import java.net.URI
import java.util.Locale

/** 画像の画素数、または組版の dp での大きさ。 */
data class ImageSize(val width: Float, val height: Float)

/** 本文の途中にある挿絵。start と length は区間の原文での img タグの範囲（コードポイント数）。 */
data class Illustration(
    val url: String,
    val alt: String,
    /** HTML に書かれた大きさ。書かれていなければ null。 */
    val size: ImageSize?,
    /** 数式や梵字のような、文の途中に文字として並ぶ小さな画像。 */
    val inline: Boolean,
    val start: Int,
    val length: Int,
) {
    /** 代替テキストを収める枠を確保できない大きさ。取得できないときは本文の文字に置き換える。 */
    val small get() = size?.let(::isSmall) ?: false

    companion object {
        // 作品ファイルの置き場所だけを許す。URL 全体を照合し、別のホストやポート、利用者情報、問い合わせ文字列を除く。
        private val address = Regex(
            """https://www\.aozora\.gr\.jp/cards/[0-9]+/files/[0-9A-Za-z_-][0-9A-Za-z_.-]*\.(png|jpe?g|gif)""",
            RegexOption.IGNORE_CASE)

        fun isSmall(size: ImageSize) = maxOf(size.width, size.height) <= 64
        fun allows(url: String) = address.matches(url)

        fun resolve(source: String, base: String?): String? = runCatching {
            URI(requireNotNull(base)).resolve(URI(source)).normalize().toString()
        }.getOrNull()?.takeIf(::allows)
    }
}

/** 取得して分かったこと。組版に影響するものだけを持つ。 */
data class IllustrationShapes(
    /** HTML に大きさがないか、縦横比が違っていた画像の実際の大きさ。 */
    val sizes: Map<String, ImageSize> = emptyMap(),
    /** 取得できず、本文に代替テキストを置く小さな画像。 */
    val missing: Set<String> = emptySet(),
)

/**
 * 組版に渡す枠と、枠の中で画像を描く位置（dp）。
 *
 * SDK の組版は、段落の外の画像を行の長さいっぱいまで広げ、文中の画像を行の高さに合わせる。小さな画像を拡大せず
 * 中央に置くため、余白を含めた枠の大きさを組版に渡し、画像は枠の中に元の縦横比で描く。
 */
data class IllustrationBox(
    /** img の width と height に書く値。 */
    val declared: ImageSize,
    /** 画面に表示される枠。 */
    val size: ImageSize,
    val image: RectF,
) {
    companion object {
        // 大きさが分かるまでの仮の枠。
        val unknown = ImageSize(240f, 180f)
        private const val MARGIN = 10f

        fun of(illustration: Illustration, natural: ImageSize, format: BookViewport.Format): IllustrationBox {
            val vertical = format.vertical
            if (illustration.inline) {
                val line = format.fontSize * (format.style.lineHeight ?: 1.75f)
                // 底本の画像は本文が 16 ピクセルの画面に合わせてあるので、文字の大きさに比例させる。
                val scale = minOf(format.fontSize / 16, line / (if (vertical) natural.width else natural.height))
                val image = ImageSize(natural.width * scale, natural.height * scale)
                val advance = (if (vertical) image.height else image.width) + 2
                // 縦書きの文中の画像は、幅と高さの比を「進む長さと行の高さ」の比として扱う。
                val declared = ImageSize(advance, line)
                val size = if (vertical) ImageSize(line, advance) else declared
                return IllustrationBox(declared, size, center(image, size))
            }
            // 図の後に続く説明文が次のページに分かれにくいよう、一画面の一部を残す。
            val depth = format.extent / format.density * 0.85f - 2 * MARGIN
            val line = (if (vertical) format.height else format.textWidth) / format.density
            val scale = minOf(1f, (if (vertical) depth else line) / natural.width,
                (if (vertical) line else depth) / natural.height)
            val image = ImageSize(natural.width * scale, natural.height * scale)
            val size = if (vertical) ImageSize(image.width + 2 * MARGIN, line) else ImageSize(line, image.height + 2 * MARGIN)
            return IllustrationBox(size, size, center(image, size))
        }

        private fun center(image: ImageSize, box: ImageSize): RectF {
            val x = (box.width - image.width) / 2
            val y = (box.height - image.height) / 2
            return RectF(x, y, x + image.width, y + image.height)
        }
    }
}

/** 表示する書式に合わせた本文と、各区間の画像。画像は組版が付ける番号の順に並ぶ。 */
class IllustratedText(content: BookContent, format: BookViewport.Format, shapes: IllustrationShapes) {
    data class Item(val illustration: Illustration, val box: IllustrationBox)

    val items = List(content.sections.size) { mutableListOf<Item>() }
    /** 各区間を測るのに必要な幅（dp）。縦書きの組版は、表示領域より広い画像を縮めるため。 */
    val widths = FloatArray(content.sections.size) { 1f }
    val sections = content.sections.mapIndexed { index, source ->
        val illustrations = content.illustrations[index] ?: return@mapIndexed source
        buildString {
            var cursor = 0
            var offset = 0
            for (item in illustrations) {
                val start = source.offsetByCodePoints(cursor, item.start - offset)
                append(source, cursor, start)
                cursor = source.offsetByCodePoints(start, item.length)
                offset = item.start + item.length
                if (item.small && item.url in shapes.missing) {
                    append(text(item))
                    continue
                }
                val box = IllustrationBox.of(item, shapes.sizes[item.url] ?: item.size ?: IllustrationBox.unknown, format)
                append(tag(item.alt, box.declared))
                items[index].add(Item(item, box))
                if (!item.inline) widths[index] = maxOf(widths[index], box.size.width)
            }
            append(source, cursor, source.length)
        }
    }

    companion object {
        // 画像が届いて大きさが変わっても後ろの原文位置が動かないよう、数字の桁数を固定する。
        fun tag(alt: String, size: ImageSize): String {
            val numbers = String.format(Locale.ROOT, "width=\"%08.2f\" height=\"%08.2f\"",
                minOf(size.width, 99999f), minOf(size.height, 99999f))
            return "<img alt=\"${escape(alt).replace("\"", "&quot;")}\" $numbers/>"
        }

        // 同じ理由で、代替テキストに置き換えるときも開始タグの空白で長さを揃える。
        private fun text(item: Illustration): String {
            val name = if (item.inline) "span" else "p"
            val end = ">${if (item.alt.isEmpty()) "［図］" else escape(item.alt)}</$name>"
            val space = item.length - name.length - 1 - end.codePointCount(0, end.length)
            return "<$name" + " ".repeat(maxOf(0, space)) + end
        }

        fun escape(text: String) = text.replace("&", "&amp;").replace("<", "&lt;").replace(">", "&gt;")
    }
}

/** 以前の版と原文が違う部分。保存する読書位置は以前の版の数え方のままにして、表示するときに変換する。 */
data class SourceEdit(val start: Int, val length: Int, val oldStart: Int, val oldLength: Int)

fun List<SourceEdit>.current(old: Int): Int {
    val edit = lastOrNull { it.oldStart <= old } ?: return old
    val rest = old - edit.oldStart - edit.oldLength
    if (rest < 0) return edit.start
    val end = edit.start + edit.length
    return end + minOf(rest, Int.MAX_VALUE - end)
}

fun List<SourceEdit>.old(current: Int): Int {
    val edit = lastOrNull { it.start < current } ?: return current
    val rest = current - edit.start - edit.length
    return if (rest < 0) edit.oldStart else edit.oldStart + edit.oldLength + rest
}

/** 一区間分の原文を組み立てながら、以前の版との違いを記録する。 */
class SectionBuilder {
    /** range は行の中で代替テキストが占める範囲（UTF-16 の位置）。 */
    data class Figure(val range: IntRange, val url: String, val alt: String, val size: ImageSize?)

    private val body = StringBuilder()
    val edits = mutableListOf<SourceEdit>()
    val illustrations = mutableListOf<Illustration>()
    var offset = HEAD.length
        private set
    private var removed = 0
    val isEmpty get() = body.isEmpty()
    val source get() = "$HEAD$body</body></html>"

    fun append(text: String) {
        body.append(text)
        offset += text.codePointCount(0, text.length)
    }

    fun replace(old: Int, text: String) {
        val count = text.codePointCount(0, text.length)
        if (old == 0 && count == 0) return
        edits.add(SourceEdit(offset, count, offset + removed, old))
        removed += old - count
        append(text)
    }

    /** 以前の版は画像の代わりに代替テキストを段落に入れていた。line はその形の一行。 */
    fun paragraph(line: String, figures: List<Figure>) {
        if (figures.isEmpty()) return append("<p>$line</p>")
        fun blank(text: String) = text.all { it.isWhitespace() || it == '\u00a0' }
        var end = 0
        val gaps = figures.map { figure -> line.substring(end, figure.range.first).also { end = figure.range.last + 1 } } +
            line.substring(end)
        val hasText = !gaps.all(::blank)
        val inline = figures.map { hasText && (it.size?.let(Illustration::isSmall) ?: false) }
        // 代替テキストが空の画像だけの行は、以前の版では段落にならなかった。
        val open = if (line.isEmpty()) 0 else 3
        val close = if (line.isEmpty()) 0 else 4
        fun add(index: Int, inline: Boolean) {
            val figure = figures[index]
            val tag = IllustratedText.tag(figure.alt, figure.size ?: IllustrationBox.unknown)
            illustrations.add(Illustration(figure.url, figure.alt, figure.size, inline, offset, tag.codePointCount(0, tag.length)))
            replace(line.codePointCount(figure.range.first, figure.range.last + 1), tag)
        }
        var first = 0
        while (first < gaps.size) {
            // 大きな画像は段落の外に置く。その前後の文は別の段落に分ける。
            val last = (first until figures.size).firstOrNull { !inline[it] } ?: figures.size
            val oldOpen = if (first == 0) open else 0
            val oldClose = if (last == figures.size) close else 0
            if (first == last && blank(gaps[first])) {
                replace(oldOpen + gaps[first].codePointCount(0, gaps[first].length) + oldClose, "")
            } else {
                if (oldOpen > 0) append("<p>") else replace(0, "<p>")
                for (index in first..last) {
                    append(gaps[index])
                    if (index < last) add(index, true)
                }
                if (oldClose > 0) append("</p>") else replace(0, "</p>")
            }
            if (last < figures.size) add(last, false)
            first = last + 1
        }
    }

    private companion object { const val HEAD = "<html><body>" }
}

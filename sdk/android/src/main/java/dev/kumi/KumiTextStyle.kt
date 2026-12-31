package dev.kumi

import android.graphics.PointF
import android.util.DisplayMetrics
import android.util.TypedValue
import dev.kumi.sample.KumiNativeRendererSample
import java.util.Locale

/** 未指定の項目には文書の設定を使う。長さは本文の文字サイズに対する倍率。 */
data class KumiTextStyle(
    val writingMode: Direction? = null,
    val fontFamily: String? = null,
    val fontSize: Float? = null,
    val fontWeight: Int? = null,
    val colorRGBA: Int? = null,
    val lineHeight: Float? = null,
    val alignment: Alignment? = null,
    val letterSpacing: Float? = null,
    val mixedSpacing: Float? = null,
    val paragraphSpacing: Float? = null,
    val paragraphIndent: Float? = null,
    val paragraphOpeningBracket: Opening? = null,
    val lineOpeningBracket: Opening? = null,
    val punctuationSpacing: Punctuation? = null,
    val hangingPunctuation: Boolean? = null,
    val lineBreak: LineBreak? = null,
    val ruby: Ruby = Ruby(),
    /** 横書きのページ高または縦書きのページ幅（dp）。未指定時は連続表示。 */
    val pageExtent: Float? = null,
    val widows: Int? = null,
    val orphans: Int? = null,
    val styleSheet: String? = null,
    /** 端末のフォント倍率に合わせて、文書の書式の比率を保ったまま拡大・縮小する。 */
    val followsSystemTextSize: Boolean = false,
    /** 対応する文字サイズ 12〜32 を端末の設定で換算した値。 */
    internal val systemTextSizes: List<Float>? = null,
) {
    enum class Direction(val css: String) { HORIZONTAL("horizontal-tb"), VERTICAL_RL("vertical-rl") }
    enum class Alignment { START, CENTER, END, JUSTIFY }
    enum class Opening(val css: String) { FULL_WIDTH("full-width"), HALF_WIDTH("half-width"), FLUSH("flush") }
    enum class Punctuation(val css: String) { FULL_WIDTH("full-width"), COMPRESS_ADJACENT("compress-adjacent") }
    enum class LineBreak { LOOSE, NORMAL, STRICT }
    data class Ruby(val fontScale: Float? = null, val gap: Float? = null)

    companion object {
        /**
         * 端末の設定で決まる倍率。本文の文字サイズを dp で渡す。
         * Android 14 以降は大きい文字ほど倍率が下がるため、倍率の設定値を掛けずに端末の換算を使う。
         */
        fun systemTextScale(fontSize: Float, metrics: DisplayMetrics): Float =
            TypedValue.applyDimension(TypedValue.COMPLEX_UNIT_SP, fontSize, metrics) / metrics.density / fontSize

        internal fun escape(input: String) = input.replace("&", "&amp;").replace("<", "&lt;")
            .replace(">", "&gt;").replace("\"", "&quot;").replace("\r", "&#13;")
    }

    /**
     * その時点の端末の設定を書き込んだスタイルを返す。以後の設定変更には追従しない。
     * 別スレッドでの採寸と画面表示で、同じ倍率を使うときに呼ぶ。
     */
    fun resolvingSystemTextSize(metrics: DisplayMetrics): KumiTextStyle =
        if (!followsSystemTextSize) this else copy(followsSystemTextSize = false,
            systemTextSizes = (12..32).map { it * systemTextScale(it.toFloat(), metrics) })

    /**
     * 表示ビューを作らずに同じ組版で本文の範囲を dp で測る。縦書きの幅は少なくとも表示幅になる。
     * 端末の文字サイズに合わせるときは、先に [resolvingSystemTextSize] で倍率を決める。
     */
    fun measureXhtml(source: String, widthDp: Float, heightDp: Float, density: Float): PointF {
        // ビューがないと端末の設定を確定できない。等倍で測ると表示と寸法が食い違うため受け付けない。
        require(!followsSystemTextSize) { "resolvingSystemTextSize を先に呼んでください" }
        val probe = KumiNativeRendererSample()
        val (value, format) = input(source, KumiNativeRendererSample.SOURCE_FORMAT_XHTML)
        val handle = probe.layoutSource(value.toByteArray(), format, widthDp, heightDp,
            KumiNativeRendererSample.AndroidPaintHostShaper(density.coerceAtLeast(1f)))
        check(handle != 0L)
        return try {
            PointF(widthDp + probe.leftOverflow(handle), probe.contentHeight(handle))
        } finally {
            probe.freeLayout(handle)
        }
    }

    internal fun input(source: String, format: Int, lines: Int = 0, ellipsis: Boolean = true, probe: Boolean = false, note: String? = null): Pair<String, Int> {
        if (source.isEmpty() || (this == KumiTextStyle() && lines <= 0 && !probe && note == null)) return source to format
        val css = mutableListOf<String>()
        fun add(name: String, value: Any?) {
            if (value != null && ';' !in value.toString()) css.add("$name:$value")
        }
        if (lines > 0) {
            add("--kumi-max-lines", lines)
            add("text-overflow", if (ellipsis) "ellipsis" else "clip")
        }
        add("writing-mode", writingMode?.css)
        add("font-size", fontSize)
        add("font-family", fontFamily)
        add("font-weight", fontWeight)
        add("color", colorRGBA?.let { String.format(Locale.ROOT, "#%08x", it) })
        add("line-height", lineHeight)
        add("text-align", alignment?.name?.lowercase(Locale.ROOT))
        add("letter-spacing", letterSpacing)
        add("--kumi-mixed-spacing", mixedSpacing)
        add("--kumi-paragraph-spacing", paragraphSpacing)
        add("text-indent", paragraphIndent)
        add("--kumi-first-bracket", paragraphOpeningBracket?.css)
        add("--kumi-wrap-bracket", lineOpeningBracket?.css)
        add("--kumi-punctuation", punctuationSpacing?.css)
        add("hanging-punctuation", hangingPunctuation?.let { if (it) "allow-end" else "none" })
        add("line-break", lineBreak?.name?.lowercase(Locale.ROOT))
        add("--kumi-ruby-scale", ruby.fontScale)
        add("--kumi-ruby-gap", ruby.gap)
        add("--kumi-page-extent", pageExtent)
        add("widows", widows)
        add("orphans", orphans)
        val kind = when (format) {
            KumiNativeRendererSample.SOURCE_FORMAT_XHTML -> "xhtml"
            KumiNativeRendererSample.SOURCE_FORMAT_MARKDOWN -> "markdown"
            else -> "text"
        }
        val sheet = escape(styleSheet.orEmpty())
        val values = escape(css.joinToString(";"))
        val query = (if (probe) "probe='writing-mode' " else "") + (note?.let { "note=\"${escape(it)}\" " } ?: "")
        // 文書の CSS が端末の設定を上書きしないよう、書式の宣言とは分けて渡す。
        val sizes = systemTextSizes?.withIndex()
            ?.joinToString(" ", "text-sizes=\"", "\" ") { "${it.index + 12}:${it.value}" }.orEmpty()
        return """<kumi-source ${query}${sizes}format="$kind" sheet="$sheet" style="$values"/>$source""" to
            KumiNativeRendererSample.SOURCE_FORMAT_XHTML
    }
}

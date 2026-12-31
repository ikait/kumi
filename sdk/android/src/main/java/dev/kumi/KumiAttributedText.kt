package dev.kumi

import android.text.Spanned
import android.text.SpannedString
import android.text.TextUtils
import android.text.style.URLSpan

/** URLSpan と傍点を XHTML に変換し、入力の属性を保持する。 */
class KumiAttributedText(value: Spanned) {
    class Emphasis
    val spanned = SpannedString(value)
    val xhtml: String get() = buildString {
        append("<body><p>")
        var i = 0
        while (i < spanned.length) {
            val end = spanned.nextSpanTransition(i, spanned.length, null)
            val link = spanned.getSpans(i, end, URLSpan::class.java).firstOrNull()?.url
            val emphasis = spanned.getSpans(i, end, Emphasis::class.java).isNotEmpty()
            append(spanned.subSequence(i, end).toString().split('\n').joinToString("</p><p>") {
                var part = TextUtils.htmlEncode(it)
                if (part.isEmpty()) return@joinToString ""
                if (emphasis) part = "<em>$part</em>"
                if (link != null) part = """<a href="${TextUtils.htmlEncode(link)}">$part</a>"""
                part
            })
            i = end
        }
        append("</p></body>")
    }
}

fun KumiLabel.setAttributedText(value: Spanned) = setXhtml(KumiAttributedText(value).xhtml)
fun KumiTextView.setAttributedText(value: Spanned) = setXhtml(KumiAttributedText(value).xhtml)

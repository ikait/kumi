package dev.kumi.sample

import android.annotation.TargetApi
import android.graphics.Paint
import android.graphics.Typeface
import android.graphics.text.TextRunShaper
import android.os.Build
import java.nio.ByteBuffer

/**
 * 書体の palt / vpal が字形の前後から除く空きを、文字の大きさに対する倍率で返す。
 * Paint は縦書きの字幅も詰めた位置も返さないので、使われた書体のファイルから読む。
 * 書体を取り出せない Android 11 以前では、詰めずに組む。
 */
internal class KumiProportionalMetrics {
    private data class Key(val typeface: Typeface?, val codepoint: Int, val vertical: Boolean)

    // 同じ字が何度も現れるので、書体のファイルを調べるのは一字につき一度にする。
    private val cache = HashMap<Key, FloatArray>()

    private external fun trims(
        font: ByteBuffer,
        index: Int,
        glyph: Int,
        text: String,
        vertical: Boolean,
    ): FloatArray?

    /** 文字ごとに、前と後ろの値を並べて返す。 */
    fun measure(text: String, paint: Paint, vertical: Boolean): FloatArray {
        val result = FloatArray(text.codePointCount(0, text.length) * 2)
        if (Build.VERSION.SDK_INT < Build.VERSION_CODES.S) return result
        var at = 0
        var output = 0
        while (at < text.length) {
            val codepoint = text.codePointAt(at)
            val trim = cache.getOrPut(Key(paint.typeface, codepoint, vertical)) {
                read(String(Character.toChars(codepoint)), paint, vertical) ?: NONE
            }
            result[output] = trim[0]
            result[output + 1] = trim[1]
            at += Character.charCount(codepoint)
            output += 2
        }
        return result
    }

    @TargetApi(Build.VERSION_CODES.S)
    private fun read(text: String, paint: Paint, vertical: Boolean): FloatArray? {
        val shaped = TextRunShaper.shapeTextRun(
            text, 0, text.length, 0, text.length, 0f, 0f, false, paint,
        )
        if (shaped.glyphCount() != 1) return null
        val font = shaped.getFont(0)
        return trims(font.buffer, font.ttcIndex, shaped.getGlyphId(0), text, vertical)
    }

    private companion object {
        val NONE = floatArrayOf(0f, 0f)

        init {
            System.loadLibrary("kumi_native_bridge_sample")
        }
    }
}

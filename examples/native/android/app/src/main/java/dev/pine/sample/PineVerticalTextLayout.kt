package dev.pine.sample

import android.graphics.Paint
import android.graphics.Rect

internal data class PineVerticalGlyphCell(
    val text: String,
    val startY: Float,
    val endY: Float,
    val rotateClockwise: Boolean,
    val offsetX: Float,
    val offsetY: Float,
) {
    val centerY: Float
        get() = (startY + endY) * 0.5f
}

internal data class PineVerticalRunLayout(
    val cells: List<PineVerticalGlyphCell>,
)

internal object PineVerticalTextLayout {
    init {
        System.loadLibrary("pine_native_bridge_sample")
    }

    private const val ROTATED = 1
    private const val CORNER = 2
    private const val METRIC_SIZE = 5
    private const val POSITION_SIZE = 4

    private external fun segments(text: String): IntArray
    private external fun positions(metrics: FloatArray, height: Float, em: Float): FloatArray

    // JNI を文字ごとに往復しないように、境界と方向をまとめて受け取り、計測結果も一括で返す。
    fun create(
        text: String,
        runHeight: Float,
        horizontal: Paint,
        vertical: Paint,
    ): PineVerticalRunLayout {
        if (text.isEmpty() || runHeight <= 0f) return PineVerticalRunLayout(emptyList())
        val parts = segments(text)
        val count = parts.size / 2
        val metrics = FloatArray(count * METRIC_SIZE)
        val ink = Rect()
        val baseline = -(vertical.ascent() + vertical.descent()) * 0.5f
        val glyphs = List(count) { i ->
            val start = if (i == 0) 0 else parts[2 * i - 2]
            val glyph = text.substring(start, parts[2 * i])
            val form = parts[2 * i + 1]
            val m = i * METRIC_SIZE
            metrics[m] = if (form == ROTATED) horizontal.measureText(glyph) else vertical.textSize
            if (form == CORNER) {
                // Canvas は中央揃えで描く。左端・ベースライン基準の墨を同じ原点に換算する。
                vertical.getTextBounds(glyph, 0, glyph.length, ink)
                if (!ink.isEmpty) {
                    metrics[m + 1] = ink.exactCenterX() - vertical.measureText(glyph) * 0.5f
                    metrics[m + 2] = ink.exactCenterY() + baseline
                    metrics[m + 3] = ink.width().toFloat()
                    metrics[m + 4] = ink.height().toFloat()
                }
            }
            glyph
        }
        val placed = positions(metrics, runHeight, vertical.textSize)
        return PineVerticalRunLayout(List(count) { i ->
            val p = i * POSITION_SIZE
            PineVerticalGlyphCell(
                glyphs[i], placed[p], placed[p + 1], parts[2 * i + 1] == ROTATED,
                placed[p + 2], placed[p + 3],
            )
        })
    }
}

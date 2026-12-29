package dev.pine.aozora

import android.animation.ValueAnimator
import android.content.Context
import android.content.SharedPreferences
import android.graphics.Bitmap
import android.graphics.Canvas
import android.graphics.Color
import android.graphics.LinearGradient
import android.graphics.Paint
import android.graphics.Path
import android.graphics.Shader
import android.os.Build
import android.provider.Settings
import android.view.View
import kotlin.math.PI
import kotlin.math.sin

enum class PageEffect(val title: String) {
    SLIDE("スライド"), CURL("紙めくり"), NONE("なし");

    companion object {
        fun load(prefs: SharedPreferences) = entries.firstOrNull {
            it.name == prefs.getString("pageEffect", null)
        } ?: SLIDE
    }
}

internal fun animationsEnabled(context: Context) = if (Build.VERSION.SDK_INT >= 26) {
    ValueAnimator.areAnimatorsEnabled()
} else Settings.Global.getFloat(context.contentResolver, Settings.Global.ANIMATOR_DURATION_SCALE, 1f) > 0f

// 送り元を一度だけ画像にし、移動先の実際の本文に重ねる。本文の組版はフレームごとに行わない。
internal class PageCurl(private val image: Bitmap, private val paper: Int, private val right: Boolean,
                        // 見開きの綴じ目の横位置（px）。単ページでは null。
                        private val spine: Float? = null) {
    // 見開きの紙の裏に見える、移動先の画面。
    private var back: Bitmap? = null
    private val paint = Paint(Paint.ANTI_ALIAS_FLAG or Paint.FILTER_BITMAP_FLAG)
    private val path = Path()
    private val shade = Paint()
    private val w = image.width.toFloat()
    private val h = image.height.toFloat()
    private val shadow = LinearGradient(0f, 0f, 1f, 0f, 0, 0x51000000, Shader.TileMode.CLAMP)
    private val cast = LinearGradient(0f, 0f, 1f, 0f, Color.BLACK, 0, Shader.TileMode.CLAMP)
    private val fold = LinearGradient(0f, 0f, 1f, 0f,
        intArrayOf(0x39000000, 0x18ffffff, 0x40ffffff, 0x61000000),
        floatArrayOf(0f, .38f, .84f, 1f), Shader.TileMode.CLAMP)

    companion object {
        fun capture(layer: View, body: View, pages: List<View>, paper: Int, right: Boolean, previous: PageCurl?,
                    spread: Boolean = false): PageCurl? {
            if (layer.width <= 0 || layer.height <= 0) return null
            val image = print(layer, body, pages, paper, previous?.image)
            val origin = IntArray(2)
            val offset = IntArray(2)
            layer.getLocationInWindow(origin)
            body.getLocationInWindow(offset)
            val spine = if (spread) offset[0] - origin[0] + body.width / 2f else null
            return PageCurl(image, paper, right, spine).apply { spare = previous?.back }
        }

        // スライダーの連続操作で画面サイズの画像を何度も確保しない。
        private fun print(layer: View, body: View, pages: List<View>, paper: Int, reuse: Bitmap?): Bitmap {
            val bitmap = reuse?.takeIf { it.width == layer.width && it.height == layer.height }
                ?: Bitmap.createBitmap(layer.width, layer.height, Bitmap.Config.ARGB_8888)
            val origin = IntArray(2)
            val offset = IntArray(2)
            layer.getLocationInWindow(origin)
            body.getLocationInWindow(offset)
            val canvas = Canvas(bitmap)
            canvas.drawColor(paper)
            canvas.translate((offset[0] - origin[0]).toFloat(), (offset[1] - origin[1]).toFloat())
            canvas.clipRect(0, 0, body.width, body.height)
            for (page in pages) {
                canvas.save()
                canvas.translate(page.x, page.y)
                // 見開きの中央の余白に、隣のページの文字が漏れないようにする。
                canvas.clipRect(0, 0, page.width, page.height)
                page.draw(canvas)
                canvas.restore()
            }
            return bitmap
        }
    }

    private var spare: Bitmap? = null

    fun captureBack(layer: View, body: View, pages: List<View>) {
        if (spine != null) back = print(layer, body, pages, paper, back ?: spare)
    }

    fun draw(canvas: Canvas, progress: Float, sheets: Int) {
        if (spine != null) {
            drawSpread(canvas, progress, sheets, if (right) spine else w - spine)
            return
        }
        canvas.save()
        // 座標をめくり始めの辺から測る。印刷面の文字は逆向きにしない。
        if (!right) { canvas.translate(w, 0f); canvas.scale(-1f, 1f) }
        for (sheet in 0 until sheets) {
            val t = (progress * (1f + .24f * (sheets - 1)) - .24f * (sheets - 1 - sheet)).coerceIn(0f, 1f)
            if (t < 1f) leaf(canvas, t)
        }
        canvas.restore()
    }

    // 見開きの紙は中央で綴じられている。折り目は綴じ目を越えず、折り返した裏には
    // 移動先のページを、綴じ目の反対側へ開き終わったときの位置に合わせて描く。
    private fun drawSpread(canvas: Canvas, progress: Float, sheets: Int, bound: Float) {
        canvas.save()
        if (!right) { canvas.translate(w, 0f); canvas.scale(-1f, 1f) }
        fun time(sheet: Int) = (progress * (1f + .24f * (sheets - 1)) - .24f * sheet).coerceIn(0f, 1f)
        // めくる前の側では最初の紙が、めくった先では最後の紙が一番上に重なる。
        canvas.save()
        canvas.clipRect(0f, 0f, bound, h)
        for (sheet in sheets - 1 downTo 0) turnLeaf(canvas, time(sheet), bound, false)
        canvas.restore()
        canvas.save()
        canvas.clipRect(bound, 0f, w, h)
        print(canvas, image, 0f)
        for (sheet in 0 until sheets) turnLeaf(canvas, time(sheet), bound, true)
        canvas.restore()
        canvas.restore()
    }

    // 印刷面の文字は、めくる向きにかかわらず逆向きにしない。
    private fun print(canvas: Canvas, bitmap: Bitmap, x: Float) {
        canvas.save()
        canvas.translate(x, 0f)
        if (!right) { canvas.translate(w, 0f); canvas.scale(-1f, 1f) }
        paint.alpha = 255
        canvas.drawBitmap(bitmap, 0f, 0f, paint)
        canvas.restore()
    }

    private fun turnLeaf(canvas: Canvas, t: Float, bound: Float, landed: Boolean) {
        val bend = sin(t * PI).toFloat()
        val top = minOf(bound, bound * t + .08f * w * bend)
        val bottom = minOf(bound, bound * t)
        if (!landed && t < 1f) {
            band(canvas, top, w, bottom, w) { print(canvas, image, 0f) }
        }
        if (top <= 0f) return
        // めくった紙が、下の本文と折り目の内側に落とす影。
        fade(canvas, 2 * top, 2 * bottom, .05f * w, (66 * bend).toInt())
        if (!landed) fade(canvas, top, bottom, -.10f * w, (76 * bend).toInt())
        band(canvas, top, 2 * top, bottom, 2 * bottom) {
            canvas.drawColor(paper)
            back?.let { print(canvas, it, top + bottom - 2 * bound) }
            fade(canvas, top, bottom, .16f * maxOf(top, 1f), (88 * bend).toInt())
        }
    }

    private inline fun band(canvas: Canvas, topStart: Float, topEnd: Float, bottomStart: Float, bottomEnd: Float,
                            draw: () -> Unit) {
        path.rewind()
        path.moveTo(topStart, 0f)
        path.lineTo(topEnd, 0f)
        path.lineTo(bottomEnd, h)
        path.lineTo(bottomStart, h)
        path.close()
        canvas.save()
        canvas.clipPath(path)
        draw()
        canvas.restore()
    }

    // 上下の端を結ぶ線から離れるほど薄くなる影。width が負なら線の手前に付ける。
    private fun fade(canvas: Canvas, top: Float, bottom: Float, width: Float, alpha: Int) {
        if (alpha <= 0) return
        canvas.save()
        canvas.translate(top, 0f)
        canvas.skew((bottom - top) / h, 0f)
        canvas.scale(width, 1f)
        shade.shader = cast
        shade.alpha = alpha
        canvas.drawRect(0f, 0f, 1f, h, shade)
        shade.alpha = 255
        canvas.restore()
    }

    private fun leaf(canvas: Canvas, t: Float) {
        val bend = sin(t * PI).toFloat()
        val crease = w * (t + .12f * bend)
        val tilt = .10f * w * bend
        val width = .32f * w * bend
        val edge = crease - width
        canvas.save()
        path.rewind()
        path.moveTo(crease + tilt, 0f)
        path.lineTo(w, 0f)
        path.lineTo(w, h)
        path.lineTo(crease - tilt, h)
        path.close()
        canvas.clipPath(path)
        if (!right) { canvas.translate(w, 0f); canvas.scale(-1f, 1f) }
        paint.alpha = 255
        canvas.drawBitmap(image, 0f, 0f, paint)
        canvas.restore()
        if (width < .01f) return
        canvas.save()
        canvas.translate(edge + tilt, 0f)
        canvas.skew(-2 * tilt / h, 0f)
        canvas.scale(width, 1f)
        shade.shader = shadow
        canvas.save()
        canvas.translate(-.36f, 0f)
        canvas.scale(.36f, 1f)
        canvas.drawRect(0f, 0f, 1f, h, shade)
        canvas.restore()
        // 円筒状の折り返しを細い帯で近似し、紙の裏に印刷がわずかに透けるようにする。
        shade.shader = null
        shade.color = paper
        canvas.drawRect(0f, 0f, 1.005f, h, shade)
        paint.alpha = 39
        for (strip in 0 until 12) {
            val u = strip / 12f
            val x0 = sin(u * PI / 2).toFloat()
            val x1 = sin((strip + 1) * PI / 24).toFloat()
            canvas.save()
            canvas.clipRect(x0, 0f, x1, h)
            canvas.translate(x0, 0f)
            canvas.scale((x1 - x0) * 12 / (width * 1.5f), 1f)
            canvas.translate(-crease + (1 - u) * width * 1.5f, 0f)
            if (!right) { canvas.translate(w, 0f); canvas.scale(-1f, 1f) }
            canvas.drawBitmap(image, 0f, 0f, paint)
            canvas.restore()
        }
        shade.shader = fold
        canvas.drawRect(0f, 0f, 1f, h, shade)
        canvas.restore()
    }
}

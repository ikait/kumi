package dev.kumi.reader

import android.animation.Animator
import android.animation.AnimatorListenerAdapter
import android.animation.ValueAnimator
import android.content.Context
import android.view.MotionEvent
import android.view.View
import android.view.animation.DecelerateInterpolator
import kotlin.math.abs
import kotlin.math.sign

data class PageTaps(val verticalRight: Boolean = true, val horizontalRight: Boolean = false) {
    fun step(x: Float, vertical: Boolean): Int? {
        if (x in 1f / 3..2f / 3) return null
        return if ((x > 0.5f) == (if (vertical) verticalRight else horizontalRight)) 1 else -1
    }

    fun save(context: Context) {
        context.getSharedPreferences("reader.pageTaps", Context.MODE_PRIVATE).edit()
            .putBoolean("vertical", verticalRight).putBoolean("horizontal", horizontalRight).apply()
    }

    companion object {
        fun load(context: Context): PageTaps {
            val prefs = context.getSharedPreferences("reader.pageTaps", Context.MODE_PRIVATE)
            return PageTaps(prefs.getBoolean("vertical", true), prefs.getBoolean("horizontal", false))
        }
    }
}

// ページの移動量は画面幅を1とし、読み進める向きを正とする。確定するまで保存位置は動かさない。
internal class ReaderMotion(
    private val view: View,
    private val canTurn: (Int) -> Boolean,
    private val draw: (Float) -> Unit,
    private val commit: (Int) -> Unit,
) {
    private var animation: ValueAnimator? = null
    private var horizontalDrag: Boolean? = null
    private var dragStart = 0f
    private var velocity = 0f
    var fraction = 0f
        private set
    var edge = 0f
        private set
    val moving get() = animation != null || fraction != 0f || edge != 0f

    fun reset() {
        interrupt()
        horizontalDrag = null
        velocity = 0f
        fraction = 0f
        edge = 0f
    }

    private fun interrupt() {
        val old = animation
        animation = null
        old?.cancel()
    }

    fun down() {
        horizontalDrag = null
        velocity = 0f
    }

    fun pan(start: MotionEvent?, now: MotionEvent, vertical: Boolean) {
        if (start == null || view.width == 0) return
        val dx = now.x - start.x
        if (horizontalDrag == null) {
            horizontalDrag = abs(dx) > abs(now.y - start.y)
            // 移動中のページをつかみ直したときに、端まで飛んでから動き始めるのを防ぐ。
            if (horizontalDrag == true) interrupt()
            dragStart = fraction
        }
        if (horizontalDrag != true) return
        val delta = dragStart + (if (vertical) dx else -dx) / view.width
        fraction = if (canTurn(delta.sign.toInt())) delta.coerceIn(-1f, 1f) else 0f
        draw(fraction)
    }

    fun fling(vx: Float, vertical: Boolean) {
        velocity = (if (vertical) vx else -vx) / view.width.coerceAtLeast(1)
    }

    fun turn(delta: Int) {
        animation?.end()
        if (canTurn(delta)) settle(delta)
    }

    fun release(cancelled: Boolean, animated: Boolean = true) {
        if (animation != null) return
        if (edge != 0f) {
            animate(edge, 0f, 230L, { edge = it; view.invalidate() }, {})
        } else if (fraction != 0f) {
            val delta = fraction.sign.toInt()
            val projected = abs(fraction) + velocity * delta * 0.14f
            val target = if (!cancelled && projected >= 0.36f) delta else 0
            if (animated) settle(target) else {
                fraction = 0f
                if (target == 0) draw(0f) else commit(target)
            }
        }
        horizontalDrag = null
    }

    private fun settle(delta: Int) {
        val duration = (105 + 125 * abs(delta - fraction) - 18 * abs(velocity)).toLong().coerceIn(100, 230)
        animate(fraction, delta.toFloat(), duration, { fraction = it; draw(it) }) {
            fraction = 0f
            if (delta != 0) commit(delta) else draw(0f)
        }
    }

    // 端を引き続けても本文が画面の外へ抜けないように抵抗を増やす。距離の単位は px。
    fun scroll(current: Float, by: Float, limit: Float, extent: Int): Float {
        if (animation != null) interrupt()
        val proposed = current + by + edge / 0.34f
        val fixed = proposed.coerceIn(0f, limit)
        val maxPull = extent * 0.22f
        edge = ((proposed - fixed) * 0.34f).coerceIn(-maxPull, maxPull)
        view.invalidate()
        return fixed
    }

    private fun animate(start: Float, end: Float, ms: Long, update: (Float) -> Unit, done: () -> Unit) {
        val animator = ValueAnimator.ofFloat(start, end)
        animation = animator
        animator.interpolator = DecelerateInterpolator(1.5f)
        animator.duration = ms
        animator.addUpdateListener { update(it.animatedValue as Float) }
        animator.addListener(object : AnimatorListenerAdapter() {
            override fun onAnimationEnd(value: Animator) {
                if (value !== animation) return
                animation = null
                done()
            }
        })
        animator.start()
    }
}

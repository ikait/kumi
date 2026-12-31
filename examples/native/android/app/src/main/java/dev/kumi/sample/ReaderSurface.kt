package dev.kumi.sample

import android.content.Context
import android.graphics.Canvas
import dev.kumi.reader.ReaderMotion
import dev.kumi.reader.PageTaps
import kotlin.math.sign
import android.graphics.Paint
import android.os.Bundle
import android.view.GestureDetector
import android.view.MotionEvent
import android.view.View
import android.view.accessibility.AccessibilityEvent
import android.view.accessibility.AccessibilityNodeInfo
import android.widget.OverScroller
import kotlin.math.ceil
import kotlin.math.roundToInt
import dev.kumi.KumiNativeTextView

internal class ReaderSurface(context: Context, sideInsetPx: Int) : View(context) {
    init {
        // 描画専用のビューは階層に入らないので、本文を表示する側を読み上げの対象にする。
        importantForAccessibility = IMPORTANT_FOR_ACCESSIBILITY_YES
    }

    private val density = resources.displayMetrics.density
    internal val ink = KumiNativeTextView(context)
    private val divider = Paint().apply { color = 0xffdddddd.toInt() }
    private val fling = OverScroller(context)
    private val w get() = width / density
    private val h get() = height / density
    private val sideInset = sideInsetPx / density
    private val textWidth get() = w - 2 * sideInset
    private val textExtent get() = if (vertical) textWidth else h
    private var source = ""
    val catalog = ReaderCatalog(context)
    private var options = catalog.options()
    private var pendingAnchor = 0
    private var accessibleRow = -1
    private var pageLines = 1
    private val panes get() = options.panes
    val vertical get() = options.vertical
    private val pitch get() = options.pitch
    private val group get() = pageLines * maxOf(1, panes)
    private val extent get() = if (vertical || paged) w else h
    private var selectionStart = 0
    var taps = PageTaps.load(context)
    var onCenter: () -> Unit = {}
    private val motion = ReaderMotion(this,
        { delta -> if (delta > 0) distance < limit else distance > 0f },
        { invalidate() },
        { delta -> seek((currentStop + delta) * w) })
    var onPosition: () -> Unit = {}
    var onSelect: () -> Unit = {}
    var book: ReaderChapter? = null
        private set
    var distance = 0f
        private set
    var limit = 0f
        private set
    var selection: IntRange? = null
        private set
    var touching = false
        private set
    val paged get() = panes > 0
    private val first get() = if (paged) (distance / w).roundToInt() * group else (distance / pitch).toInt()
    // 読書位置は余白の内側を基準に保ち、右端にまだ見えている列も描く。
    private val firstVisible get() = if (vertical && !paged) (maxOf(0f, distance - sideInset) / pitch).toInt() else first
    val anchor get() = book?.offset(first) ?: pendingAnchor
    val lastStop get() = if (paged && w > 0) (limit / w).roundToInt() else ceil(limit).toInt()
    val currentStop get() = if (distance == limit) lastStop else if (paged) (distance / w).roundToInt() else distance.roundToInt()
    fun jump(stop: Int) {
        fling.forceFinished(true)
        motion.reset()
        seek(if (paged) stop * w else stop.toFloat())
    }
    val indicator: String get() = preview(currentStop)
    fun preview(stop: Int): String {
        val chapter = book ?: return ""
        if (!paged) return (if (limit == 0f) 100 else (stop.toDouble() / lastStop * 100).roundToInt()).toString() + "%"
        val last = (chapter.totalLines + pageLines - 1) / pageLines
        val page = stop * panes + 1
        return if (panes == 2 && page < last) "$page–" + (page + 1) + "/$last" else "$page/$last"
    }

    fun configure(text: String, settings: ReaderOptions, offset: Int) {
        source = text
        options = settings
        rebuild(offset)
    }

    override fun onSizeChanged(width: Int, height: Int, oldWidth: Int, oldHeight: Int) {
        // 横幅が変わる前のページ番号で読書位置を復元する。
        val start = if (paged && oldWidth > 0) (distance * density / oldWidth).roundToInt() * group
            else (distance / pitch).toInt()
        rebuild(book?.offset(start) ?: pendingAnchor)
    }

    private fun rebuild(offset: Int) {
        motion.reset()
        pendingAnchor = offset
        if (source.isEmpty() || textWidth <= 40 || h <= 40) {
            book = null
            return
        }
        fling.forceFinished(true)
        val pageWidth = if (panes == 2) (textWidth - 20) / 2 else textWidth
        val chapter = ReaderChapter(source, pageWidth, h, density, options)
        book = chapter
        accessibleRow = -1
        selection = null
        pageLines = maxOf(1, ((if (vertical) pageWidth else h) / pitch).toInt())
        limit = if (paged) ((chapter.totalLines - 1) / group) * w else maxOf(0f, chapter.totalLines * pitch - textExtent)
        val row = chapter.rowAt(offset)
        seek(if (paged) (row / group) * w else row * pitch)
    }

    fun seek(position: Float) {
        distance = position.coerceIn(0f, limit)
        onPosition()
        if (book != null && accessibleRow != firstVisible) {
            accessibleRow = firstVisible
            if (isAttachedToWindow) sendAccessibilityEvent(AccessibilityEvent.TYPE_WINDOW_CONTENT_CHANGED)
        }
        invalidate()
    }

    fun step(delta: Int, animate: Boolean = true) {
        if (paged && animate) {
            motion.turn(delta)
            return
        }
        motion.reset()
        fling.forceFinished(true)
        val stride = if (paged) w else maxOf(pitch, textExtent - pitch)
        seek(distance + delta * stride)
    }

    private inline fun visible(pageOffset: Int = 0, block: (Int, Float, Float, Float, Float) -> Unit) {
        val chapter = book ?: return
        val start = firstVisible + pageOffset * group
        val count = if (paged) group else ceil(extent / pitch).toInt() + 1
        for (row in start until minOf(chapter.totalLines, start + count)) {
            val slot = if (paged) (row / pageLines) % panes else 0
            val x = sideInset + slot * (chapter.width + 20)
            val pos = if (paged) (row % pageLines) * pitch else row * pitch - distance
            if (!paged && pos >= (if (vertical) w - sideInset else h)) break
            if (vertical) block(row, w - x - pos - pitch, 0f, w - x - pos, h)
            else block(row, x, pos, x + chapter.width, pos + pitch)
        }
    }

    override fun onDraw(canvas: Canvas) {
        val chapter = book ?: return
        canvas.save()
        canvas.scale(density, density)
        if (!paged) {
            if (vertical) canvas.translate(motion.edge / density, 0f) else canvas.translate(0f, -motion.edge / density)
        }
        fun drawPage(delta: Int) {
            canvas.save()
            if (paged) canvas.translate((motion.fraction - delta) * (if (vertical) w else -w), 0f)
            ink.paintReader(canvas) {
                visible(delta) { row, l, t, r, b ->
                    canvas.save()
                    canvas.clipRect(l, t, r, b)
                    val pos = (row % chapter.lineCount) * pitch
                    canvas.translate(if (vertical) r - chapter.width + pos else l, if (vertical) t else t - pos)
                    chapter.draw(row, ink, selection, canvas)
                    canvas.restore()
                }
            }
            if (panes == 2) canvas.drawLine(w / 2, 0f, w / 2, h, divider)
            canvas.restore()
        }
        drawPage(0)
        if (paged && motion.fraction != 0f) drawPage(motion.fraction.sign.toInt())
        canvas.restore()
    }

    override fun onInitializeAccessibilityNodeInfo(info: AccessibilityNodeInfo) {
        super.onInitializeAccessibilityNodeInfo(info)
        val chapter = book ?: return
        info.text = buildString { visible { row, _, _, _, _ -> append(chapter.lineText(row)) } }
        info.isScrollable = limit > 0
        if (distance > 0) info.addAction(AccessibilityNodeInfo.AccessibilityAction.ACTION_SCROLL_BACKWARD)
        if (distance < limit) info.addAction(AccessibilityNodeInfo.AccessibilityAction.ACTION_SCROLL_FORWARD)
    }

    override fun performAccessibilityAction(action: Int, arguments: Bundle?): Boolean {
        when (action) {
            AccessibilityNodeInfo.ACTION_SCROLL_FORWARD -> if (distance < limit) step(1, animate = false) else return false
            AccessibilityNodeInfo.ACTION_SCROLL_BACKWARD -> if (distance > 0) step(-1, animate = false) else return false
            else -> return super.performAccessibilityAction(action, arguments)
        }
        return true
    }

    fun clearSelection() {
        selection = null
        onSelect()
        invalidate()
    }

    fun select(x: Float, y: Float, begin: Boolean) {
        val chapter = book ?: return
        visible { row, l, t, r, b ->
            if (x >= l && x < r && y >= t && y < b && chapter.lineText(row).isNotEmpty()) {
                val index = chapter.character(row, if (vertical) y - t else x - l)
                if (begin) {
                    selectionStart = index
                    val start = chapter.offset(row)
                    selection = start until start + chapter.lineText(row).length
                    onSelect()
                } else if (index != selectionStart) {
                    selection = minOf(index, selectionStart)..maxOf(index, selectionStart)
                }
                invalidate()
                return
            }
        }
    }

    private var selecting = false
    val moving get() = touching || motion.moving || !fling.isFinished
    private val gestures = GestureDetector(context, object : GestureDetector.SimpleOnGestureListener() {
        override fun onDown(e: MotionEvent): Boolean {
            fling.forceFinished(true)
            selecting = false
            motion.down()
            return true
        }

        override fun onLongPress(e: MotionEvent) {
            selecting = true
            select(e.x / density, e.y / density, true)
        }

        override fun onSingleTapUp(e: MotionEvent): Boolean {
            if (selection != null) clearSelection()
            else {
                val delta = if (paged) taps.step(e.x / width, vertical) else null
                if (delta == null) performClick() else step(delta)
            }
            return true
        }

        override fun onScroll(e1: MotionEvent?, e2: MotionEvent, dx: Float, dy: Float): Boolean {
            if (selecting) return false
            if (paged) motion.pan(e1, e2, vertical)
            else seek(motion.scroll(distance * density, if (vertical) -dx else dy,
                limit * density, if (vertical) width else height) / density)
            return true
        }

        override fun onFling(e1: MotionEvent?, e2: MotionEvent, vx: Float, vy: Float): Boolean {
            if (selecting || motion.edge != 0f) return false
            if (paged) motion.fling(vx, vertical) else {
                val speed = (if (vertical) vx else -vy) / density
                fling.fling(0, distance.roundToInt(), 0, speed.roundToInt(), 0, 0, 0, limit.roundToInt())
                postInvalidateOnAnimation()
            }
            return true
        }
    })

    override fun performClick(): Boolean {
        super.performClick()
        if (limit > 0) onCenter()
        return true
    }

    override fun onTouchEvent(event: MotionEvent): Boolean {
        gestures.onTouchEvent(event)
        when (event.actionMasked) {
            MotionEvent.ACTION_DOWN -> touching = true
            MotionEvent.ACTION_MOVE -> if (selecting) select(event.x / density, event.y / density, false)
            MotionEvent.ACTION_UP, MotionEvent.ACTION_CANCEL -> {
                touching = false
                motion.release(event.actionMasked == MotionEvent.ACTION_CANCEL)
            }
        }
        return true
    }

    override fun computeScroll() {
        if (fling.computeScrollOffset()) {
            seek(fling.currY.toFloat())
            postInvalidateOnAnimation()
        }
    }
}

package dev.kumi

import android.content.Context
import android.annotation.SuppressLint
import android.content.ClipData
import android.content.ClipboardManager
import android.graphics.Canvas
import android.graphics.Paint
import android.graphics.PointF
import android.graphics.Rect
import android.graphics.RectF
import android.graphics.text.LineBreaker
import android.icu.text.BreakIterator
import android.os.Build
import android.text.Layout
import android.text.Selection
import android.text.Spannable
import android.text.SpannableStringBuilder
import android.text.Spanned
import android.text.style.ReplacementSpan
import android.util.TypedValue
import android.view.ActionMode
import android.view.GestureDetector
import android.view.Menu
import android.view.MenuItem
import android.view.MotionEvent
import android.view.View
import android.widget.FrameLayout
import android.widget.Magnifier
import android.widget.TextView
import kotlin.math.abs
import kotlin.math.max
import kotlin.math.min
import kotlin.math.roundToInt

/** 選択した本文のうち、一つの区間に含まれる部分。位置は KumiPosition.offset と同じ原文の文字位置で、end は含まない。 */
data class KumiSelectedRange(val section: Int, val start: Int, val end: Int)

/** 選択メニューに加える操作。 */
class KumiSelectionAction(val title: CharSequence, val handler: () -> Unit)

/** ページを差し替えてもドラッグを受け取れるよう、本文の上に固定する。
 * surfaces は区間番号とその表示ビューを読む順に返す。見開きのように同じ区間を複数のビューで
 * 表示しているときは、同じ番号でビューごとに返す。
 * 表示中の区間と移動処理が必須なので、XML からは生成しない。
 */
@SuppressLint("ViewConstructor")
class KumiSelectionView(
    context: Context,
    paged: Boolean,
    surfaces: () -> List<Pair<Int, KumiTextView>>,
    // 読書順のページ数または px を受け取り、移動したときだけ true を返す。
    move: (Int) -> Boolean,
) : FrameLayout(context) {
    private val selection = KumiSelection(this, paged, surfaces, move)
    val selectedText get() = selection.text
    fun clearSelection() = selection.clear()
    /** 選択範囲を区間ごとに分け、読む順に返す。未選択なら空。 */
    val selectedRanges: List<KumiSelectedRange> get() = selection.ranges
    /** 標準の選択メニューの先頭に加える。 */
    var actions: List<KumiSelectionAction> by selection::actions

    override fun dispatchTouchEvent(ev: MotionEvent): Boolean {
        selection.touch(ev)
        return true
    }

    override fun dispatchDraw(canvas: Canvas) {
        super.dispatchDraw(canvas)
        selection.draw(canvas)
    }

    override fun onDetachedFromWindow() {
        clearSelection()
        super.onDetachedFromWindow()
    }
}

internal class KumiSelection(
    private val view: FrameLayout,
    private val paged: Boolean = false,
    private val surfaces: (() -> List<Pair<Int, KumiTextView>>)? = null,
    private val move: ((Int) -> Boolean)? = null,
) {
    private val body = view as? KumiTextView
    private val usesPages get() = paged || body?.style?.pageExtent != null
    private val managedHandles get() = surfaces != null || cells.firstOrNull()?.vertical == true ||
        body?.scrollView?.canScrollVertically(1) == true || body?.scrollView?.canScrollVertically(-1) == true
    private var moving = false
    fun onScroll() { if (!moving) clear() }

    private data class Run(val start: Int, val end: Int, val text: String, val box: RectF, val vertical: Boolean)
    private data class Cell(val box: RectF, val vertical: Boolean, val text: String, val paragraph: Boolean, val offset: Int,
                            val source: IntRange?, val surface: Int = 0)
    private data class Section(val text: String, val cells: List<Cell>)
    private val sections = sortedMapOf<Int, Section>()
    private var content = ""
    private var extended = false
    private var fixed: IntRange? = null
    private var direction = 0
    private val finger = PointF()
    private val density = view.resources.displayMetrics.density
    private val cells = ArrayList<Cell>()
    private var editor: TextView? = null
    private var dragging = false

    val text: String? get() {
        val widget = editor ?: return null
        if (!widget.hasSelection()) return null
        return widget.text.substring(min(widget.selectionStart, widget.selectionEnd),
            max(widget.selectionStart, widget.selectionEnd))
    }

    var actions = emptyList<KumiSelectionAction>()

    val ranges: List<KumiSelectedRange> get() {
        if (text == null) return emptyList()
        val selected = selectedOffsets() ?: return emptyList()
        var base = 0
        return sections.mapNotNull { (id, section) ->
            val start = base
            base += section.text.length + 1
            // 画面の外へ出た文字も選択に含むため、表示中の文字ではなく区間の全体から探す。
            val sources = section.cells.filter {
                start + it.offset <= selected.last && start + it.offset + it.text.length > selected.first
            }.mapNotNull { it.source }
            if (sources.isEmpty()) null
            else KumiSelectedRange(id, sources.first().first, maxOf(sources.first().last, sources.last().last) + 1)
        }
    }

    fun copy() {
        val selected = text ?: return
        view.context.getSystemService(ClipboardManager::class.java)
            .setPrimaryClip(ClipData.newPlainText(null, selected))
        clear()
    }

    fun clear() {
        dragging = false
        stopEdge()
        sections.clear()
        extended = false
        stacked = false
        content = ""
        endAdjustment()
        mode?.finish()
        mode = null
        cells.clear()
        val old = editor ?: return
        editor = null
        view.removeView(old)
    }

    private fun read(view: KumiTextView): Section {
        val text = StringBuilder()
        val cells = ArrayList<Cell>()
        val runs = ArrayList<Run>()
        view.renderer.visitSelectionRuns(0, 0, view.scrollView.width, view.renderer.height) { start, end, value, x, y, w, h, vertical ->
            if (value.isNotEmpty() && w > 0 && h > 0) {
                val box = RectF(x * density, y * density, (x + w) * density, (y + h) * density)
                runs.add(Run(start, end, value, box, vertical))
            }
        }
        // 本文と縦中横を原文順に戻す。原文位置は Unicode スカラー数、JVM の添字は UTF-16。
        runs.sortBy { it.start }
        val source = view.text
        val length = source.codePointCount(0, source.length)
        val boundary = Regex("</(p|li|div|h[1-6])>|<br\\b", RegexOption.IGNORE_CASE)
        val characters = BreakIterator.getCharacterInstance()
        val map = KumiSourceMap(source, view.isXhtml)
        var previous = 0
        var utf16 = 0
        for (run in runs) {
            val skip = max(0, min(length, run.start) - previous)
            val start = source.offsetByCodePoints(utf16, skip)
            val gap = if (cells.isEmpty()) "" else source.substring(utf16, start)
            val paragraph = boundary.containsMatchIn(gap) || ('<' !in gap && '\n' in gap)
            utf16 = source.offsetByCodePoints(start, max(0, min(length, run.end) - max(previous, run.start)))
            previous = max(previous, run.end)
            characters.setText(run.text)
            val parts = ArrayList<String>()
            var i = characters.first()
            while (true) {
                val next = characters.next()
                if (next == BreakIterator.DONE) break
                parts.add(run.text.substring(i, next))
                i = next
            }
            val box = run.box
            for ((j, piece) in parts.withIndex()) {
                val rect = RectF(box)
                if (run.vertical) {
                    val step = box.height() / parts.size
                    rect.top += j * step
                    rect.bottom = rect.top + step
                } else {
                    val step = box.width() / parts.size
                    rect.left += j * step
                    rect.right = rect.left + step
                }
                val lineBreak = paragraph && j == 0
                if (lineBreak) text.append('\n')
                cells.add(Cell(rect, run.vertical, piece, lineBreak, text.length, map.range(piece, run.start, run.end)))
                text.append(piece)
            }
        }
        return Section(text.toString(), cells)
    }

    // 印の数だけ範囲を調べても、組み直すまでは文字の位置を読み直さない。
    private var measured: List<Cell>? = null
    fun onLayoutChanged() { measured = null }

    /** 原文の範囲に重なる文字を、行・列ごとに一つの矩形へまとめる。 */
    fun rects(view: KumiTextView, start: Int, end: Int): List<RectF> {
        val lines = ArrayList<RectF>()
        for (cell in measured ?: read(view).cells.also { if (it.isNotEmpty()) measured = it }) {
            val source = cell.source ?: continue
            if (source.first >= end || source.last < start) continue
            val box = cell.box
            val line = lines.lastOrNull()
            if (line != null && (if (cell.vertical) abs(line.centerX() - box.centerX()) < box.width() / 2
                    else abs(line.centerY() - box.centerY()) < box.height() / 2)) line.union(box)
            else lines.add(RectF(box))
        }
        return lines
    }

    private fun loadCells() {
        val sources = surfaces?.invoke() ?: listOf(0 to requireNotNull(body))
        val oldFirst = sections.keys.firstOrNull()
        val count = sections.size
        for ((id, source) in sources) sections.getOrPut(id) { read(source) }
        val changed = count != sections.size
        if (changed) content = sections.values.joinToString("\n") { it.text }
        var base = 0
        cells.clear()
        // 各区間の組版結果はスクロールに依存しない。表示中の文字だけを画面座標に移す。
        for ((id, section) in sections) {
            val start = base
            // 前の区間が加わると、既存の本文は追加した UTF-16 の文字数と改行分だけ後ろへずれる。
            if (changed && id == oldFirst && base > 0) fixed = fixed?.let { (it.first + base)..(it.last + base) }
            base += section.text.length + 1
            for ((surface, item) in sources.withIndex()) {
                val (number, source) = item
                if (number != id) continue
                val x = if (source === body) 0f else source.x - view.x
                val y = if (source === body) 0f else source.y - view.y
                val dx = x - source.horizontalScrollView.scrollX
                val dy = y - source.scrollView.scrollY
                val clip = RectF(max(0f, x) - dx, max(0f, y) - dy,
                    min(view.width.toFloat(), x + source.width) - dx, min(view.height.toFloat(), y + source.height) - dy)
                // ページの境目の行は、座標の誤差で両側のページにかかる。同じ文字を二度数えない。
                clip.inset(0.5f, 0.5f)
                for (cell in section.cells) {
                    if (!RectF.intersects(cell.box, clip)) continue
                    val rect = RectF(cell.box).apply { offset(dx, dy) }
                    cells.add(cell.copy(box = rect, offset = start + cell.offset, surface = surface,
                        paragraph = cells.isNotEmpty() && (cell.paragraph || cell.offset == 0)))
                }
            }
        }
    }

    private fun nearest(x: Float, y: Float): Int {
        var distance = Float.MAX_VALUE
        var index = 0
        for (i in cells.indices) {
            val box = cells[i].box
            val dx = maxOf(0f, box.left - x, x - box.right)
            val dy = maxOf(0f, box.top - y, y - box.bottom)
            val score = dx * dx + dy * dy
            if (score < distance) { distance = score; index = i }
            if (score == 0f) break
        }
        return index
    }

    // Kumi 側で文字を描画済みなので、TextView には文字の占める幅と高さだけを渡す。
    private class Advance(val width: Int, val height: Int) : ReplacementSpan() {
        override fun getSize(paint: Paint, text: CharSequence, start: Int, end: Int, fm: Paint.FontMetricsInt?): Int {
            fm?.apply {
                top = -height
                ascent = -height
                descent = 0
                bottom = 0
            }
            return width
        }

        override fun draw(canvas: Canvas, text: CharSequence, start: Int, end: Int, x: Float,
                          top: Int, y: Int, bottom: Int, paint: Paint) {}
    }

    private val starts = ArrayList<Int>()

    // 横書きの見開きでは、右のページの先頭が左のページの末尾より上にある。TextView の行は
    // 上から順にしか並ばないため、後のページを画面一枚分ずつ下にずらして渡す。連続表示で
    // 複数の区間が見えるときは、画面と同じ順に並ぶのでずらさない。
    private var stacked = false
    private fun shift(cell: Cell) = if (stacked) cell.surface * view.height else 0

    private fun prepare(point: PointF): TextView? {
        clear()
        if (body?.isSelectable == false) return null
        loadCells()
        if (cells.isEmpty()) return null
        val initial = RectF(cells[nearest(point.x, point.y)].box)
        initial.inset(-12 * density, -12 * density)
        if (!initial.contains(point.x, point.y)) { clear(); return null }
        val vertical = cells.first().vertical
        stacked = paged && !vertical && cells.last().surface > 0
        val width = if (vertical) view.height else view.width
        val height = if (vertical) view.width else view.height + shift(cells.last())
        // 縦書きの一列を TextView の一行として扱う。本文には折り返し用の改行を加えず、
        // 行末の残り幅を最後の文字に含めて、コピー、共有、翻訳で同じ文字列を渡す。
        val value = SpannableStringBuilder()
        starts.clear()
        val boxes = cells.map {
            if (vertical) RectF(it.box.top, view.width - it.box.right, it.box.bottom, view.width - it.box.left)
            else RectF(it.box).apply { offset(0f, shift(it).toFloat()) }
        }
        var x = 0
        var y = boxes.first().top.roundToInt()
        for ((i, cell) in cells.withIndex()) {
            val box = boxes[i]
            val next = boxes.getOrNull(i + 1)
            val wrap = next != null && next.centerY() > box.bottom
            if (cell.paragraph) value.append('\n')
            starts.add(value.length)
            value.append(cell.text)
            val end = if (wrap && !cells[i + 1].paragraph) width else box.right.roundToInt().coerceAtMost(width)
            val bottom = if (wrap) next.top.roundToInt() else box.bottom.roundToInt()
            value.setSpan(Advance(max(1, end - x), max(1, bottom - y)),
                starts.last(), value.length, Spanned.SPAN_EXCLUSIVE_EXCLUSIVE)
            x = if (wrap || cells.getOrNull(i + 1)?.paragraph == true) 0 else end
            if (wrap) y = bottom
        }
        val widget = object : TextView(view.context) {
            override fun startActionMode(callback: ActionMode.Callback, type: Int): ActionMode? {
                if (editor !== this) return null
                if (!managedHandles || type != ActionMode.TYPE_FLOATING) return super.startActionMode(callback, type)
                // 標準ハンドルの別ウィンドウにドラッグを渡すと、端に指が止まったことを
                // 本文側で検出できない。標準メニューだけを親で開き、ハンドルは本文側で動かす。
                mode = view.startActionMode(SelectionActions(callback), type)
                return null
            }

            override fun onDraw(canvas: Canvas) {
                if (!ownHighlight) super.onDraw(canvas)
            }

            override fun onSelectionChanged(selStart: Int, selEnd: Int) {
                super.onSelectionChanged(selStart, selEnd)
                if (editor === this) view.invalidate()
                if (selStart == selEnd && editor === this && !dragging) {
                    post { if (editor === this && !hasSelection() && !dragging) clear() }
                }
            }
            override fun onTextContextMenuItem(id: Int): Boolean {
                if (id == android.R.id.copy) {
                    copy()
                    return true
                }
                if (id == android.R.id.selectAll && extended && cells.isNotEmpty()) {
                    // 読み込み済みでも、まだ表示していないページまで選ばない。
                    Selection.setSelection(text as Spannable, min(selectionStart, cells.first().offset),
                        max(selectionEnd, cells.last().range.last + 1))
                    return true
                }
                return super.onTextContextMenuItem(id)
            }
        }.apply {
            includeFontPadding = false
            setTextSize(TypedValue.COMPLEX_UNIT_PX, 1f)
            setPadding(0, boxes.first().top.roundToInt(), 0, 0)
            textDirection = View.TEXT_DIRECTION_LTR
            // SDK 35 の注釈は LineBreaker を要求する。API 23 の Layout と同じ定数値が埋め込まれる。
            @Suppress("InlinedApi")
            breakStrategy = LineBreaker.BREAK_STRATEGY_SIMPLE
            hyphenationFrequency = Layout.HYPHENATION_FREQUENCY_NONE
            setTextIsSelectable(true)
            text = value
            if (vertical) {
                pivotX = 0f
                pivotY = 0f
                rotation = 90f
                translationX = height.toFloat()
            }
        }
        editor = widget
        view.addView(widget, FrameLayout.LayoutParams(width, height))
        widget.measure(View.MeasureSpec.makeMeasureSpec(width, View.MeasureSpec.EXACTLY),
            View.MeasureSpec.makeMeasureSpec(height, View.MeasureSpec.EXACTLY))
        widget.layout(0, 0, width, height)
        widget.requestFocus()
        return widget
    }

    fun select(from: PointF, to: PointF): Boolean {
        val widget = prepare(from) ?: return false
        val a = nearest(from.x, from.y)
        val b = nearest(to.x, to.y)
        setSelection(widget, a, b)
        return true
    }

    private fun setSelection(widget: TextView, a: Int, b: Int) {
        val end = max(a, b)
        Selection.setSelection(widget.text as Spannable, starts[min(a, b)], starts[end] + cells[end].text.length)
    }

    private fun send(widget: TextView, event: MotionEvent) {
        val copy = MotionEvent.obtain(event)
        if (widget.rotation != 0f) copy.setLocation(event.y, view.width - event.x)
        else if (stacked) copy.setLocation(event.x, event.y + shift(cells[nearest(event.x, event.y)]))
        widget.onTouchEvent(copy)
        copy.recycle()
    }

    private val gestures by lazy {
        GestureDetector(view.context, object : GestureDetector.SimpleOnGestureListener() {
            override fun onDown(e: MotionEvent) = true
            override fun onLongPress(e: MotionEvent) {
                if (!view.isAttachedToWindow) return
                val widget = prepare(PointF(e.x, e.y)) ?: return
                body?.cancelScrolling(e)
                view.parent?.requestDisallowInterceptTouchEvent(true)
                offset.set(0f, 0f)
                finger.set(e.x, e.y)
                dragging = true
                send(widget, e)
                widget.cancelLongPress()
                widget.performLongClick()
            }
        })
    }

    fun touch(event: MotionEvent): Boolean {
        if (adjustHandle(event)) return true
        if (event.actionMasked == MotionEvent.ACTION_DOWN && editor != null) clear()
        val widget = editor
        if (!dragging || widget == null) {
            gestures.onTouchEvent(event)
            return false
        }
        if (event.actionMasked == MotionEvent.ACTION_MOVE) {
            if (fixed == null) fixed = selectedOffsets() ?: cells[nearest(finger.x, finger.y)].range
            track(event)
        }
        if (!extended) send(widget, event)
        when (event.actionMasked) {
            MotionEvent.ACTION_UP -> {
                dragging = false
                finishDrag()
            }
            MotionEvent.ACTION_CANCEL, MotionEvent.ACTION_POINTER_DOWN -> clear()
        }
        return true
    }

    private var mode: ActionMode? = null
    private var adjusting = false
    private var magnifier: Magnifier? = null

    private fun endAdjustment() {
        if (Build.VERSION.SDK_INT >= 28) magnifier?.dismiss()
        magnifier = null
        adjusting = false
    }

    private var anchor = 0
    private val offset = PointF()
    private val handles by lazy {
        val value = TypedValue()
        listOf(android.R.attr.textSelectHandleLeft, android.R.attr.textSelectHandleRight).map { attr ->
            if (view.context.theme.resolveAttribute(attr, value, true) && value.resourceId != 0)
                view.context.getDrawable(value.resourceId) else null
        }
    }

    private fun selectedCells(): IntRange? {
        val widget = editor ?: return null
        if (!managedHandles || !widget.hasSelection()) return null
        val a = min(widget.selectionStart, widget.selectionEnd)
        val b = max(widget.selectionStart, widget.selectionEnd)
        val first = cells.indices.firstOrNull { starts[it] + cells[it].text.length > a } ?: return null
        val last = starts.indexOfLast { it < b }
        return if (first >= 0 && last >= first) first..last else null
    }

    private fun handleBounds(first: Boolean, box: RectF): RectF {
        val drawable = handles[if (first) 0 else 1]
        val w = drawable?.intrinsicWidth?.toFloat() ?: 0f
        val h = drawable?.intrinsicHeight?.toFloat() ?: 0f
        if (cells.firstOrNull()?.vertical == false) {
            val left = if (first) box.left - w * 0.75f else box.right - w * 0.25f
            val x = left.coerceIn(0f, max(0f, view.width - w))
            val y = box.bottom.coerceIn(0f, max(0f, view.height - h))
            return RectF(x, y, x + w, y + h)
        }
        // 全選択では列が画面端にある。ハンドルが親の描画領域から切れない位置に収める。
        val top = if (first) box.top - w * 0.75f else box.bottom - w * 0.25f
        val y = top.coerceIn(0f, max(0f, view.height - w))
        val x = max(0f, box.left - h)
        return RectF(x, y, x + h, y + w)
    }

    private fun hasHandle(first: Boolean, range: IntRange): Boolean {
        val widget = editor ?: return false
        return if (first) widget.selectionStart >= starts[range.first]
            else widget.selectionEnd <= starts[range.last] + cells[range.last].text.length
    }

    // TextView の行の位置が画面と違うときは、選択した範囲も Kumi が塗る。
    private val ownHighlight get() = extended || stacked
    private val highlight = Paint()
    fun draw(canvas: Canvas) {
        val range = selectedCells() ?: return
        if (ownHighlight) {
            highlight.color = requireNotNull(editor).highlightColor
            for (i in range) canvas.drawRect(cells[i].box, highlight)
        }
        for ((i, handle) in handles.withIndex()) {
            if (handle == null || !hasHandle(i == 0, range)) continue
            val rect = handleBounds(i == 0, cells[if (i == 0) range.first else range.last].box)
            canvas.save()
            if (cells.first().vertical) {
                canvas.translate(rect.right, rect.top)
                canvas.rotate(90f)
            } else canvas.translate(rect.left, rect.top)
            handle.setBounds(0, 0, handle.intrinsicWidth, handle.intrinsicHeight)
            handle.draw(canvas)
            canvas.restore()
        }
    }

    private val Cell.range get() = offset until offset + text.length
    private fun selectedOffsets(): IntRange? {
        val widget = editor ?: return null
        if (extended) return min(widget.selectionStart, widget.selectionEnd) until
            max(widget.selectionStart, widget.selectionEnd)
        val range = selectedCells() ?: return null
        return cells[range.first].offset..cells[range.last].range.last
    }

    private fun stopEdge() {
        view.removeCallbacks(advance)
        direction = 0
        fixed = null
    }

    private fun finishDrag() {
        stopEdge()
        endAdjustment()
        mode?.invalidate()
        mode?.invalidateContentRect()
        mode?.hide(0)
    }

    private fun track(event: MotionEvent) {
        if (fixed == null) return
        finger.set(event.x, event.y)
        if (extended) extend()
        val edge = 32 * density
        val vertical = cells.firstOrNull()?.vertical ?: return
        val next = when {
            vertical && event.x < edge -> 1
            vertical && event.x > view.width - edge -> -1
            vertical -> 0
            usesPages && event.x > view.width - edge -> 1
            usesPages && event.x < edge -> -1
            event.y > view.height - edge -> 1
            event.y < edge -> -1
            else -> 0
        }
        if (next == direction) return
        direction = next
        view.removeCallbacks(advance)
        if (next != 0) view.postDelayed(advance, if (usesPages) 480 else 180)
    }

    private val advance = object : Runnable {
        override fun run() {
            if (!view.isAttachedToWindow || fixed == null || direction == 0) return
            moving = true
            val moved = try {
                move?.invoke(direction * if (usesPages) 1 else (8 * density).roundToInt()) ?: scrollBody()
            } finally { moving = false }
            if (!moved) return
            loadCells()
            val widget = editor ?: return
            // 画面外の文字も標準の共有・コピーに渡す。表示用の行幅はページをまたぐと使えない。
            starts.clear()
            cells.mapTo(starts) { it.offset }
            if (!extended || widget.text.length != content.length) {
                extended = true
                widget.text = content
            }
            extend()
            view.postDelayed(this, if (usesPages) 680 else 33)
        }
    }

    private fun scrollBody(): Boolean {
        val text = body ?: return false
        val step = (direction * (text.style.pageExtent ?: 8f) * density).roundToInt()
        val vertical = cells.firstOrNull()?.vertical == true
        val x = text.horizontalScrollView.scrollX
        val y = text.scrollView.scrollY
        if (vertical) text.horizontalScrollView.scrollBy(-step, 0) else text.scrollView.scrollBy(0, step)
        return x != text.horizontalScrollView.scrollX || y != text.scrollView.scrollY
    }

    private fun extend() {
        val fixed = fixed ?: return
        val widget = editor ?: return
        if (cells.isEmpty()) return
        val end = cells[nearest(finger.x + offset.x, finger.y + offset.y)].range
        Selection.setSelection(widget.text as Spannable, min(fixed.first, end.first), max(fixed.last, end.last) + 1)
        view.invalidate()
    }

    private fun adjustHandle(event: MotionEvent): Boolean {
        if (event.actionMasked == MotionEvent.ACTION_DOWN) {
            val range = selectedCells() ?: return false
            fun distance(first: Boolean): Float {
                if (!hasHandle(first, range)) return Float.MAX_VALUE
                val rect = handleBounds(first, cells[if (first) range.first else range.last].box)
                return PointF.length(event.x - rect.centerX(), event.y - rect.centerY())
            }
            val a = distance(true)
            val b = distance(false)
            if (min(a, b) > 26 * density) return false
            anchor = if (a < b) range.last else range.first
            val selected = selectedOffsets() ?: return false
            // 反対側のハンドルを越えても絵文字や結合文字の途中で切らない。
            val index = if (a < b) selected.last else selected.first
            val characters = BreakIterator.getCharacterInstance().apply { setText(content) }
            fixed = characters.preceding(index + 1) until characters.following(index)
            val box = cells[if (a < b) range.first else range.last].box
            offset.set(box.centerX() - event.x, box.centerY() - event.y)
            adjusting = true
            if (Build.VERSION.SDK_INT >= 28) {
                @Suppress("DEPRECATION")
                magnifier = Magnifier(view)
            }
            mode?.hide(-1)
            view.parent?.requestDisallowInterceptTouchEvent(true)
        }
        if (!adjusting) return false
        if (event.actionMasked == MotionEvent.ACTION_MOVE || event.actionMasked == MotionEvent.ACTION_UP) {
            track(event)
            if (!extended) {
                val end = nearest(event.x + offset.x, event.y + offset.y)
                editor?.let { setSelection(it, anchor, end) }
            }
        }
        when (event.actionMasked) {
            MotionEvent.ACTION_MOVE -> if (Build.VERSION.SDK_INT >= 28) {
                magnifier?.show(event.x + offset.x, event.y + offset.y)
            }
            MotionEvent.ACTION_UP -> finishDrag()
            MotionEvent.ACTION_CANCEL, MotionEvent.ACTION_POINTER_DOWN -> clear()
        }
        return true
    }

    private inner class SelectionActions(private val native: ActionMode.Callback) : ActionMode.Callback2() {
        override fun onCreateActionMode(mode: ActionMode, menu: Menu): Boolean {
            if (!native.onCreateActionMode(mode, menu)) return false
            actions.forEachIndexed { index, action -> menu.add(Menu.NONE, FIRST_ACTION + index, 0, action.title) }
            return true
        }
        override fun onPrepareActionMode(mode: ActionMode, menu: Menu) = native.onPrepareActionMode(mode, menu)
        override fun onActionItemClicked(mode: ActionMode, item: MenuItem): Boolean {
            actions.getOrNull(item.itemId - FIRST_ACTION)?.let {
                it.handler()
                return true
            }
            val handled = native.onActionItemClicked(mode, item)
            if (item.itemId == android.R.id.selectAll) {
                mode.invalidate()
                mode.invalidateContentRect()
            } else if (handled) mode.finish()
            return handled
        }

        override fun onGetContentRect(mode: ActionMode, view: View, outRect: Rect) {
            val bounds = RectF()
            val range = selectedCells() ?: return
            for (i in range) bounds.union(cells[i].box)
            if (hasHandle(true, range)) bounds.union(handleBounds(true, cells[range.first].box))
            if (hasHandle(false, range)) bounds.union(handleBounds(false, cells[range.last].box))
            bounds.roundOut(outRect)
        }

        override fun onDestroyActionMode(action: ActionMode) {
            if (mode === action) mode = null
            native.onDestroyActionMode(action)
        }
    }

    private companion object {
        // OS が使う項目の番号と重ならない値。
        const val FIRST_ACTION = 0x50494e
    }
}

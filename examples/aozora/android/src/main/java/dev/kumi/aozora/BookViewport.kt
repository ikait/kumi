package dev.kumi.aozora

import android.annotation.SuppressLint
import android.content.Context
import android.animation.ValueAnimator
import android.os.SystemClock
import kotlin.math.abs
import android.graphics.Rect
import android.graphics.Color
import android.view.GestureDetector
import android.view.MotionEvent
import android.view.View
import android.view.ViewConfiguration
import android.graphics.Canvas
import android.graphics.ColorFilter
import android.graphics.Paint
import android.graphics.PixelFormat
import android.graphics.RectF
import android.graphics.drawable.ColorDrawable
import android.graphics.drawable.Drawable
import dev.kumi.reader.ReaderMotion
import dev.kumi.reader.PageTaps
import android.widget.FrameLayout
import android.widget.OverScroller
import dev.kumi.KumiDocument
import dev.kumi.KumiPosition
import dev.kumi.KumiTextStyle
import dev.kumi.KumiTextView
import dev.kumi.KumiSelectionAction
import dev.kumi.KumiSelectionView
import kotlin.math.sign
import kotlin.math.ceil
import kotlin.math.roundToInt

/**
 * 読み始めからの距離を px で持ち、縦書きの座標への変換は表示時だけ行う。
 *
 * extent は一ページ、または連続表示の一画面の長さ。ページ送りの stop は一度にめくる画面の番号で、
 * 見開きでは 2 ページを含む。
 */
class BookLayout(val lengths: List<Float>, val extent: Int, val paged: Boolean, bookMargin: Int = 0,
                 private val columns: Int = 1) {
    val starts = lengths.runningFold(bookMargin) { start, length ->
        // ページ末尾の余白を含む。dp からの変換誤差で空ページを作らない。
        start + if (paged) (length / extent).roundToInt().coerceAtLeast(1) * extent
                else ceil(length).toInt()
    }
    val pageCount = (starts.last() / extent).coerceAtLeast(1)
    /** 一画面に入る本文の長さ。 */
    val span = extent * columns
    val end = if (paged) (pageCount - 1) / columns * span
        else (starts.last() + bookMargin - extent).coerceAtLeast(0)
    // 連続時はスクロール距離そのものをスライダーの単位にする。
    val lastStop = if (paged) end / span else end
    fun stopAt(distance: Int) = if (paged) distance / span else distance
    fun distanceTo(stop: Int) = if (paged) stop * span else stop
    fun pageAt(distance: Int) = (distance / extent).coerceIn(0, pageCount - 1)

    /** 一画面に並ぶページ。奇数ページで終わる作品の最後の見開きは一枚になる。 */
    fun pagesIn(stop: Int): IntRange {
        val first = stop.coerceIn(0, lastStop) * columns
        return first until minOf(first + columns, pageCount)
    }

    fun section(distance: Int): Int {
        val index = starts.binarySearch(distance)
        return if (index >= 0) index else (-index - 2).coerceAtLeast(0)
    }

    fun constrained(value: Int): Int {
        val distance = value.coerceIn(0, end)
        return if (paged) distance / span * span else distance
    }
}

/** 本文の下に敷く印。本文の座標で描くので、スクロールやページ送りに合わせた計算は要らない。 */
private class MarkDrawable(private val marks: List<Pair<RectF, Int>>, private val radius: Float) : Drawable() {
    private val paint = Paint(Paint.ANTI_ALIAS_FLAG)
    override fun draw(canvas: Canvas) = marks.forEach { (rect, color) ->
        paint.color = color
        val round = minOf(radius, rect.width() / 2, rect.height() / 2)
        canvas.drawRoundRect(rect, round, round, paint)
    }
    override fun setAlpha(alpha: Int) {}
    override fun setColorFilter(filter: ColorFilter?) { paint.colorFilter = filter }
    @Deprecated("Deprecated in Java")
    override fun getOpacity() = PixelFormat.TRANSLUCENT
}

class BookViewport(context: Context) : FrameLayout(context) {
    data class Format(val width: Int, val height: Int, val density: Float, val vertical: Boolean,
                      val paged: Boolean, val style: KumiTextStyle, val sideInset: Int = 0,
                      /** 本文の文字サイズ（dp）。文中の画像を文字に合わせるのに使う。 */
                      val fontSize: Float = 18f,
                      val columns: Int = 1, val gutter: Int = 0) {
        // 縦書きの連続表示では作品の両端だけに余白を置き、途中の列は画面端まで描く。
        val bookMargin get() = if (vertical && !paged) sideInset else 0
        val textWidth get() = if (vertical && !paged) width
            else (width - 2 * sideInset - (columns - 1) * gutter) / columns
        val extent get() = if (vertical) textWidth else height

        /** 画面の左端からページの左端まで。縦書きは右、横書きは左のページから読む。 */
        fun pageX(page: Int) = if (columns == 1 || (page % 2 == 0) != vertical) sideInset
            else width - sideInset - textWidth

        /** widths は各区間を測るのに必要な幅。previous と原文が同じ区間は、測り直さずに前の長さを使う。 */
        fun measure(sections: List<String>, widths: FloatArray? = null,
                    previous: Pair<List<String>, BookLayout>? = null): BookLayout {
            val lengths = sections.mapIndexed { index, source ->
                if (Thread.currentThread().isInterrupted) throw InterruptedException()
                if (previous != null && previous.first.getOrNull(index) == source) return@mapIndexed previous.second.lengths[index]
                val widthDp = if (vertical && !paged) widths?.get(index) ?: 1f else textWidth / density
                val size = style.measureXhtml(source, widthDp, height / density, density)
                (if (vertical) size.x else size.y) * density
            }
            return BookLayout(lengths, extent, paged, bookMargin, columns)
        }

        companion object {
            /**
             * 見開きにするのは横長で、二分しても一ページに十分な行数と行長が残る画面だけ。
             * 端末の種類では決めず、画面分割や折りたたみで狭くなれば単ページに戻す。単位は dp。
             */
            fun fitsSpread(width: Float, height: Float) = width > height && width >= 720 && height >= 480
        }
    }

    private var selection: KumiSelectionView? = null
    private val visible = mutableMapOf<Int, KumiTextView>()
    private var sections = emptyList<String>()
    private var headings = emptyList<Heading>()
    private val destinations = mutableMapOf<Int, Int>()
    // 印の矩形は書式が変わるまで同じなので、同じ区間の隣のページでは測り直さない。
    private val markRects = mutableMapOf<BookRange, List<RectF>>()
    /** 検索で見つけた箇所。原文の範囲で持ち、書式を変えたあとも同じ言葉に付ける。 */
    var found: BookRange? = null
        set(value) {
            if (field == value) return
            field = value
            drawMarks()
        }
    data class Marker(val id: String, val range: BookRange, val hasNote: Boolean)
    /** 利用者が付けたマーカー。 */
    var markers = emptyList<Marker>()
        set(value) {
            if (field == value) return
            field = value
            drawMarks()
        }
    /** 選択メニューに加える操作。 */
    var selectionActions = emptyList<KumiSelectionAction>()
        set(value) {
            field = value
            selection?.actions = value
        }
    val selectedRanges get() = selection?.selectedRanges.orEmpty().map { BookRange(it.section, it.start, it.end) }
    fun clearSelection() { selection?.clearSelection() }
    /** マーカーを押したときに呼ぶ。 */
    var onMarker: (String) -> Unit = {}
    private lateinit var format: Format
    private lateinit var book: BookLayout
    private var distance = 0
    // 復元や移動で指定された本文の位置。見開きの後のページにあるとき、画面の先頭を読書位置に
    // すると、回転や開閉で組み直すたびに前のページへ戻ってしまう。
    private var focus: Pair<Int, KumiPosition>? = null
    private val fling = OverScroller(context)
    private var plates: IllustrationPlates? = null
    private var touching = false
    /** 指での操作やページ送りの途中。本文を差し替えると操作が途切れる。 */
    val isBusy get() = touching || !fling.isFinished || motion.fraction != 0f || motion.edge != 0f ||
        scrubbing != null || scrubOrigin != null || selection?.selectedText != null
    var onRetryIllustrations: () -> Unit = {}
    var onProgress: (Int, Int) -> Unit = { _, _ -> }
    var onCenter: () -> Unit = {}
    val currentStop get() = book.stopAt(distance)
    var taps = PageTaps.load(context)
    var effect = PageEffect.load(context.getSharedPreferences("library", Context.MODE_PRIVATE))
    internal val paperLayer = object : View(context) {
        override fun onDraw(canvas: Canvas) {
            val animation = scrubbing
            if (animation != null) leaf?.draw(canvas, animation.animatedValue as Float, sheets)
            else if (motion.fraction != 0f) leaf?.draw(canvas, abs(motion.fraction), 1)
        }
    }
    private var leaf: PageCurl? = null
    private var leafDelta = 0
    private var scrubbing: ValueAnimator? = null
    private var sheets = 1
    private var lastPreview = 0L
    private var scrubOrigin: Int? = null
    private val motion = ReaderMotion(this,
        { delta -> currentStop + delta in 0..book.lastStop },
        ::drawPages,
        { delta -> render(book.distanceTo(currentStop + delta)) })

    fun turn(delta: Int) {
        selection?.clearSelection()
        if (visible.isEmpty() || !format.paged) return
        clearLeaf()
        if (effect == PageEffect.NONE || !animationsEnabled(context)) jump(currentStop + delta)
        else motion.turn(delta)
    }
    /** 指定した画面に並ぶページの番号（0 始まり）。 */
    fun pagesAt(stop: Int) = book.pagesIn(stop)
    val pageCount get() = book.pageCount

    /** 画面の先頭にある文字の位置。本文の位置を指定して移動した後は、動かすまでその位置。 */
    val position: KumiPosition?
        get() {
            if (visible.isEmpty()) return null
            return focus?.takeIf { it.first == distance }?.second ?: roughPosition?.let(::firstCharacter)
        }

    // 文字参照を含む段落や、ページをまたぐルビでは、SDK の表示位置に前のページの文字が返る。画面の先頭にある文字まで進める。
    private fun firstCharacter(rough: KumiPosition): KumiPosition {
        val section = rough.chapter.toIntOrNull()?.takeIf { it in sections.indices } ?: return rough
        val end = sections[section].codePointCount(0, sections[section].length)
        // タグやルビの読みには表示位置がないので、次に位置の分かる文字で比べる。
        fun isBeforePage(offset: Int) = (offset until end)
            .firstNotNullOfOrNull { startOf(BookRange(section, it, it + 1)) }?.let(::isBeforePage) == true
        if (!isBeforePage(rough.offset)) return rough
        var low = rough.offset
        var high = end
        while (low < high) {
            val middle = (low + high) / 2
            if (isBeforePage(middle)) low = middle + 1 else high = middle
        }
        // タグの位置からは同じ場所に戻れないので、画面にある最初の文字か挿絵の位置にする。
        val source = sections[section]
        var index = source.offsetByCodePoints(0, low)
        for (offset in low until end) {
            val start = if (source.startsWith("<img", index)) imageStart(section, offset)
                else startOf(BookRange(section, offset, offset + 1))
            if (start != null && !isBeforePage(start)) return rough.copy(offset = offset)
            index = source.offsetByCodePoints(index, 1)
        }
        return rough
    }

    // 挿絵の範囲なら、その先頭までの距離。取得できずに代替テキストで表示しているときは null。
    private fun imageStart(range: BookRange): Int? {
        if (visible.keys.none { sectionOf(it) == range.section }) return null
        val source = sections[range.section]
        return if (source.startsWith("<img", source.offsetByCodePoints(0, range.start))) imageStart(range.section, range.start) else null
    }

    private fun imageStart(section: Int, offset: Int): Int? {
        val text = visible.entries.firstOrNull { sectionOf(it.key) == section }?.value ?: return null
        val point = text.readingPoint(offset) ?: return null
        return book.starts[section] + if (format.vertical) text.scrollView.width - point.x else point.y
    }

    private val roughPosition: KumiPosition?
        get() {
            if (visible.isEmpty()) return null
            if (distance == 0) return KumiPosition("0")
            if (format.paged) return visible[book.pageAt(distance)]?.position
            val index = book.section(distance)
            val text = visible[index] ?: return null
            val clip = Rect(0, 0, format.width, format.height)
            clip.offset(-text.translationX.roundToInt(), -text.translationY.roundToInt())
            return text.positionIn(clip) ?: visible[index + 1]?.position ?: text.position
        }

    val currentHeading: Int?
        get() {
            if (visible.isEmpty()) return null
            // 見開きの後のページで始まる章も、画面に見えているので現在の章に含める。
            val section = book.section(if (format.paged) book.pagesIn(currentStop).last * book.extent else distance)
            return headings.indices.lastOrNull { i ->
                val item = headings[i]
                if (item.section != section) item.section < section || distance >= book.end
                else (destinations[i] ?: Int.MAX_VALUE) <= distance
            }
        }

    fun jumpToHeading(index: Int) {
        if (index !in headings.indices) return
        // 未表示の区間は本文ビューを一度だけ組んで、現在の書式での移動先を求める。
        if (index !in destinations) {
            val section = headings[index].section
            surface(section, key = firstKey(section))
        }
        destinations[index]?.let {
            jump(book.stopAt(it))
            if (!headings[index].opensBook) focus = distance to headings[index].position
        }
    }

    private fun sectionOf(key: Int) = if (format.paged) book.section(key * book.extent) else key
    private fun firstKey(section: Int) = if (format.paged) book.pageAt(book.starts[section]) else section

    private fun rects(range: BookRange, text: KumiTextView) =
        markRects.getOrPut(range) { text.textRects(range.start, range.end) }

    private fun drawMarks() {
        for ((key, text) in visible) drawMarks(text, sectionOf(key))
    }

    private fun drawMarks(text: KumiTextView, section: Int) {
        val marks = ArrayList<Pair<RectF, Int>>()
        val markers = markers.filter { it.range.section == section }
        for (marker in markers) rects(marker.range, text).mapTo(marks) { it to context.getColor(R.color.marker) }
        // 重なったマーカーに隠れないよう、メモの線は塗りのあとに描く。縦書きのルビは右にあるので左に引く。
        val line = 2 * format.density
        for (marker in markers) if (marker.hasNote) rects(marker.range, text).mapTo(marks) {
            val rect = if (format.vertical) RectF(it.left - line / 2, it.top, it.left + line / 2, it.bottom)
                else RectF(it.left, it.bottom - line / 2, it.right, it.bottom + line / 2)
            rect to context.getColor(R.color.note)
        }
        found?.takeIf { it.section == section }?.let { range ->
            rects(range, text).mapTo(marks) { it to context.getColor(R.color.found) }
        }
        text.renderer.background = if (marks.isEmpty()) ColorDrawable(Color.TRANSPARENT)
            else MarkDrawable(marks, 3 * format.density)
    }

    /** 指定した位置にあるマーカー。重なっていれば、手前に描いた方。 */
    fun markerAt(x: Float, y: Float): String? {
        val margin = 3 * format.density
        for ((key, text) in visible) {
            if (format.paged && key !in book.pagesIn(currentStop)) continue
            if (x < text.x || x >= text.x + text.width || y < text.y || y >= text.y + text.height) continue
            val localX = x - text.x + text.horizontalScrollView.scrollX
            val localY = y - text.y + text.scrollView.scrollY
            markers.lastOrNull { marker ->
                marker.range.section == sectionOf(key) && rects(marker.range, text).any {
                    localX >= it.left - margin && localX <= it.right + margin && localY >= it.top - margin && localY <= it.bottom + margin
                }
            }?.let { return it.id }
        }
        return null
    }

    /** 範囲の先頭の、読み始めからの距離。区間が表示されていないか、文字のない範囲なら null。 */
    fun startOf(range: BookRange): Int? {
        val text = visible.entries.firstOrNull { sectionOf(it.key) == range.section }?.value ?: return null
        val first = (markRects[range] ?: text.textRects(range.start, range.end)).firstOrNull() ?: return null
        val local = if (format.vertical) text.scrollView.width - first.right else first.top
        return book.starts[range.section] + local.roundToInt().coerceAtLeast(0)
    }

    /** 組版の端数を除いて、画面の先頭より前にあるか。 */
    fun isBeforePage(start: Int) = start < distance - format.density

    /** 範囲の先頭が画面に出ているか。 */
    fun showsStart(range: BookRange): Boolean {
        val start = imageStart(range) ?: startOf(range) ?: return false
        return !isBeforePage(start) && start < distance + book.span - format.density
    }

    // 読み始めからの距離に直した、本文の範囲の両端。
    private fun extentOf(range: BookRange): IntRange? {
        val rects = markRects[range]?.takeIf { it.isNotEmpty() } ?: return null
        val text = visible.entries.firstOrNull { sectionOf(it.key) == range.section }?.value ?: return null
        val width = text.scrollView.width
        val first = if (format.vertical) width - rects.first().right else rects.first().top
        val last = if (format.vertical) width - rects.last().left else rects.last().bottom
        val start = book.starts[range.section]
        // dp からの変換の端数で、ページ先頭の行が直前のページに入らないようにする。
        val from = first.roundToInt().coerceAtLeast(0)
        return start + from..start + maxOf(from, last.roundToInt())
    }

    /** 検索で見つけた箇所が画面に出ているか。 */
    val showsFound: Boolean
        get() {
            val range = found?.takeIf { visible.isNotEmpty() }?.let(::extentOf) ?: return false
            return range.last > distance && range.first < distance + book.span
        }

    /** context は、連続表示で前の文も読めるように画面の端から少し離すかどうか。 */
    fun jump(range: BookRange, context: Boolean = true) {
        if (visible.isEmpty() || range.section !in sections.indices) return
        rects(range, surface(range.section, key = firstKey(range.section)))
        val target = imageStart(range) ?: extentOf(range)?.first ?: return
        jump(book.stopAt(book.constrained(target - if (format.paged || !context) 0 else book.extent / 4)))
        if (format.paged) focus = distance to KumiPosition(range.section.toString(), range.start)
    }

    private fun distanceOf(anchor: KumiPosition?, text: KumiTextView, section: Int): Int {
        val offset = anchor?.offset?.takeIf { it > 0 }
        val line = offset?.let(text::readingPoint)?.let { if (format.vertical) text.scrollView.width - it.x else it.y }
        // 同じ原文範囲を共有する文字では、範囲の最初の行が返る。文字が別の行にあれば、文字の位置を使う。
        val box = offset?.let { text.textRects(it, it + 1).firstOrNull() }
        val character = box?.let { if (format.vertical) text.scrollView.width - it.right else it.top }?.roundToInt()
        val size = box?.let { if (format.vertical) it.width() else it.height() } ?: 0f
        val local = if (line != null && character != null && abs(character - line) > size) character else line ?: character
        if (section == 0 && local == null) return 0
        return book.starts[section] + (local ?: 0).coerceAtLeast(0)
    }

    fun install(parts: List<String>, next: Format, layout: BookLayout, anchor: KumiPosition?,
                headings: List<Heading> = emptyList(), plates: IllustrationPlates? = null) {
        this.plates = plates
        plates?.onDecode = ::redrawIllustrations
        fling.forceFinished(true)
        clearLeaf()
        scrubOrigin = null
        motion.reset()
        sections = parts
        this.headings = headings
        destinations.clear()
        markRects.clear()
        focus = null
        format = next
        book = layout
        selection = null
        removeAllViews()
        visible.clear()
        val index = anchor?.chapter?.toIntOrNull()?.takeIf { it in parts.indices } ?: 0
        val view = surface(index, anchor?.offset ?: 0)
        val target = distanceOf(anchor, view, index)
        if (format.paged) {
            visible.clear()
            visible[book.pageAt(target)] = view
        }
        render(target)
        if (anchor != null && anchor.chapter.toIntOrNull() == index) focus = distance to anchor
        val overlay = KumiSelectionView(context, format.paged, surfaces = {
            if (format.paged) book.pagesIn(currentStop).mapNotNull { page -> visible[page]?.let { sectionOf(page) to it } }
            else visible.toList()
        }, move = { amount ->
            val targetDistance = book.constrained(distance + book.distanceTo(amount))
            val moved = targetDistance != distance
            if (moved) render(targetDistance)
            moved
        })
        overlay.actions = selectionActions
        selection = overlay
        addView(overlay, format.width, format.height)
        overlay.measure(MeasureSpec.makeMeasureSpec(format.width, MeasureSpec.EXACTLY),
            MeasureSpec.makeMeasureSpec(format.height, MeasureSpec.EXACTLY))
        overlay.layout(0, 0, format.width, format.height)
    }

    private fun surface(index: Int, offset: Int = 0, key: Int = index) = visible.getOrPut(key) {
        KumiTextView(context).apply {
            isSelectable = false
            style = format.style
            renderer.imageProvider = plates?.provider(index)
            scrollView.isVerticalScrollBarEnabled = false
            horizontalScrollView.isHorizontalScrollBarEnabled = false
            show(sections[index], KumiDocument.Format.XHTML, KumiPosition(index.toString(), offset))
            this@BookViewport.addView(this, selection?.let { this@BookViewport.indexOfChild(it) } ?: -1,
                LayoutParams(format.textWidth, format.height))
            measure(MeasureSpec.makeMeasureSpec(format.textWidth, MeasureSpec.EXACTLY),
                MeasureSpec.makeMeasureSpec(format.height, MeasureSpec.EXACTLY))
            layout(0, 0, format.textWidth, format.height)
            drawMarks(this, index)
            for (i in headings.indices) {
                if (headings[i].section != index || i in destinations) continue
                val point = readingPoint(headings[i].offset) ?: continue
                val local = if (format.vertical) scrollView.width - point.x else point.y
                destinations[i] = if (headings[i].opensBook) 0
                    else book.constrained(book.starts[index] + maxOf(0, local))
            }
        }
    }

    fun redrawIllustrations() {
        for (text in visible.values) text.renderer.invalidate()
    }

    /** 取得できなかった挿絵の枠の中か。座標はこのビューの px。 */
    fun canRetryIllustration(x: Float, y: Float): Boolean {
        val plates = plates ?: return false
        return visible.any { (key, text) ->
            if (format.paged && key !in book.pagesIn(currentStop)) return@any false
            val index = if (format.paged) sectionOf(key) else key
            val localX = x - text.translationX
            val localY = y - text.translationY
            if (localX < 0 || localX >= text.width || localY < 0 || localY >= text.height) return@any false
            plates.items[index].any { item ->
                val corner = if (plates.canRetry(item)) text.readingPoint(item.illustration.start) else null
                if (corner == null) return@any false
                val right = (corner.x - text.horizontalScrollView.scrollX).toFloat()
                val top = (corner.y - text.scrollView.scrollY).toFloat()
                localX in (right - item.box.size.width * format.density)..right &&
                    localY in top..(top + item.box.size.height * format.density)
            }
        }
    }

    private fun clearLeaf() {
        scrubbing?.cancel()
        scrubbing = null
        leaf = null
        leafDelta = 0
        paperLayer.invalidate()
        invalidate()
    }

    private fun textsOn(stop: Int) = book.pagesIn(stop).mapNotNull { visible[it] }

    private fun capture(delta: Int): PageCurl? = textsOn(currentStop).takeIf { it.isNotEmpty() }?.let {
        PageCurl.capture(paperLayer, this, it, context.getColor(R.color.paper), (delta > 0) == format.vertical, leaf,
            spread = format.columns > 1)
    }

    fun scrub(stop: Int, finished: Boolean) {
        if (visible.isEmpty()) return
        if (!format.paged || effect == PageEffect.NONE || !animationsEnabled(context)) {
            if (finished) jump(stop)
            return
        }
        if (scrubOrigin == null) scrubOrigin = currentStop
        if (finished) scrubOrigin = null
        val now = SystemClock.uptimeMillis()
        val delta = stop - currentStop
        if (delta == 0 || (!finished && now - lastPreview < 90)) return
        lastPreview = now
        val page = capture(delta)
        val origin = scrubOrigin
        jump(stop)
        scrubOrigin = origin
        leaf = page ?: return
        page.captureBack(paperLayer, this, textsOn(currentStop))
        sheets = abs(delta).coerceAtMost(3)
        scrubbing = ValueAnimator.ofFloat(0f, 1f).apply {
            duration = if (finished) 210L else 145L
            addUpdateListener { paperLayer.invalidate() }
            addListener(object : android.animation.AnimatorListenerAdapter() {
                override fun onAnimationEnd(animation: android.animation.Animator) {
                    leaf = null
                    scrubbing = null
                    paperLayer.invalidate()
                }
            })
        }
        scrubbing?.start()
    }

    fun cancelScrub() {
        scrubOrigin?.let { jump(it) }
        lastPreview = 0
    }

    override fun onDetachedFromWindow() {
        clearLeaf()
        motion.reset()
        super.onDetachedFromWindow()
    }

    fun jump(stop: Int) {
        clearLeaf()
        scrubOrigin = null
        selection?.clearSelection()
        fling.forceFinished(true)
        motion.reset()
        render(book.distanceTo(stop))
    }

    // 組版上は同じ区間でも、ページごとに固定した表示位置を持たせて左右に並べる。
    private fun drawPages(fraction: Float) {
        val delta = fraction.sign.toInt()
        var lifted = false
        if (fraction == 0f) clearLeaf()
        else if (effect == PageEffect.CURL && leafDelta != delta && animationsEnabled(context)) {
            leaf = capture(delta)
            leafDelta = delta
            lifted = true
        }
        if (leaf != null) paperLayer.invalidate()
        val current = book.pagesIn(currentStop)
        // めくる途中は前後の見開きを一組ずつ持つ。
        val neighbor = if (delta == 0) IntRange.EMPTY else book.pagesIn(currentStop + delta)
        if (fraction != 0f && neighbor.all { it in visible }) {
            if (lifted) leaf?.captureBack(paperLayer, this, textsOn(currentStop + delta))
            invalidate()
            return
        }
        for (key in visible.keys.filter { it !in current && it !in neighbor }) removeView(visible.remove(key))
        fun place(page: Int) {
            val start = page * book.extent
            val section = book.section(start)
            val text = surface(section, key = page)
            val local = start - book.starts[section]
            if (format.vertical) text.horizontalScrollView.scrollTo(text.scrollView.width - format.textWidth - local, 0)
            else text.scrollView.scrollTo(0, local)
            text.translationX = format.pageX(page).toFloat()
            text.importantForAccessibility = if (page in current) IMPORTANT_FOR_ACCESSIBILITY_AUTO
                else IMPORTANT_FOR_ACCESSIBILITY_NO_HIDE_DESCENDANTS
        }
        current.forEach(::place)
        neighbor.forEach(::place)
        if (lifted) leaf?.captureBack(paperLayer, this, textsOn(currentStop + delta))
        invalidate()
    }

    override fun drawChild(canvas: Canvas, child: View, drawingTime: Long): Boolean {
        if (child === selection || !format.paged || motion.fraction == 0f) return super.drawChild(canvas, child, drawingTime)
        val current = book.pagesIn(currentStop).any { child === visible[it] }
        if (effect == PageEffect.NONE || leaf != null) {
            if (current == (leaf != null)) return false
            return super.drawChild(canvas, child, drawingTime)
        }
        // レンダラーは可視領域しか描かない。画面外で作った隣のページが白紙のまま
        // キャッシュされないよう、ビューの座標は固定し、描画時だけ左右へ動かす。
        val offset = if (current) 0f else motion.fraction.sign
        val shift = (motion.fraction - offset) * width
        canvas.save()
        canvas.translate(if (format.vertical) shift else -shift, 0f)
        val result = super.drawChild(canvas, child, drawingTime)
        canvas.restore()
        return result
    }

    override fun dispatchDraw(canvas: Canvas) {
        if (motion.edge == 0f) {
            super.dispatchDraw(canvas)
            return
        }
        canvas.save()
        if (format.vertical) canvas.translate(motion.edge, 0f) else canvas.translate(0f, -motion.edge)
        super.dispatchDraw(canvas)
        canvas.restore()
    }

    private fun render(value: Int) {
        distance = book.constrained(value)
        if (format.paged) {
            drawPages(0f)
            onProgress(currentStop, book.lastStop + 1)
            return
        }
        val first = book.section(distance)
        var index = first
        while (index < sections.size && book.starts[index] < distance + book.extent) {
            val text = surface(index)
            val local = distance - book.starts[index]
            // 末尾で内部の表示位置が止まったら、残りはビューごと移して次の区間をつなぐ。
            val margin = (format.width - format.textWidth) / 2
            if (format.vertical) {
                val overflow = text.scrollView.width - format.textWidth
                text.horizontalScrollView.scrollTo(overflow - local, 0)
                text.translationX = (margin + local - overflow + text.horizontalScrollView.scrollX).toFloat()
            } else {
                text.translationX = margin.toFloat()
                text.scrollView.scrollTo(0, local)
                text.translationY = (text.scrollView.scrollY - local).toFloat()
            }
            index++
        }
        for (key in visible.keys.filter { it !in first until index }) removeView(visible.remove(key))
        onProgress(currentStop, book.lastStop + 1)
    }

    private val gestures = GestureDetector(context, object : GestureDetector.SimpleOnGestureListener() {
        override fun onDown(e: MotionEvent): Boolean {
            fling.forceFinished(true)
            if (scrubbing != null) clearLeaf()
            motion.down()
            return true
        }

        override fun onSingleTapUp(e: MotionEvent): Boolean {
            // マーカーの上はページ送りより優先し、付けたメモを本文から直接開けるようにする。
            markerAt(e.x, e.y)?.let {
                onMarker(it)
                return true
            }
            if (canRetryIllustration(e.x, e.y)) {
                onRetryIllustrations()
                return true
            }
            val delta = if (format.paged) taps.step(e.x / width, format.vertical) else null
            if (delta == null) performClick() else turn(delta)
            return true
        }

        override fun onScroll(e1: MotionEvent?, e2: MotionEvent, dx: Float, dy: Float): Boolean {
            if (format.paged) motion.pan(e1, e2, format.vertical)
            else render(motion.scroll(distance.toFloat(), if (format.vertical) -dx else dy,
                book.end.toFloat(), format.extent).roundToInt())
            return true
        }

        override fun onFling(e1: MotionEvent?, e2: MotionEvent, vx: Float, vy: Float): Boolean {
            if (format.paged) {
                motion.fling(vx, format.vertical)
                return true
            }
            if (motion.edge != 0f) return false
            val speed = (if (format.vertical) vx else -vy).roundToInt()
            fling.fling(distance, 0, speed, 0, 0, book.end, 0, 0)
            postInvalidateOnAnimation()
            return true
        }
    }).apply { setIsLongpressEnabled(false) }

    private val slop = ViewConfiguration.get(context).scaledTouchSlop
    private var downX = 0f
    private var downY = 0f
    private var dismissing = false

    override fun dispatchTouchEvent(ev: MotionEvent): Boolean {
        touching = ev.actionMasked != MotionEvent.ACTION_UP && ev.actionMasked != MotionEvent.ACTION_CANCEL
        return super.dispatchTouchEvent(ev)
    }

    // 長押しが成立するまでは本文にもタッチを渡す。選択中は子が親の横取りを止める。
    override fun onInterceptTouchEvent(ev: MotionEvent): Boolean {
        if (visible.isEmpty()) return true
        when (ev.actionMasked) {
            MotionEvent.ACTION_DOWN -> {
                downX = ev.x
                downY = ev.y
                dismissing = selection?.selectedText != null
                gestures.onTouchEvent(ev)
                return false
            }
            MotionEvent.ACTION_MOVE -> {
                val dx = ev.x - downX
                val dy = ev.y - downY
                if (dx * dx + dy * dy <= slop * slop) return false
                selection?.clearSelection()
                onTouchEvent(ev)
                return true
            }
            MotionEvent.ACTION_UP, MotionEvent.ACTION_CANCEL -> {
                if (dismissing) selection?.clearSelection() else onTouchEvent(ev)
            }
        }
        return false
    }

    // タップだけを onSingleTapUp から performClick に渡し、ドラッグ終了時の誤操作を防ぐ。
    @SuppressLint("ClickableViewAccessibility")
    override fun onTouchEvent(event: MotionEvent): Boolean {
        if (visible.isEmpty()) return false
        gestures.onTouchEvent(event)
        if (event.actionMasked == MotionEvent.ACTION_UP || event.actionMasked == MotionEvent.ACTION_CANCEL) {
            motion.release(event.actionMasked == MotionEvent.ACTION_CANCEL, effect != PageEffect.NONE && animationsEnabled(context))
        }
        return true
    }

    override fun performClick(): Boolean {
        super.performClick()
        onCenter()
        return true
    }

    override fun computeScroll() {
        if (fling.computeScrollOffset()) {
            render(fling.currX)
            postInvalidateOnAnimation()
        }
    }
}

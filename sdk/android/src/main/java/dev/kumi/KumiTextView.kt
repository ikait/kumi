package dev.kumi

import android.content.Context
import android.content.res.Configuration
import android.graphics.Canvas
import android.graphics.Point
import android.graphics.PointF
import android.graphics.Rect
import android.graphics.RectF
import android.util.AttributeSet
import android.view.MotionEvent
import android.widget.FrameLayout
import android.widget.HorizontalScrollView
import dev.kumi.sample.KumiNativeRendererSample
import dev.kumi.sample.KumiNativeScrollView
import dev.kumi.sample.KumiNativeTextView

/** 読み取り専用の本文。XHTML の組み方向に合わせてスクロール軸を選ぶ。 */
class KumiTextView @JvmOverloads constructor(
    context: Context,
    attrs: AttributeSet? = null,
) : FrameLayout(context, attrs) {
    private val selection = KumiSelection(this)
    internal val notes = KumiNoteNavigator(this)
    var isSelectable = true
        set(value) {
            field = value
            if (!value) clearSelection()
        }
    val selectedText: String? get() = selection.text
    fun clearSelection() = selection.clear()
    /** ビュー内の座標（px）で両端を指定する。 */
    fun selectText(from: PointF, to: PointF) = selection.select(from, to)
    fun copySelection() = selection.copy()

    override fun dispatchTouchEvent(event: MotionEvent): Boolean {
        if (isSelectable && selection.touch(event)) return true
        return super.dispatchTouchEvent(event) || isSelectable
    }

    internal fun cancelScrolling(event: MotionEvent) {
        val cancel = MotionEvent.obtain(event)
        cancel.action = MotionEvent.ACTION_CANCEL
        super.dispatchTouchEvent(cancel)
        cancel.recycle()
        parent?.requestDisallowInterceptTouchEvent(true)
    }

    override fun dispatchDraw(canvas: Canvas) {
        super.dispatchDraw(canvas)
        selection.draw(canvas)
    }

    override fun onWindowFocusChanged(hasWindowFocus: Boolean) {
        super.onWindowFocusChanged(hasWindowFocus)
        if (hasWindowFocus) notes.applyFocus()
    }

    override fun onDetachedFromWindow() {
        clearSelection()
        notes.closeScreen()
        super.onDetachedFromWindow()
    }

    override fun onSizeChanged(w: Int, h: Int, oldw: Int, oldh: Int) {
        super.onSizeChanged(w, h, oldw, oldh)
        clearSelection()
    }

    val scrollView = KumiNativeScrollView(context)
    /** 縦書きの表示位置。先頭は右端なので scrollX の最大値から読み進める。 */
    val horizontalScrollView: HorizontalScrollView get() = columns
    val renderer: KumiNativeTextView get() = scrollView.textView
    /**
     * 注の参照を操作したときに、標準の小さな画面で注を開く。初期値は無効。
     * `renderer.onAction` が true を返した操作には何もしない。
     */
    var presentsNotes = false
        set(value) {
            if (field == value) return
            field = value
            if (!value) notes.reset()
            renderer.onUnhandledAction = if (value) notes::open else null
        }
    /**
     * 別の章の注を探す文書。[show] に文書や本を渡した場合は自動で設定する。
     * 別に作った文書を設定すると、注から戻る位置を捨てる。
     */
    var noteDocument: KumiDocument?
        get() = notes.document
        set(value) = notes.use(value)
    /**
     * 章の識別子から、その章の画像を返すものを選ぶ。画像の番号は章ごとに付くため、別の章の注の画像に使う。
     * 設定しなければ、別の章の注では画像の枠だけを表示する。
     */
    var noteImageProvider: ((String) -> KumiNativeTextView.ImageProvider?)? = null
    /** 注への移動と復帰をアプリの画面遷移で行う場合に設定する。移動したら true を返す。 */
    var onNoteMove: ((KumiPosition) -> Boolean)? = null
    /** 注へ移動した後、参照元へ戻れるか。 */
    val canReturnFromNote: Boolean get() = notes.canReturn
    /** 注へ移動する前の位置に戻る。 */
    fun returnFromNote(): Boolean = notes.returnToReference()
    private var noteID: String? = null
    internal val opensNotes get() = noteID == null && isXhtml
    internal val currentChapter get() = chapterID
    internal val currentBook get() = shownBook?.first

    /** 注だけを表示する。書式は [style] に従い、紙面の区切りと段組は使わない。 */
    fun show(note: KumiNote) = setSource(note.source, KumiNativeRendererSample.SOURCE_FORMAT_XHTML, note.id)

    private var source = ""
    private var sourceFormat = KumiNativeRendererSample.SOURCE_FORMAT_PLAIN_TEXT
    var style = KumiTextStyle()
        set(value) {
            if (field == value) return
            val anchor = position
            field = value
            if (source.isEmpty()) return
            // 書式を替えても本文は同じなので、画像の対応も引き継ぐ。
            val images = documentImages
            notes.keepingOrigins { setSource(source, sourceFormat, noteID) }
            setImages(images)
            chapterID = anchor?.chapter
            pending = anchor?.offset
        }
    private var chapterID: String? = null
    private var documentImages: KumiNativeTextView.ImageProvider? = null
    /** 文書の画像に置き換える前に、アプリが設定していたもの。 */
    private var appImages: KumiNativeTextView.ImageProvider? = null
    private var pending: Int? = null
    /** 端末の文字サイズを反映した、表示中の書式。 */
    internal var appliedStyle = KumiTextStyle()
        private set
    private var restoringTextSize = false
    private var textSizeAnchor: Pair<Int, Point>? = null

    override fun onConfigurationChanged(newConfig: Configuration?) {
        super.onConfigurationChanged(newConfig)
        refreshTextSize()
    }

    // 画面から外れている間は設定の変更が届かない。
    override fun onAttachedToWindow() {
        super.onAttachedToWindow()
        refreshTextSize()
    }

    private fun refreshTextSize() {
        if (source.isEmpty() || style.resolvingSystemTextSize(resources.displayMetrics) == appliedStyle) return
        // 設定を続けて変えると、行頭に揃えるたびに少しずつ前へ戻る。
        // 自分で動かしていない間は、最初に読んでいた文字を基準にし続ける。
        val offset = pending
            ?: textSizeAnchor?.takeIf { it.second == Point(columns.scrollX, scrollView.scrollY) }?.first
            ?: firstVisibleOffset()
        val chapter = chapterID
        val images = documentImages
        notes.keepingOrigins { setSource(source, sourceFormat, noteID) }
        setImages(images)
        chapterID = chapter
        pending = offset
        restoringTextSize = true
    }

    private var pendingPage: KumiBook.Page? = null
    private var pendingScroll: Pair<Int, Int>? = null
    /** 同じ章の中でページをめくるときに、本文を読み直さないための記録。 */
    private var shownBook: Triple<KumiBook, String, Int>? = null

    val position: KumiPosition?
        get() {
            val chapter = chapterID ?: return null
            return KumiPosition(chapter, pending ?: firstVisibleOffset())
        }

    internal fun firstVisibleOffset() =
        renderer.firstVisibleOffset(columns.scrollX, scrollView.scrollY, width, height).coerceAtLeast(0)

    /** 外側のスクロール領域で一部が隠れる場合に、ビュー内の見えている矩形から先頭の文字を得る。 */
    fun positionIn(visibleBounds: Rect): KumiPosition? {
        val chapter = chapterID ?: return null
        val clip = Rect(0, 0, width, height)
        if (!clip.intersect(visibleBounds)) return null
        val offset = renderer.firstVisibleOffset(columns.scrollX + clip.left, scrollView.scrollY + clip.top,
            clip.width(), clip.height())
        return if (offset < 0) null else KumiPosition(chapter, offset)
    }

    /** 章末の行も画面の先頭に置けるよう、スクロール範囲に丸める前の原文位置の右上を px で返す。 */
    fun readingPoint(offset: Int): Point? = renderer.readingPoint(offset)

    fun show(document: KumiDocument, at: KumiPosition) {
        show(document.sourceFor(at.chapter), document.format, at, document)
    }

    internal val isXhtml get() = sourceFormat == KumiNativeRendererSample.SOURCE_FORMAT_XHTML

    /**
     * 原文の [start] 以上 [end] 未満に重なる本文の矩形を、行・列ごとにまとめて読む順に返す。
     * 座標は [readingPoint] と同じく本文全体の左上を原点とする px。
     * ルビの読みやタグだけの範囲では空になる。寸法を確定してから呼ぶ。
     */
    fun textRects(start: Int, end: Int): List<RectF> = selection.rects(this, start, end)

    /** [document] には、読み込み済みの本文の元になった文書を渡す。文書が画像を持つ場合に表示し、別の章の注も探す。 */
    @JvmOverloads
    fun show(value: String, format: KumiDocument.Format, at: KumiPosition, document: KumiDocument? = null) {
        if (document != null) notes.use(document)
        notes.keepingOrigins { setSource(value, format.native) }
        setImages(document?.images?.invoke(at.chapter))
        chapterID = at.chapter
        pending = at.offset
    }

    /**
     * 指定したページを表示する。ビューの幅と高さを本のページと同じ寸法（px）に確定してから呼ぶ。
     * 書式は本のものに置き換える。同じ章の中では本文を組み直さない。
     */
    fun show(book: KumiBook, page: Int) {
        // 寸法が違うと改ページの位置が変わり、番号と異なる本文が表示される。
        require(width == book.width && height == book.height) {
            "view is ${width}x$height, book page is ${book.width}x${book.height}"
        }
        val content = requireNotNull(book.content(page)) { "page $page is out of range" }
        val at = content.page.position
        val shown = Triple(book, at.chapter, content.revision)
        val pageStyle = book.pageStyle(content.page.isVertical)
        if (shownBook == shown && style == pageStyle) {
            clearSelection()
        } else {
            val value = content.source ?: book.document.sourceFor(at.chapter)
            // 替える前の本文を新しい書式で組み直さない。
            source = ""
            style = pageStyle
            notes.use(book.document)
            notes.keepingOrigins { setSource(value, book.document.format.native) }
            // 差し替えた本文の画像番号は、元の章の画像と対応しない。
            if (content.source == null) setImages(book.document.images?.invoke(at.chapter))
            chapterID = at.chapter
            shownBook = shown
        }
        pending = at.offset
        pendingPage = content.page
        if (columns.viewportWidth > 0 && !columns.isLayoutRequested) scrollToPendingPage()
    }

    private fun scrollToPendingPage() {
        val page = pendingPage ?: return
        pendingPage = null
        pending = null
        val index = page.numberInChapter
        if (page.isVertical) columns.scrollTo(scrollView.width - width * (index + 1), 0)
        else scrollView.scrollTo(0, height * index)
    }

    override fun onLayout(changed: Boolean, left: Int, top: Int, right: Int, bottom: Int) {
        super.onLayout(changed, left, top, right, bottom)
        showPending()
        notes.applyFocus()
    }

    private fun showPending() {
        val offset = pending ?: return
        if (width <= 0 || height <= 0) return
        if (pendingPage != null) return scrollToPendingPage()
        pending = null
        pendingScroll?.let { (x, y) ->
            pendingScroll = null
            return moveTo(x, y)
        }
        if (offset > 0) scrollToOffset(offset)
        if (restoringTextSize) textSizeAnchor = offset to Point(columns.scrollX, scrollView.scrollY)
        restoringTextSize = false
    }

    internal fun scrollToOffset(offset: Int) {
        val point = renderer.readingPoint(offset) ?: return
        moveTo(point.x - width, point.y)
    }

    /** 組版の前なら、章を開いた後の位置として使う。 */
    internal fun restoreScroll(x: Int, y: Int) {
        if (pending == null) moveTo(x, y) else pendingScroll = x to y
    }

    private fun moveTo(x: Int, y: Int) {
        columns.scrollTo(x, 0)
        scrollView.scrollTo(0, y)
    }

    var text: String
        get() = source
        set(value) = setSource(value, KumiNativeRendererSample.SOURCE_FORMAT_PLAIN_TEXT)

    private val columns = object : HorizontalScrollView(context) {
        var startAtRight = true
        var viewportWidth = 0
        private var viewportHeight = 0
        private var canvasWidth = 0

        override fun onMeasure(widthMeasureSpec: Int, heightMeasureSpec: Int) {
            super.onMeasure(widthMeasureSpec, heightMeasureSpec)
            if (measuredWidth == 0 || measuredHeight == 0) return
            if (viewportWidth != measuredWidth || viewportHeight != measuredHeight) {
                selection.onLayoutChanged()
                renderer.relayoutForViewport(measuredWidth, measuredHeight)
                val extra = if (renderer.layoutHandleIsEmpty) 0 else renderer.leftOverflowPx()
                canvasWidth = measuredWidth + extra
                // 同じ列数なら onSizeChanged は呼ばれない。右端の列が画面外に残らないよう、
                // 測定用の幅で求めた原点を、実際にスクロールする描画面の右端へ移す。
                if (extra > 0) renderer.relayoutForViewport(canvasWidth, measuredHeight)
                viewportWidth = measuredWidth
                viewportHeight = measuredHeight
            }
            scrollView.measure(
                MeasureSpec.makeMeasureSpec(canvasWidth, MeasureSpec.EXACTLY),
                MeasureSpec.makeMeasureSpec(measuredHeight, MeasureSpec.EXACTLY),
            )
        }

        override fun onLayout(changed: Boolean, l: Int, t: Int, r: Int, b: Int) {
            super.onLayout(changed, l, t, r, b)
            if (startAtRight && width > 0 && height > 0) {
                scrollTo(scrollView.width - width, 0)
                startAtRight = false
            }
        }

        override fun onScrollChanged(l: Int, t: Int, oldl: Int, oldt: Int) {
            super.onScrollChanged(l, t, oldl, oldt)
            if (l != oldl) selection.onScroll()
            renderer.onViewportChanged(l, 0, l + width, height)
            renderer.invalidate()
        }
    }

    init {
        scrollView.setOnScrollChangeListener { _, _, y, _, oldY ->
            if (y != oldY) selection.onScroll()
        }
        columns.addView(scrollView)
        addView(columns)
    }

    fun setXhtml(source: String) = setSource(source, KumiNativeRendererSample.SOURCE_FORMAT_XHTML)
    fun setMarkdown(source: String) = setSource(source, KumiNativeRendererSample.SOURCE_FORMAT_MARKDOWN)

    /** 文書が用意した画像を表示する。アプリが renderer に設定したものは、文書が画像を持つ間だけ置き換える。 */
    private fun setImages(images: KumiNativeTextView.ImageProvider?) {
        if (documentImages != null && renderer.imageProvider === documentImages) renderer.imageProvider = appImages
        documentImages = images
        appImages = null
        if (images == null) return
        appImages = renderer.imageProvider
        renderer.imageProvider = images
    }

    private fun setSource(value: String, format: Int, note: String? = null) {
        clearSelection()
        setImages(null)
        notes.reset()
        noteID = note
        pendingScroll = null
        selection.onLayoutChanged()
        chapterID = null
        pending = null
        restoringTextSize = false
        textSizeAnchor = null
        val style = style.resolvingSystemTextSize(resources.displayMetrics)
        appliedStyle = style
        pendingPage = null
        shownBook = null
        val (content, kind) = style.input(value, format, note = note)
        scrollView.setSource(content, kind)
        sourceFormat = format
        source = value
        columns.viewportWidth = 0
        columns.startAtRight = true
        scrollView.scrollTo(0, 0)
        columns.requestLayout()
    }
}

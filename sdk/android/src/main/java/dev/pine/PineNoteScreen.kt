package dev.pine

import android.app.Activity
import android.app.Dialog
import android.content.Context
import android.content.ContextWrapper
import android.graphics.Color
import android.graphics.drawable.ColorDrawable
import android.graphics.drawable.GradientDrawable
import android.os.Build
import android.view.Gravity
import android.view.View
import android.view.Window
import android.widget.Button
import android.widget.FrameLayout
import android.widget.LinearLayout
import android.widget.TextView
import dev.pine.sample.NativeAction
import dev.pine.sample.PineNativeTextView

/** 注の画面を開き、注への移動と参照元への復帰を受け持つ。 */
internal class PineNoteNavigator(private val view: PineTextView) {
    /** 注へ移動する前の場所。同じ書式と寸法で戻るときは、スクロール量までそのまま復元する。 */
    private class Origin(
        val chapter: String?, val source: String, val reading: Int, val reference: Int,
        val scrollX: Int, val scrollY: Int, val width: Int, val height: Int, val style: PineTextStyle,
        val images: PineNativeTextView.ImageProvider?,
    )

    private val origins = ArrayList<Origin>()
    private var screen: PineNoteScreen? = null
    private var returnBar: View? = null
    private var pendingFocus: Int? = null
    var document: PineDocument? = null
        private set

    val canReturn get() = origins.isNotEmpty()

    /** 本文を差し替える間だけ戻り先を残す。別の文書を表示したときは残さない。 */
    fun keepingOrigins(body: () -> Unit) {
        val kept = origins.toList()
        body()
        origins.addAll(kept)
        updateReturnBar()
    }

    fun reset() {
        origins.clear()
        updateReturnBar()
        closeScreen()
    }

    /** 表示中の本文が替わると、画面の参照元も戻り先も意味を失う。 */
    fun closeScreen() {
        val open = screen
        screen = null
        open?.dismiss()
    }

    /** 章の識別子はファイルの場所なので、別の本でも一覧が一致し得る。文書そのものが同じときだけ戻り先を残す。 */
    fun use(document: PineDocument?) {
        if (document !== this.document) {
            origins.clear()
            updateReturnBar()
        }
        this.document = document
    }

    /** 画像の番号は章ごとに付くため、別の章の注に表示中の章の画像を渡すと、違う画像が表示される。 */
    fun images(chapter: String?): PineNativeTextView.ImageProvider? {
        if (chapter == null || chapter == view.currentChapter) return view.renderer.imageProvider
        val images = document?.images ?: return view.noteImageProvider?.invoke(chapter)
        // 差し替えた本文の画像番号は、元の章の画像と対応しない。
        if (view.currentBook?.sourceOf(chapter) != null) return null
        return runCatching { images(chapter) }.getOrNull()
    }

    fun finder(chapter: String?, source: String): NoteFinder {
        val document = document
        if (chapter == null || document == null || document.format != PineDocument.Format.XHTML ||
            chapter !in document.chapters) return NoteFinder(emptyList(), chapter) { source }
        val book = view.currentBook
        // 表示中の章は、差し替えや先読みで文書の読み込み結果と違うことがある。
        return NoteFinder(document.chapters, chapter) { id ->
            if (id == chapter) source
            else id?.let { book?.sourceOf(it) ?: runCatching { document.sourceFor(it) }.getOrNull() }
        }
    }

    fun open(action: NativeAction): Boolean {
        if (!view.opensNotes || screen != null) return false
        return when (val target = finder(view.currentChapter, view.text).resolve(action)) {
            is NoteFinder.Target.Note -> present(target.note, action.sourceStart.toInt())
            // 読み上げの操作中に本文を差し替えると、成功した操作まで失敗と伝わる。戻るのは操作を終えてからにする。
            NoteFinder.Target.Back -> canReturn && view.post { returnToReference() }
            null -> false
        }
    }

    private fun present(note: PineNote, reference: Int): Boolean {
        var context: Context? = view.context
        while (context is ContextWrapper && context !is Activity) context = context.baseContext
        if ((context as? Activity)?.isFinishing != false || !view.isAttachedToWindow) return false
        view.clearSelection()
        val origin = Origin(view.currentChapter, view.text, view.firstVisibleOffset(), reference,
            view.horizontalScrollView.scrollX, view.scrollView.scrollY, view.width, view.height, view.appliedStyle,
            view.renderer.imageProvider)
        val next = PineNoteScreen(note, view)
        next.setOnDismissListener {
            if (screen !== next) return@setOnDismissListener
            screen = null
            val destination = next.destination
            if (destination == null) focus(reference) else move(destination, origin)
        }
        screen = next
        next.show()
        return true
    }

    private fun move(note: PineNote, origin: Origin) {
        // 注の間を行き来しても、同じ参照元を重ねて覚えない。
        val known = origins.indexOfFirst { it.chapter == origin.chapter && it.reference == origin.reference }
        if (known >= 0) origins.subList(known, origins.size).clear()
        origins.add(origin)
        val moved = show(note.chapter, note.source, note.offset, images(note.chapter))
        if (!moved) origins.removeAt(origins.lastIndex)
        updateReturnBar()
        focus(if (moved) note.offset else origin.reference)
    }

    fun returnToReference(): Boolean {
        val origin = origins.lastOrNull() ?: return false
        origins.removeAt(origins.lastIndex)
        val inBook = view.currentBook != null
        if (!show(origin.chapter, origin.source, if (inBook) origin.reference else origin.reading, origin.images)) {
            origins.add(origin)
            return false
        }
        if (!inBook && view.currentChapter == origin.chapter && view.text == origin.source &&
            view.width == origin.width && view.height == origin.height && view.appliedStyle == origin.style) {
            view.restoreScroll(origin.scrollX, origin.scrollY)
        }
        updateReturnBar()
        focus(origin.reference)
        return true
    }

    private fun show(chapter: String?, source: String, offset: Int, images: PineNativeTextView.ImageProvider?): Boolean {
        val position = chapter?.let { PinePosition(it, offset) }
        if (position != null && view.onNoteMove?.invoke(position) == true) return true
        val shown = view.currentChapter
        if (!display(chapter, source, position, offset)) return false
        // 移動をアプリが行うときは、画像もアプリが替える。文書が画像を持つときは、本文と一緒に替わっている。
        if (chapter != shown && document?.images == null) view.renderer.imageProvider = images
        return true
    }

    private fun display(chapter: String?, source: String, position: PinePosition?, offset: Int): Boolean {
        val book = view.currentBook
        val page = position?.let { book?.pageNumber(it) }
        if (book != null && page != null) {
            view.show(book, page)
        } else if (chapter == view.currentChapter && source == view.text) {
            view.scrollToOffset(offset)
        } else {
            view.show(source, PineDocument.Format.XHTML, position ?: return false, document)
        }
        return true
    }

    /** 閉じる動作と組版が済んでから探さないと、作り直す前の要素に焦点が移る。 */
    fun focus(offset: Int) {
        pendingFocus = offset
        view.post { applyFocus() }
    }

    fun applyFocus() {
        val offset = pendingFocus ?: return
        if (!view.hasWindowFocus() || view.isLayoutRequested || view.horizontalScrollView.isLayoutRequested) return
        pendingFocus = null
        view.post { view.renderer.focusAccessibility(offset) }
    }

    private fun updateReturnBar() {
        if (!canReturn || !view.presentsNotes) {
            returnBar?.let(view::removeView)
            returnBar = null
            return
        }
        if (returnBar != null) return
        val density = view.resources.displayMetrics.density
        fun button(label: String, description: String, action: () -> Unit) =
            Button(view.context, null, android.R.attr.borderlessButtonStyle).apply {
                text = label
                contentDescription = description
                isAllCaps = false
                setTextColor(LINK)
                minWidth = (48 * density).toInt()
                minimumWidth = minWidth
                setOnClickListener { action() }
            }
        val bar = LinearLayout(view.context).apply {
            background = GradientDrawable().apply {
                setColor(BAR)
                cornerRadius = 24 * density
                setStroke(density.toInt().coerceAtLeast(1), LINE)
            }
            clipToOutline = true
            addView(button("↩ 元の位置へ戻る", "元の位置へ戻る") { returnToReference() })
            addView(button("×", "戻るボタンを消す") {
                origins.clear()
                updateReturnBar()
            })
        }
        view.addView(bar, FrameLayout.LayoutParams(-2, -2, Gravity.BOTTOM or Gravity.CENTER_HORIZONTAL).apply {
            bottomMargin = (8 * density).toInt()
        })
        returnBar = bar
    }

    private companion object {
        const val BAR = 0xFFF2F4F7.toInt()
        const val LINE = 0xFFC5CBD3.toInt()
        const val LINK = 0xFF1F5FA8.toInt()
    }
}

/** 注を読む小さな画面。注の中の参照は同じ画面で開き、前の注へ戻れる。 */
internal class PineNoteScreen(note: PineNote, private val reader: PineTextView) :
    Dialog(reader.context, if (isDark(paperBehind(reader))) android.R.style.Theme_DeviceDefault_Dialog
        else android.R.style.Theme_DeviceDefault_Light_Dialog) {
    private class Page(val note: PineNote, val body: PineTextView) {
        /** この注から次の注を開いた参照。戻ったときに読み上げの焦点を置く。 */
        var reference: Int? = null
    }

    /** 閉じた後に移動する注。閉じるだけなら null。 */
    var destination: PineNote? = null
        private set
    private val pages = ArrayList<Page>()
    private val density = reader.resources.displayMetrics.density
    private val area = FrameLayout(context)
    private val back = button("前の注") { pop() }

    init {
        requestWindowFeature(Window.FEATURE_NO_TITLE)
        // 題名の欄は作らないが、読み上げでは画面の名前として使われる。
        setTitle("注")
        setCanceledOnTouchOutside(true)
        val gap = (20 * density).toInt()
        val heading = TextView(context).apply {
            text = "注"
            textSize = 18f
            gravity = Gravity.CENTER_VERTICAL
            setPadding(gap / 2, 0, 0, 0)
            if (Build.VERSION.SDK_INT >= 28) isAccessibilityHeading = true
        }
        val close = button("閉じる") { dismiss() }
        val move = button("注へ移動") {
            destination = pages.last().note
            dismiss()
        }
        // 画面を開いた直後に、操作ボタンではなく注の本文から読み上げる。
        move.id = View.generateViewId()
        close.accessibilityTraversalAfter = move.id
        val bar = LinearLayout(context).apply {
            setPadding(gap / 2, gap / 4, gap / 2, 0)
            addView(back)
            addView(heading, LinearLayout.LayoutParams(0, -1, 1f))
            addView(close)
        }
        val column = LinearLayout(context).apply {
            orientation = LinearLayout.VERTICAL
            addView(bar)
            addView(area, LinearLayout.LayoutParams(-1, 0, 1f).apply { setMargins(gap, gap / 4, gap, gap / 4) })
            addView(move, LinearLayout.LayoutParams(-2, -2, 0f).apply { gravity = Gravity.CENTER_HORIZONTAL })
        }
        setContentView(column)
        push(note)
    }

    override fun show() {
        window?.run {
            setBackgroundDrawable(GradientDrawable().apply {
                setColor(paperBehind(reader))
                val radius = 20 * density
                cornerRadii = floatArrayOf(radius, radius, radius, radius, 0f, 0f, 0f, 0f)
            })
            setGravity(Gravity.BOTTOM)
            // 参照元が見えるように画面の下半分に収め、長い注は中で送る。
            val screen = reader.rootView
            // 横向きの半分では操作ボタンの間に本文が数行しか入らないため、低い画面では広げる。
            val height = maxOf(screen.height / 2, minOf(screen.height * 9 / 10, (320 * density).toInt()))
            setLayout(minOf(screen.width, (480 * density).toInt()), height)
        }
        super.show()
    }

    @Deprecated("Deprecated in Java")
    override fun onBackPressed() {
        if (pages.size > 1) pop() else dismiss()
    }

    private fun button(label: String, action: () -> Unit) =
        Button(context, null, android.R.attr.borderlessButtonStyle).apply {
            text = label
            isAllCaps = false
            setOnClickListener { action() }
        }

    private fun push(note: PineNote) {
        val body = PineTextView(context)
        body.style = reader.style
        body.renderer.setBackgroundColor(Color.TRANSPARENT)
        body.renderer.imageProvider = reader.notes.images(note.chapter)
        body.renderer.onAction = reader.renderer.onAction
        body.renderer.onUnhandledAction = { follow(it, note) }
        body.show(note)
        pages.add(Page(note, body))
        area.addView(body, FrameLayout.LayoutParams(-1, -1))
        update()
    }

    private fun pop() {
        area.removeView(pages.removeAt(pages.lastIndex).body)
        update()
    }

    private fun update() {
        pages.forEachIndexed { index, page ->
            page.body.visibility = if (index == pages.lastIndex) View.VISIBLE else View.INVISIBLE
        }
        val page = pages.last()
        page.body.notes.focus(page.reference ?: page.note.offset)
        back.visibility = if (pages.size > 1) View.VISIBLE else View.GONE
    }

    private fun follow(action: NativeAction, note: PineNote): Boolean {
        val target = reader.notes.finder(note.chapter, note.source).resolve(action) ?: return false
        // 読み上げの操作中に表示中の注を外すと、成功した操作まで失敗と伝わる。替えるのは操作を終えてからにする。
        return area.post {
            if (!isShowing) return@post
            when (target) {
                is NoteFinder.Target.Note -> {
                    // 互いに参照する注をたどっても、開いた画面が積み重なり続けないようにする。
                    val opened = pages.indexOfFirst {
                        it.note.chapter == target.note.chapter && it.note.offset == target.note.offset
                    }
                    pages.last().reference = action.sourceStart.toInt()
                    if (opened < 0) push(target.note) else while (pages.lastIndex > opened) pop()
                }
                NoteFinder.Target.Back -> if (pages.size > 1) pop() else dismiss()
            }
        }
    }

    private companion object {
        /** 本文の文字色は文書が決めるので、背景は本文と同じ色にする。 */
        fun paperBehind(reader: PineTextView): Int {
            var view: View? = reader.renderer
            while (view != null) {
                val color = (view.background as? ColorDrawable)?.color
                if (color != null && Color.alpha(color) == 255) return color
                view = view.parent as? View
            }
            return Color.WHITE
        }

        fun isDark(color: Int) =
            0.299 * Color.red(color) + 0.587 * Color.green(color) + 0.114 * Color.blue(color) < 128
    }
}

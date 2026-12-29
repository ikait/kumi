package dev.pine.aozora

import android.annotation.TargetApi
import android.app.AlertDialog
import android.app.Dialog
import android.os.Build
import android.os.Bundle
import android.view.Gravity
import android.view.MotionEvent
import android.view.View
import android.view.ViewGroup.LayoutParams.MATCH_PARENT
import android.view.ViewGroup.LayoutParams.WRAP_CONTENT
import android.view.WindowInsets
import android.view.WindowManager
import android.widget.FrameLayout
import android.widget.ImageView
import android.widget.LinearLayout
import android.widget.SeekBar
import android.widget.TextClock
import dev.pine.PinePosition
import dev.pine.PineSelectionAction
import dev.pine.PineTextStyle
import java.io.File
import java.io.IOException
import java.util.concurrent.Future
import org.json.JSONObject
import org.xmlpull.v1.XmlPullParserException

class ReaderActivity : Screen() {
    private val book by lazy { Book(requireNotNull(intent.getStringExtra("book"))) }
    private val catalog by lazy { ReadingStyle(this, prefs) }
    private lateinit var values: StyleValues
    private lateinit var toggle: LinearLayout
    private val body by lazy { BookViewport(this) }
    private val topBar by lazy { FrameLayout(this) }
    private val footer by lazy { stack(LinearLayout.VERTICAL) }
    private val pageContent by lazy { FrameLayout(this) }
    private val header by lazy { stack() }
    private val toolbar by lazy { stack() }
    private val clock by lazy {
        TextClock(this).apply {
            format12Hour = "HH:mm"
            format24Hour = "HH:mm"
            gravity = Gravity.CENTER
            setTextColor(SECONDARY)
            textSize = 12f
            alpha = 0.78f
            fontFeatureSettings = "tnum"
        }
    }
    private val progress by lazy {
        label("", 12, SECONDARY).apply {
            gravity = Gravity.CENTER
            alpha = 0.78f
            fontFeatureSettings = "tnum"
        }
    }
    private val notice by lazy { label("", 15, SECONDARY) }
    private val retry by lazy { label("もう一度試す", 16, ACCENT, true) }
    private val slider by lazy {
        object : SeekBar(this) {
            override fun onTouchEvent(event: MotionEvent): Boolean {
                if (event.actionMasked == MotionEvent.ACTION_CANCEL && tracking) {
                    tracking = false
                    body.cancelScrub()
                    refresh(body.currentStop, total)
                }
                return super.onTouchEvent(event)
            }
        }
    }
    private var content = BookContent()
    private val sections get() = content.sections
    private val subtitle by lazy { label(book.author, 13, SECONDARY) }
    private val contentsButton by lazy { label("目次", 15, ACCENT, true) }
    private val searchButton by lazy {
        ImageView(this).apply {
            contentDescription = "本文を検索"
            setImageResource(android.R.drawable.ic_menu_search)
            setColorFilter(ACCENT)
            setPadding(8.dp, 12.dp, 8.dp, 12.dp)
            setOnClickListener { openSearch() }
        }
    }
    private val searchBar by lazy { stack() }
    private val searchStatus by lazy { label("", 14) }
    private val previousMatch by lazy { searchAction("▲", "前の結果") { step(-1) } }
    private val nextMatch by lazy { searchAction("▼", "次の結果") { step(1) } }
    private var search: BookSearch? = null
    private var searchDialog: Dialog? = null
    private var results = SearchResults()
    private var finding: Finding? = null

    /** 検索結果から移動している間の状態。 */
    private data class Finding(val index: Int, val origin: BookRange, val stop: Int, val pages: String)

    // ページの区切りが同じかを比べる値。文字の色は区切りに影響しない。挿絵の大きさが分かると、書式が同じでも区切りが動く。
    private val pages get() = format?.let { it.copy(style = it.style.copy(colorRGBA = 0)) }.toString() + installed?.shapes

    private val store by lazy { AnnotationStore(File(filesDir, "annotations"), book.id) }
    // 今の本文での位置。見つからないものは入れない。
    private val places = HashMap<String, Place>()
    private class Place(val start: Int, val parts: List<BookRange>)
    private var contentsDialog: Dialog? = null
    private var editor: NoteEditor? = null
    private val bookmark by lazy {
        ImageView(this).apply {
            setPadding(12.dp, 12.dp, 12.dp, 12.dp)
            setOnClickListener { toggleBookmark() }
        }
    }

    private var displayedHeading: Int? = null
    private var format: BookViewport.Format? = null
    private var settled: Pair<PinePosition, PinePosition>? = null
    private var illustrations: IllustrationStore? = null
    /** 表示中の本文。挿絵の大きさが分かったときに、変わった区間だけを測り直すために残す。 */
    private var installed: Installed? = null
    private class Installed(val text: IllustratedText, val layout: BookLayout, val shapes: IllustrationShapes)
    private val retryIllustrations by lazy {
        label("", 14, ACCENT, true).apply {
            gravity = Gravity.CENTER
            background = pill(MIST, 22)
            setPadding(18.dp, 0, 18.dp, 0)
            visibility = View.GONE
            setOnClickListener { retryLoadingIllustrations() }
        }
    }
    private var measuring: Future<*>? = null
    private var restored: PinePosition? = null
    private var paged = true
    private var spread = true
    private val vertical get() = values["writing-mode"] != "horizontal-tb"
    private var total = 0
    private var tracking = false

    // 重ねた画面のキーボードと、その間だけ現れるステータスバーは数えない。裏で本文を組み直すと、
    // 検索前の位置とページの区切りが変わってしまう。
    @TargetApi(30)
    override fun safeAreaTypes() = WindowInsets.Type.navigationBars() or WindowInsets.Type.displayCutout()

    override fun onCreate(state: Bundle?) {
        super.onCreate(state)
        restored = state?.getString("chapter")?.let { PinePosition(it, state.getInt("offset")) }
        restoring = state?.getBundle("search")
        restoringNote = state?.getBundle("note")
        paged = !prefs.getBoolean("continuous", false)
        spread = !prefs.getBoolean("singlePage", false)
        val main = FrameLayout(this)
        root.put(main, MATCH_PARENT, MATCH_PARENT)
        // 時刻を二重に表示しないよう、読書画面ではシステムの時計を隠す。
        if (Build.VERSION.SDK_INT >= 30) {
            window.insetsController?.hide(WindowInsets.Type.statusBars())
        } else {
            @Suppress("DEPRECATION")
            window.addFlags(WindowManager.LayoutParams.FLAG_FULLSCREEN)
        }
        header.setPadding(14.dp, 0, 14.dp, 0)
        header.put(label("‹", 30, ACCENT).apply {
            contentDescription = "作品一覧に戻る"
            gravity = Gravity.CENTER
            setOnClickListener { finish() }
        }, 44.dp, 44.dp)
        val headings = stack(LinearLayout.VERTICAL)
        headings.put(label(book.title, 17, bold = true).apply { maxLines = 1 })
        headings.put(subtitle.apply {
            maxLines = 1
            ellipsize = android.text.TextUtils.TruncateAt.END
            setPadding(0, 3.dp, 0, 0)
        })
        header.put(headings, 0, WRAP_CONTENT, 1f)
        header.put(contentsButton.apply {
            gravity = Gravity.CENTER
            contentDescription = "目次、しおり、メモ"
            visibility = View.GONE
            setOnClickListener { openContents() }
        }, 56.dp, 48.dp)
        header.put(searchButton, 40.dp, 48.dp)
        header.put(label("表示設定", 15, ACCENT, true).apply {
            gravity = Gravity.CENTER
            setOnClickListener {
                StyleEditor(this@ReaderActivity, catalog, values, paged, ::applyStyle).show()
            }
        }, 78.dp, 48.dp)
        // 操作のたびに本文が再組版されないよう、上下の領域は同じ高さを保つ。
        topBar.addView(clock)
        topBar.addView(bookmark, FrameLayout.LayoutParams(48.dp, 48.dp, Gravity.END or Gravity.CENTER_VERTICAL)
            .apply { rightMargin = 4.dp })
        topBar.addView(header)
        pageContent.addView(body)
        val status = stack(LinearLayout.VERTICAL)
        notice.gravity = Gravity.CENTER
        status.put(notice)
        retry.gravity = Gravity.CENTER
        retry.setOnClickListener { load() }
        status.put(retry, MATCH_PARENT, 52.dp)
        pageContent.addView(status, FrameLayout.LayoutParams(MATCH_PARENT, WRAP_CONTENT, Gravity.CENTER))
        // 紙だけを画面端まで描き、時計と操作部はめくる紙の手前に残す。
        main.addView(pageContent)
        main.addView(body.paperLayer)
        main.addView(topBar, FrameLayout.LayoutParams(MATCH_PARENT, 60.dp))
        footer.put(progress, MATCH_PARENT, 0, 1f)
        toolbar.setPadding(14.dp, 0, 14.dp, 0)
        values = catalog.restore()
        toggle = choices(listOf("縦書き", "横書き"), if (vertical) 0 else 1) {
            applyStyle(values + ("writing-mode" to if (it == 1) "horizontal-tb" else "vertical-rl"), paged)
        }
        slider.contentDescription = "読書位置"
        slider.setOnSeekBarChangeListener(object : SeekBar.OnSeekBarChangeListener {
            override fun onStartTrackingTouch(bar: SeekBar) { tracking = true }
            override fun onStopTrackingTouch(bar: SeekBar) {
                if (!tracking) return
                tracking = false
                body.scrub(bar.progress, true)
            }
            override fun onProgressChanged(bar: SeekBar, at: Int, user: Boolean) {
                if (user && tracking) { preview(at); body.scrub(at, false) }
                else if (user) body.jump(at)
            }
        })
        toolbar.put(slider, 0, 48.dp, 1f)
        toolbar.put(toggle, minOf(144, resources.configuration.screenWidthDp / 3 + 10).dp, 36.dp)
        footer.put(toolbar, MATCH_PARENT, 48.dp)
        searchBar.setPadding(6.dp, 0, 6.dp, 0)
        searchBar.put(previousMatch, 44.dp, 48.dp)
        searchBar.put(searchStatus.apply { gravity = Gravity.CENTER; maxLines = 1; fontFeatureSettings = "tnum" }, 0, 48.dp, 1f)
        searchBar.put(nextMatch, 44.dp, 48.dp)
        searchBar.put(searchAction("元の位置に戻る", "検索前の位置に戻る", ::returnFromSearch), 124.dp, 48.dp)
        searchBar.put(searchAction("×", "検索を終える", ::endSearch).apply { textSize = 22f }, 44.dp, 48.dp)
        footer.put(searchBar, MATCH_PARENT, 48.dp)
        main.addView(footer, FrameLayout.LayoutParams(MATCH_PARENT, 68.dp, Gravity.BOTTOM))
        main.addView(retryIllustrations, FrameLayout.LayoutParams(WRAP_CONTENT, 44.dp,
            Gravity.BOTTOM or Gravity.CENTER_HORIZONTAL))
        body.onRetryIllustrations = ::retryLoadingIllustrations
        applySafeArea(0, 0, 0, 0)
        body.onCenter = { showControls(toolbar.visibility != View.VISIBLE) }
        body.selectionActions = listOf(PineSelectionAction("マーカー") { mark(false) }, PineSelectionAction("メモ") { mark(true) })
        body.onMarker = { id -> store.items.firstOrNull { it.id == id }?.let { edit(it, false) } }
        progress.setOnClickListener { body.onCenter() }
        showControls(false)
        body.onProgress = ::refresh
        body.addOnLayoutChangeListener { _, _, _, _, _, _, _, _, _ -> reflow() }
        load()
    }

    override fun applySafeArea(left: Int, top: Int, right: Int, bottom: Int) {
        fun View.margins(above: Int, below: Int) {
            val params = layoutParams as FrameLayout.LayoutParams
            params.setMargins(left, above, right, below)
            layoutParams = params
        }
        topBar.margins(top, 0)
        footer.margins(0, bottom)
        retryIllustrations.margins(0, bottom + 76.dp)
        pageContent.margins(top + 60.dp, bottom + 68.dp)
    }

    private fun preview(page: Int) {
        val value = when {
            total == 0 -> ""
            paged -> {
                val pages = body.pagesAt(page)
                if (pages.first == pages.last) getString(R.string.section, pages.first + 1, body.pageCount)
                else getString(R.string.spread, pages.first + 1, pages.last + 1, body.pageCount)
            }
            else -> getString(R.string.percent, Math.round(page * 100.0 / maxOf(1, total - 1)))
        }
        if (progress.text != value) progress.text = value
    }

    private fun searchAction(text: String, name: String, action: () -> Unit) = label(text, 15, ACCENT, true).apply {
        contentDescription = name
        gravity = Gravity.CENTER
        setOnClickListener { action() }
    }

    private fun bookSearch() = search ?: BookSearch(sections) { action ->
        runOnUiThread { if (!isDestroyed) action() }
    }.also { search = it }

    private fun openContents() {
        contentsDialog = showContents(content.headings, body.currentHeading, ::annotationRows, ContentsActions(
            choose = body::jumpToHeading,
            open = { item ->
                places[item.id]?.parts?.firstOrNull()?.let { body.jump(it, context = item.kind == Annotation.Kind.MARKER) }
            },
            edit = { item, done -> edit(item, false, done = done) },
            delete = ::delete))
    }

    // 保存した位置を今の本文に対応付ける。作品が更新されていると全文を探すので、背景で行う。
    private fun locateAnnotations() {
        if (store.damaged) AlertDialog.Builder(this).setTitle("一部のしおりとメモを読み込めませんでした")
            .setMessage("元のデータは消さずに端末内へ残しています。").setPositiveButton("閉じる", null).show()
        locate(store.items)
        val note = restoringNote ?: return
        restoringNote = null
        edit(Annotation.fromJson(JSONObject(note.getString("item").orEmpty())), note.getBoolean("new"), note.getString("text"))
    }

    private fun locate(items: List<Annotation>) {
        if (items.isEmpty()) return
        bookSearch().use({ index ->
            items.mapNotNull { item ->
                index.locate(item.anchor, book.revision)?.let { item.id to Place(it.first, index.parts(it, item.anchor.images)) }
            }
        }) { found ->
            // 探している間に付けたものは、付けたときの位置を使う。
            for ((id, place) in found) places.getOrPut(id) { place }
            showAnnotations()
        }
    }

    private fun showAnnotations() {
        body.markers = store.items.filter { it.kind == Annotation.Kind.MARKER }.sortedBy { places[it.id]?.start ?: 0 }
            .flatMap { item ->
                places[item.id]?.parts.orEmpty().map { BookViewport.Marker(item.id, it, item.note.isNotEmpty()) }
            }
        updateBookmark()
    }

    private fun annotationRows(): List<AnnotationRow> =
        store.items.sortedWith(compareBy({ it.id !in places }, { places[it.id]?.start ?: it.anchor.start })).map { item ->
            val place = places[item.id]
            val progress = Math.round(item.anchor.start * 100.0 / maxOf(1, item.anchor.total)).coerceIn(0, 100)
            val percent = getString(R.string.percent, progress)
            val heading = place?.parts?.firstOrNull()?.let { content.headings.caption(it) }
            val caption = if (place == null) "作品が更新され、元の箇所が見つかりません（$percent 付近）"
                else listOfNotNull(heading, percent).joinToString("　")
            AnnotationRow(item, caption, place == null)
        }

    private fun visibleBookmarks() = store.items.filter { item ->
        item.kind == Annotation.Kind.BOOKMARK && places[item.id]?.parts?.firstOrNull()?.let(body::showsStart) == true
    }.map { it.id }.toSet()

    private fun updateBookmark() {
        val active = total > 0 && visibleBookmarks().isNotEmpty()
        bookmark.isEnabled = total > 0
        if (bookmark.drawable != null && bookmark.isSelected == active) return
        bookmark.isSelected = active
        bookmark.setImageResource(if (active) R.drawable.bookmark_filled else R.drawable.bookmark)
        bookmark.setColorFilter(if (active) ACCENT else SECONDARY)
        bookmark.contentDescription = if (active) "しおりを外す" else "しおりを付ける"
    }

    private fun toggleBookmark() {
        val visible = visibleBookmarks()
        if (visible.isNotEmpty()) {
            saving { store.delete(visible) }
            showAnnotations()
            return
        }
        val position = body.position ?: return
        bookSearch().use({ it }) { index ->
            // 待つ間にページが動いたら、別のページには付けない。
            if (body.position != position) return@use
            val lead = lead(position, index) ?: return@use
            add(Annotation.Kind.BOOKMARK, lead.range, index, lead.images)
        }
    }

    private fun saving(change: () -> Unit): Boolean = try {
        change()
        true
    } catch (error: IOException) {
        showSaveFailure()
        false
    }

    private fun add(kind: Annotation.Kind, range: IntRange, index: SearchIndex, images: Int = 0) {
        val item = Annotation(kind, index.anchor(range, book.revision, images))
        if (!saving { store.save(item) }) return
        places[item.id] = Place(range.first, index.parts(range, images))
        showAnnotations()
    }

    private fun mark(withNote: Boolean) {
        val parts = body.selectedRanges
        body.clearSelection()
        bookSearch().use({ it }) { index ->
            val range = index.characters(parts) ?: return@use
            val selected = index.ranges(range)
            // 同じ範囲に重ねて付けず、付いているマーカーのメモを開く。
            val existing = store.items.firstOrNull { it.kind == Annotation.Kind.MARKER && places[it.id]?.parts == selected }
            if (withNote) edit(existing ?: Annotation(Annotation.Kind.MARKER, index.anchor(range, book.revision)), existing == null)
            else if (existing == null) add(Annotation.Kind.MARKER, range, index)
        }
    }

    private fun edit(item: Annotation, isNew: Boolean, draft: String? = null, done: () -> Unit = {}) {
        if (editor?.isShowing == true) return
        editor = NoteEditor(this, item, isNew, draft, save = { next ->
            store.save(next)
            if (next.id in places) showAnnotations() else locate(listOf(next))
            done()
        }, delete = { editor ->
            delete(item) {
                editor.dismiss()
                done()
            }
        })
    }

    private fun delete(item: Annotation, done: () -> Unit) {
        fun remove() {
            if (!saving { store.delete(setOf(item.id)) }) return
            places.remove(item.id)
            showAnnotations()
            done()
        }
        if (item.note.isEmpty()) remove()
        else AlertDialog.Builder(this).setTitle("メモも削除しますか？").setMessage("削除したメモは元に戻せません。")
            .setPositiveButton("削除") { _, _ -> remove() }.setNegativeButton("キャンセル", null).show()
    }

    private fun openSearch() {
        if (sections.isEmpty()) return
        searchDialog = showSearch(bookSearch(), content.headings, results, finding?.index) { found, index ->
            results = found
            showMatch(index)
        }
    }

    private fun showMatch(index: Int) {
        val match = results.matches.getOrNull(index) ?: return
        // 結果を続けて見ても、最初に検索を始めたときの位置に戻れるようにする。
        val start = finding ?: Finding(index, currentText() ?: return, body.currentStop, pages)
        body.found = match.range
        body.jump(match.range)
        showFinding(start.copy(index = index))
    }

    // 画面の先頭から始まる本文か挿絵の範囲。
    private fun currentText(): BookRange? {
        val text = search?.index ?: return null
        val lead = body.position?.let { lead(it, text) } ?: return null
        return text.parts(lead.range, lead.images).firstOrNull()
    }

    private fun lead(position: PinePosition, index: SearchIndex): Lead? {
        val section = position.chapter.toIntOrNull()?.takeIf { it in sections.indices } ?: return null
        return index.lead(section, position.offset)
    }

    private fun showFinding(next: Finding) {
        finding = next
        val count = results.matches.size
        searchStatus.text = getString(R.string.match, next.index + 1, count)
        searchStatus.contentDescription = "${count}件中${next.index + 1}件目"
        previousMatch.isEnabled = next.index > 0
        nextMatch.isEnabled = next.index < count - 1
        for (button in listOf(previousMatch, nextMatch)) button.alpha = if (button.isEnabled) 1f else 0.35f
        showControls(false)
        searchStatus.announceForAccessibility(searchStatus.contentDescription)
    }

    private fun step(delta: Int) {
        finding?.let { showMatch(it.index + delta) }
    }

    private fun returnFromSearch() {
        val last = finding ?: return
        endSearch()
        // 書式が同じなら表示位置まで戻し、変わっていれば同じ本文を含むページを開く。ページ送りでは
        // 原文位置も渡し、見開きの後のページで読んでいたことを引き継ぐ。
        val unchanged = last.pages == pages
        if (unchanged) body.jump(last.stop)
        if (paged || !unchanged) body.jump(last.origin, context = false)
        // 文字の大きさを元に戻したときに、検索前と同じページへ戻れるようにする。
        if (!unchanged) settled = body.position?.let { last.origin.position to it }
    }

    private fun endSearch() {
        finding = null
        body.found = null
        showControls(toolbar.visibility == View.VISIBLE)
    }

    private fun refresh(page: Int, count: Int) {
        searchButton.isEnabled = count > 0
        contentsButton.visibility = if (count > 0) View.VISIBLE else View.GONE
        val current = if (count > 0) body.currentHeading else null
        if (count > 0 && displayedHeading != current) {
            displayedHeading = current
            subtitle.text = displayedHeading?.let { content.headings.caption(it) } ?: book.author
        }
        total = count
        updateBookmark()
        slider.isEnabled = count > 1
        if (!tracking) {
            slider.max = maxOf(1, count - 1)
            slider.progress = page
            preview(page)
        }
    }

    private fun showControls(show: Boolean) {
        header.visibility = if (show) View.VISIBLE else View.GONE
        toolbar.visibility = header.visibility
        searchBar.visibility = if (!show && finding != null) View.VISIBLE else View.GONE
        clock.visibility = if (show) View.GONE else View.VISIBLE
        bookmark.visibility = clock.visibility
        updateIllustrationRetry()
    }

    private fun applyStyle(draft: StyleValues, turnPages: Boolean) {
        body.taps = dev.pine.reader.PageTaps.load(this)
        body.effect = PageEffect.load(prefs)
        spread = !prefs.getBoolean("singlePage", false)
        values = draft
        paged = turnPages
        prefs.edit().putBoolean("continuous", !paged).apply()
        catalog.save(values)
        selectChoice(toggle, if (vertical) 0 else 1)
        reflow()
    }

    private fun reflow() {
        if (sections.isEmpty() || body.height == 0 || body.width == 0) return
        val density = resources.displayMetrics.density.coerceAtLeast(1f)
        // 本文の上下の余白を除く前の、アプリに割り当てられた広さで決める。
        val twoPages = paged && spread && BookViewport.Format.fitsSpread(root.width / density, root.height / density)
        val margin = if (twoPages) 32.dp else 14.dp
        if (body.width <= 2 * margin) return
        val frame = BookViewport.Format(body.width, body.height, density, vertical, paged, PineTextStyle(), margin,
            catalog.fontSize(values), if (twoPages) 2 else 1, if (twoPages) 64.dp else 0)
        val extent = (if (paged) frame.extent else if (vertical) body.width - 2 * margin else body.height) / density
        val style = catalog.style(values, extent).copy(pageExtent = if (paged) extent else null,
            colorRGBA = if (dark) 0xe2e4e7ff.toInt() else 0x192935ff)
        val next = frame.copy(style = style)
        if (format == next) return
        format = next
        measuring?.cancel(true)
        val anchor = readingAnchor() ?: content.restore(PinePosition.load(prefs, book.key))
        // 見つけた箇所を表示中に書式を変えたときは、改ページの位置が動いても続けて見えるようにする。
        val found = body.found?.takeIf { body.showsFound }
        body.visibility = View.INVISIBLE
        notice.text = "本文を組んでいます…"
        notice.visibility = View.VISIBLE
        slider.scaleX = if (vertical) -1f else 1f
        refresh(0, 0)
        val book = content
        val shapes = illustrations?.shapes ?: IllustrationShapes()
        measuring = work.submit {
            val result = runCatching {
                val text = IllustratedText(book, next, shapes)
                Installed(text, next.measure(text.sections, text.widths), shapes)
            }
            runOnUiThread {
                if (isDestroyed || isFinishing || format !== next) return@runOnUiThread
                result.mapCatching { install(it, anchor) }.onSuccess {
                    body.visibility = View.VISIBLE
                    if (found != null) body.jump(found)
                    notice.visibility = View.GONE
                    illustrations?.load(anchor?.chapter?.toIntOrNull() ?: 0)
                    fitIllustrations()
                }.onFailure {
                    notice.text = "この作品の本文形式を読み取れませんでした。"
                    showControls(true)
                    retry.visibility = View.VISIBLE
                }
            }
        }
    }

    private fun load() {
        notice.text = "本文を読み込んでいます…"
        retry.visibility = View.GONE
        format = null
        settled = null
        installed = null
        use(null)
        refresh(0, 0)
        work.execute {
            val result = runCatching {
                val content = book.load(applicationContext)
                content to if (content.illustrations.isEmpty()) null
                    else IllustrationStore(content, IllustrationFiles(cacheDir, book.key)).apply { restore() }
            }
            runOnUiThread {
                if (isDestroyed || isFinishing) {
                    result.getOrNull()?.second?.close()
                    return@runOnUiThread
                }
                result.onSuccess { (parsed, store) ->
                    content = parsed
                    use(store)
                    reflow()
                    restoreSearch()
                    locateAnnotations()
                    val recent = prefs.getString("history", "").orEmpty().split(",")
                    val history = listOf(book.id) + recent.filter { it.isNotEmpty() && it != book.id }.take(99)
                    prefs.edit().putString("history", history.joinToString(",")).apply()
                }.onFailure {
                    notice.text = if (it is UnsupportedBook || it is XmlPullParserException)
                        "この作品の本文形式を読み取れませんでした。"
                    else "本文を開けませんでした。\n通信環境を確認して、もう一度お試しください。"
                    showControls(true)
                    retry.visibility = View.VISIBLE
                }
            }
        }
    }

    /** ページの先頭に揃えるたびに少しずつ前へ戻らないよう、読み進めていなければ最初に開いた位置を使い続ける。 */
    private fun readingAnchor(): PinePosition? {
        val shown = body.position ?: return restored
        return settled?.takeIf { it.second == shown }?.first ?: shown
    }

    private fun install(next: Installed, anchor: PinePosition?) {
        val format = format ?: return
        val plates = illustrations?.let {
            IllustrationPlates(this, next.text.items, it, INK, format.density)
        }
        body.install(next.text.sections, format, next.layout, anchor, content.headings, plates)
        installed = next
        settled = anchor?.let { start -> body.position?.let { start to it } }
    }

    private fun use(store: IllustrationStore?) {
        illustrations?.close()
        illustrations = store
        store?.onChange = {
            body.redrawIllustrations()
            updateIllustrationRetry()
        }
        store?.onSettled = ::fitIllustrations
        updateIllustrationRetry()
    }

    /** 大きさが分かった画像に合わせて組み直す。測り終えるまで今の本文を読み続けられるようにする。 */
    private fun fitIllustrations() {
        val current = installed ?: return
        val shapes = illustrations?.shapes ?: return
        val format = format ?: return
        if (body.visibility != View.VISIBLE || shapes == current.shapes) return
        val book = content
        measuring?.cancel(true)
        measuring = work.submit {
            val next = runCatching {
                val text = IllustratedText(book, format, shapes)
                Installed(text, format.measure(text.sections, text.widths, current.text.sections to current.layout), shapes)
            }.getOrNull() ?: return@submit
            runOnUiThread { fit(next, current, format) }
        }
    }

    private fun fit(next: Installed, current: Installed, format: BookViewport.Format) {
        // 待つ間に書式を変えていれば、その組版に新しい大きさが入っているか、完了後にもう一度ここへ来る。
        if (isDestroyed || isFinishing || this.format !== format || installed !== current) return
        if (body.isBusy || tracking) {
            body.postDelayed({ fit(next, current, format) }, 250)
            return
        }
        val found = body.found?.takeIf { body.showsFound }
        install(next, readingAnchor())
        if (found != null && !body.showsFound) body.jump(found)
        fitIllustrations()
    }

    // 文中に代替テキストを置いた画像はタップする枠がない。操作ボタンと一緒に、まとめて再試行するボタンを出す。
    private fun updateIllustrationRetry() {
        val count = illustrations?.failures ?: 0
        retryIllustrations.text = getString(R.string.retry_illustrations, count)
        retryIllustrations.visibility = if (count > 0 && toolbar.visibility == View.VISIBLE) View.VISIBLE else View.GONE
    }

    private fun retryLoadingIllustrations() {
        illustrations?.load(body.position?.chapter?.toIntOrNull() ?: 0)
    }

    private val BookRange.position get() = PinePosition(section.toString(), start)

    // 画面の回転、外観や文字サイズの切り替えで Activity が作り直されても、検索前の位置に戻れるようにする。
    private var restoring: Bundle? = null
    private var restoringNote: Bundle? = null

    override fun onSaveInstanceState(state: Bundle) {
        super.onSaveInstanceState(state)
        // 文字を拡大して作り直しても見つけた箇所が画面から外れないように、表示中ならその位置を基準にする。
        val start = body.found?.takeIf { body.showsFound }?.position ?: readingAnchor()
        start?.let { state.putString("chapter", it.chapter); state.putInt("offset", it.offset) }
        // 書きかけのメモも、画面の回転で失わないようにする。
        restoringNote?.let { state.putBundle("note", it) }
        editor?.takeIf { it.isShowing }?.let {
            state.putBundle("note", Bundle().apply {
                putString("item", it.item.toJson().toString())
                putBoolean("new", it.isNew)
                putString("text", it.text)
            })
        }
        restoring?.let { state.putBundle("search", it); return }
        val finding = finding ?: return
        state.putBundle("search", Bundle().apply {
            putString("query", results.query)
            putInt("index", finding.index)
            putInt("section", finding.origin.section)
            putInt("start", finding.origin.start)
            putInt("end", finding.origin.end)
            putInt("stop", finding.stop)
            putString("pages", finding.pages)
        })
    }

    private fun restoreSearch() {
        val saved = restoring ?: return
        val query = saved.getString("query").orEmpty()
        val origin = BookRange(saved.getInt("section"), saved.getInt("start"), saved.getInt("end"))
        bookSearch().start(query) { result ->
            restoring = null
            results = result.getOrNull() ?: return@start
            val index = saved.getInt("index")
            val match = results.matches.getOrNull(index) ?: return@start
            body.found = match.range
            showFinding(Finding(index, origin, saved.getInt("stop"), saved.getString("pages").orEmpty()))
        }
    }

    override fun onDestroy() {
        searchDialog?.dismiss()
        contentsDialog?.dismiss()
        editor?.dismiss()
        search?.close()
        illustrations?.close()
        super.onDestroy()
    }

    override fun onPause() {
        body.position?.let { content.bookmark(it).save(prefs, book.key) }
        super.onPause()
    }
}

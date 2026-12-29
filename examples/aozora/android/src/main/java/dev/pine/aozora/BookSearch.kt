package dev.pine.aozora

import android.app.Dialog
import android.graphics.drawable.ColorDrawable
import android.graphics.drawable.InsetDrawable
import android.os.Build
import android.text.Editable
import android.text.Spannable
import android.text.SpannableString
import android.text.TextUtils
import android.text.TextWatcher
import android.text.style.BackgroundColorSpan
import android.view.Gravity
import android.view.View
import android.view.ViewGroup
import android.view.ViewGroup.LayoutParams.MATCH_PARENT
import android.view.ViewGroup.LayoutParams.WRAP_CONTENT
import android.view.WindowInsets
import android.view.WindowInsetsController
import android.view.WindowManager
import android.view.inputmethod.EditorInfo
import android.view.inputmethod.InputMethodManager
import android.widget.AbsListView
import android.widget.BaseAdapter
import android.widget.EditText
import android.widget.FrameLayout
import android.widget.ImageView
import android.widget.LinearLayout
import android.widget.ListView
import java.util.concurrent.ExecutorService
import java.util.concurrent.Executors
import java.util.concurrent.Future

data class SearchResults(val query: String = "", val matches: List<SearchMatch> = emptyList())

/** 一つの作品の検索を背景で行う。組版の計測を待たないよう、専用のスレッドを使う。 */
class BookSearch(sections: List<String>, private val post: (() -> Unit) -> Unit) {
    private val worker: ExecutorService = Executors.newSingleThreadExecutor()
    private var running: Future<*>? = null
    private var version = 0
    // 入力のたびに取り消す検索とは分けて作る。続けて入力しても作り直さず、後の検索は完成を待つ。
    private val building = worker.submit<SearchIndex> { SearchIndex(sections) }
    val index: SearchIndex? get() = if (building.isDone) runCatching { building.get() }.getOrNull() else null

    /** 前の検索を取り消してから始める。done は最後に始めた検索についてだけ呼ぶ。 */
    fun start(query: String, done: (Result<SearchResults>) -> Unit) {
        cancel()
        val current = version
        running = worker.submit {
            val result = runCatching {
                SearchResults(query, building.get().find(query))
            }
            post { if (version == current) done(result) }
        }
    }

    /** 検索とは別に、できあがった本文のデータを背景で使う。検索語の入力では取り消さない。 */
    fun <T> use(job: (SearchIndex) -> T, done: (T) -> Unit) {
        worker.execute {
            // 本文を読み取れなければ何もしない。保存済みのデータは変わらない。
            val result = runCatching { job(building.get()) }.getOrElse { return@execute }
            post { done(result) }
        }
    }

    fun cancel() {
        version++
        running?.cancel(true)
        running = null
    }

    fun close() {
        cancel()
        worker.shutdownNow()
    }
}

fun Screen.showSearch(search: BookSearch, headings: List<Heading>, previous: SearchResults, current: Int?,
                      choose: (SearchResults, Int) -> Unit): Dialog {
    val dialog = Dialog(this, R.style.LibraryTheme)
    var results = SearchResults()
    var restoring = previous.matches.isNotEmpty()
    val sheet = stack(LinearLayout.VERTICAL).apply { setBackgroundColor(PAPER) }
    val field = EditText(this)
    val status = label("", 13, SECONDARY)
    val message = label("", 15, SECONDARY).apply { gravity = Gravity.CENTER }
    val list = ListView(this)
    val adapter = object : BaseAdapter() {
        override fun getCount() = results.matches.size
        override fun getItem(position: Int) = results.matches[position]
        override fun getItemId(position: Int) = position.toLong()
        override fun getView(position: Int, convertView: View?, parent: ViewGroup): View {
            val match = results.matches[position]
            val index = requireNotNull(search.index)
            val excerpt = index.excerpt(match)
            val row = stack(LinearLayout.VERTICAL).apply { setPadding(20.dp, 12.dp, 20.dp, 12.dp) }
            row.put(label("", 16).apply {
                text = SpannableString(excerpt.text).apply {
                    setSpan(BackgroundColorSpan(getColor(R.color.found)), excerpt.matched.first, excerpt.matched.last + 1,
                        Spannable.SPAN_EXCLUSIVE_EXCLUSIVE)
                }
                maxLines = 3
                ellipsize = TextUtils.TruncateAt.END
                setLineSpacing(0f, 1.25f)
            })
            val place = listOfNotNull(headings.caption(match.range),
                getString(R.string.percent, Math.round(index.progress(match) * 100)))
            row.put(label(place.joinToString("　"), 13, SECONDARY).apply { setPadding(0, 6.dp, 0, 0) })
            return row
        }
    }
    fun update() {
        val query = field.text.toString()
        if (search.index == null) message.text = "本文を調べています…"
        search.start(query) { result ->
            result.onSuccess {
                results = it
                adapter.notifyDataSetChanged()
                val blank = query.isBlank()
                status.text = if (blank) "" else getString(R.string.matches, it.matches.size)
                message.text = when {
                    it.matches.isNotEmpty() -> ""
                    blank -> "作品の中の言葉を探せます"
                    else -> "見つかりませんでした"
                }
                list.setSelection(if (restoring && current != null) maxOf(0, current - 1) else 0)
                restoring = false
            }.onFailure {
                message.text = "本文を検索できませんでした。"
            }
        }
    }
    fun hideKeyboard() {
        getSystemService(InputMethodManager::class.java).hideSoftInputFromWindow(field.windowToken, 0)
    }

    val header = stack().apply { setPadding(16.dp, 8.dp, 4.dp, 8.dp) }
    val box = stack().apply { background = pill(MIST, 13) }
    box.put(ImageView(this).apply {
        setImageResource(android.R.drawable.ic_menu_search)
        setColorFilter(SECONDARY)
        setPadding(9.dp, 0, 6.dp, 0)
        importantForAccessibility = View.IMPORTANT_FOR_ACCESSIBILITY_NO
    }, 42.dp, 26.dp)
    field.apply {
        background = null
        setPadding(0, 0, 12.dp, 0)
        hint = "本文を検索"
        setTextColor(INK)
        setHintTextColor(SECONDARY)
        textSize = 16f
        isSingleLine = true
        imeOptions = EditorInfo.IME_ACTION_SEARCH or EditorInfo.IME_FLAG_NO_FULLSCREEN
        setText(previous.query)
        setSelection(text.length)
        setOnEditorActionListener { _, _, _ -> hideKeyboard(); true }
        addTextChangedListener(object : TextWatcher {
            override fun beforeTextChanged(s: CharSequence?, start: Int, count: Int, after: Int) {}
            override fun onTextChanged(s: CharSequence?, start: Int, before: Int, count: Int) {}
            override fun afterTextChanged(s: Editable?) {
                restoring = false
                update()
            }
        })
    }
    box.put(field, 0, MATCH_PARENT, 1f)
    header.put(box, 0, 46.dp, 1f)
    header.put(label("閉じる", 15, ACCENT, true).apply {
        gravity = Gravity.CENTER
        setOnClickListener { dialog.dismiss() }
    }, 72.dp, 48.dp)
    sheet.put(header)
    status.setPadding(20.dp, 0, 20.dp, 6.dp)
    status.accessibilityLiveRegion = View.ACCESSIBILITY_LIVE_REGION_POLITE
    sheet.put(status)
    val body = FrameLayout(this)
    list.adapter = adapter
    list.divider = InsetDrawable(ColorDrawable(getColor(R.color.divider)), 20.dp, 0, 20.dp, 0)
    list.dividerHeight = 1
    list.setOnItemClickListener { _, _, position, _ ->
        hideKeyboard()
        dialog.dismiss()
        choose(results, position)
    }
    list.setOnScrollListener(object : AbsListView.OnScrollListener {
        override fun onScrollStateChanged(view: AbsListView, state: Int) {
            if (state == AbsListView.OnScrollListener.SCROLL_STATE_TOUCH_SCROLL) hideKeyboard()
        }
        override fun onScroll(view: AbsListView, first: Int, visible: Int, total: Int) {}
    })
    body.addView(list, FrameLayout.LayoutParams(MATCH_PARENT, MATCH_PARENT))
    body.addView(message, FrameLayout.LayoutParams(MATCH_PARENT, WRAP_CONTENT, Gravity.CENTER))
    sheet.put(body, MATCH_PARENT, 0, 1f)
    if (Build.VERSION.SDK_INT >= 35) {
        sheet.setOnApplyWindowInsetsListener { view, insets ->
            val safe = insets.getInsets(WindowInsets.Type.systemBars() or
                WindowInsets.Type.displayCutout() or WindowInsets.Type.ime())
            view.setPadding(safe.left, safe.top, safe.right, safe.bottom)
            insets
        }
    }
    dialog.setContentView(sheet)
    dialog.setOnDismissListener { search.cancel() }
    dialog.window?.apply {
        setLayout(MATCH_PARENT, MATCH_PARENT)
        val keyboard = if (previous.query.isEmpty()) WindowManager.LayoutParams.SOFT_INPUT_STATE_VISIBLE
            else WindowManager.LayoutParams.SOFT_INPUT_STATE_HIDDEN
        @Suppress("DEPRECATION")
        setSoftInputMode(keyboard or WindowManager.LayoutParams.SOFT_INPUT_ADJUST_RESIZE)
    }
    dialog.show()
    if (Build.VERSION.SDK_INT >= 35 && !dark) {
        val light = WindowInsetsController.APPEARANCE_LIGHT_NAVIGATION_BARS or
            WindowInsetsController.APPEARANCE_LIGHT_STATUS_BARS
        dialog.window?.insetsController?.setSystemBarsAppearance(light, light)
    }
    field.requestFocus()
    update()
    return dialog
}

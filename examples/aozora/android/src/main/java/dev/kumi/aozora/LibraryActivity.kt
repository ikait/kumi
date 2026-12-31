package dev.kumi.aozora

import android.app.AlertDialog
import android.content.Intent
import android.graphics.Bitmap
import android.graphics.Canvas
import android.graphics.Color
import android.graphics.Paint
import android.graphics.Path
import android.graphics.Typeface
import android.graphics.drawable.ColorDrawable
import android.graphics.drawable.InsetDrawable
import android.os.Bundle
import android.text.Editable
import android.text.TextUtils
import android.text.TextWatcher
import android.view.Gravity
import android.view.View
import android.view.ViewGroup
import android.view.ViewGroup.LayoutParams.MATCH_PARENT
import android.view.ViewGroup.LayoutParams.WRAP_CONTENT
import android.view.inputmethod.EditorInfo
import android.view.inputmethod.InputMethodManager
import android.widget.BaseAdapter
import android.widget.EditText
import android.widget.ImageView
import android.widget.LinearLayout
import android.widget.ListView

class LibraryActivity : Screen() {
    private val count by lazy { label("", 14, SECONDARY) }
    private val search by lazy { EditText(this) }
    private val message by lazy { label("目録を読み込んでいます…", 16, SECONDARY) }
    private val list by lazy { ListView(this) }
    private val covers by lazy { (0..5).map { cover(it) } }
    private val adapter = Books()
    private var catalog = emptyList<Book>()
    private var results = emptyList<Book>()
    private var tab = 0
    private var version = 0
    private lateinit var tabs: LinearLayout

    override fun onCreate(state: Bundle?) {
        super.onCreate(state)
        tab = state?.getInt("tab") ?: 0
        val main = stack(LinearLayout.VERTICAL).apply {
            setPadding(20.dp, 0, 20.dp, 0)
            isFocusableInTouchMode = true
        }
        root.put(main, MATCH_PARENT, WRAP_CONTENT)
        val header = stack()
        header.put(ImageView(this).apply { setImageResource(R.drawable.book) }, 32.dp, 32.dp)
        val title = label("青空文庫", 28)
        title.typeface = Typeface.create("serif", Typeface.BOLD)
        title.setPadding(10.dp, 0, 0, 0)
        header.put(title, 0, WRAP_CONTENT, 1f)
        header.put(count, WRAP_CONTENT)
        val about = ImageView(this).apply {
            contentDescription = "出典とライセンス"
            setImageResource(android.R.drawable.ic_menu_info_details)
            setColorFilter(ACCENT)
            setPadding(8.dp, 10.dp, 0, 10.dp)
            setOnClickListener {
                val credits = assets.open("credits.txt").bufferedReader().use { it.readText() }
                AlertDialog.Builder(this@LibraryActivity).setTitle("出典とライセンス").setMessage(credits)
                    .setPositiveButton("閉じる", null).show()
            }
        }
        header.put(about, 32.dp, 44.dp)
        main.put(header, MATCH_PARENT, 68.dp)

        val field = stack()
        field.background = pill(MIST, 13)
        val icon = ImageView(this).apply {
            setImageResource(android.R.drawable.ic_menu_search)
            setColorFilter(SECONDARY)
            setPadding(9.dp, 0, 6.dp, 0)
        }
        field.put(icon, 42.dp, 26.dp)
        val clear = label("×", 22, SECONDARY).apply {
            contentDescription = "検索をクリア"
            gravity = Gravity.CENTER
            setOnClickListener { search.text.clear() }
        }
        search.apply {
            background = null
            setPadding(0, 0, 0, 0)
            hint = "作品名・著者名・読みで検索"
            setTextColor(INK)
            setHintTextColor(SECONDARY)
            textSize = 16f
            isSingleLine = true
            imeOptions = EditorInfo.IME_ACTION_SEARCH
            setOnEditorActionListener { _, _, _ -> dismissKeyboard(); true }
            setText(state?.getString("query") ?: "")
            addTextChangedListener(object : TextWatcher {
                override fun beforeTextChanged(s: CharSequence?, start: Int, count: Int, after: Int) {}
                override fun onTextChanged(s: CharSequence?, start: Int, before: Int, count: Int) {}
                override fun afterTextChanged(s: Editable?) {
                    clear.visibility = if (s.isNullOrEmpty()) View.GONE else View.VISIBLE
                    refresh()
                }
            })
        }
        clear.visibility = if (search.text.isEmpty()) View.GONE else View.VISIBLE
        field.put(search, 0, MATCH_PARENT, 1f)
        field.put(clear, 42.dp, MATCH_PARENT)
        main.put(field, MATCH_PARENT, 46.dp)
        main.put(View(this), MATCH_PARENT, 14.dp)
        tabs = choices(listOf("おすすめ", "すべて", "読書履歴"), tab) {
            dismissKeyboard()
            tab = it
            refresh()
        }
        main.put(tabs, MATCH_PARENT, 36.dp)
        main.put(View(this), MATCH_PARENT, 8.dp)
        list.adapter = adapter
        list.divider = InsetDrawable(ColorDrawable(getColor(R.color.divider)), 20.dp, 0, 20.dp, 0)
        list.dividerHeight = 1
        list.isVerticalScrollBarEnabled = false
        list.setOnItemClickListener { _, _, position, _ ->
            dismissKeyboard()
            startActivity(Intent(this, ReaderActivity::class.java).putExtra("book", results[position].row))
        }
        message.gravity = Gravity.CENTER
        root.put(message, MATCH_PARENT, 0, 1f)
        root.put(list, MATCH_PARENT, 0, 1f)
        list.emptyView = message
        work.execute {
            val books = runCatching { Book.catalog(applicationContext) }.getOrNull()
            runOnUiThread {
                if (isDestroyed) return@runOnUiThread
                if (books == null) message.text = "目録を読み込めませんでした" else {
                    catalog = books
                    refresh(state?.getInt("position") ?: 0)
                }
            }
        }
    }

    override fun onResume() {
        super.onResume()
        if (tab == 2 && search.text.isBlank() && catalog.isNotEmpty()) refresh()
    }

    override fun onSaveInstanceState(state: Bundle) {
        state.putInt("tab", tab)
        state.putString("query", search.text.toString())
        state.putInt("position", list.firstVisiblePosition)
        super.onSaveInstanceState(state)
    }

    private fun dismissKeyboard() {
        getSystemService(InputMethodManager::class.java).hideSoftInputFromWindow(search.windowToken, 0)
        search.clearFocus()
    }

    private fun refresh(position: Int = 0) {
        val query = Book.query(search.text.toString())
        val searching = query.isNotEmpty()
        tabs.visibility = if (searching) View.GONE else View.VISIBLE
        val request = ++version
        val selected = tab
        val books = catalog
        if (books.isEmpty()) return
        work.execute {
            val matches = when {
                searching -> books.filter { book -> query.all { it in book.terms } }
                selected == 0 -> books.filter { it.rank >= 0 }.sortedBy { it.rank }
                selected == 2 -> {
                    val byId = books.associateBy { it.id }
                    prefs.getString("history", "").orEmpty().split(",").mapNotNull { byId[it] }
                }
                else -> books
            }
            runOnUiThread {
                if (isDestroyed || request != version) return@runOnUiThread
                results = matches
                val number = if (searching) matches.size else books.size
                count.text = getString(R.string.count, number)
                message.text = if (searching) "該当する作品がありません" else "読んだ作品がここに並びます"
                adapter.notifyDataSetChanged()
                list.setSelection(position)
            }
        }
    }

    private inner class Books : BaseAdapter() {
        override fun getCount() = results.size
        override fun getItem(position: Int) = results[position]
        override fun getItemId(position: Int) = getItem(position).id.toLong()
        override fun getView(position: Int, view: View?, parent: ViewGroup): View {
            val book = getItem(position)
            val holder = view?.tag as? Cell ?: Cell()
            holder.image.setImageBitmap(covers[(if (book.rank < 0) book.id.toInt() else book.rank) % 6])
            holder.title.text = book.title
            holder.detail.text = getString(R.string.byline, book.author, book.edition)
            return holder.container
        }
    }

    private inner class Cell {
        val container = stack()
        val image = ImageView(this@LibraryActivity)
        val title = label("", 18, bold = true)
        val detail = label("", 13, SECONDARY)
        init {
            container.tag = this
            container.setPadding(20.dp, 0, 20.dp, 0)
            container.minimumHeight = 90.dp
            container.put(image, 46.dp, 62.dp)
            val labels = stack(LinearLayout.VERTICAL)
            labels.setPadding(16.dp, 6.dp, 8.dp, 6.dp)
            title.maxLines = 2
            title.ellipsize = TextUtils.TruncateAt.END
            detail.maxLines = 1
            detail.ellipsize = TextUtils.TruncateAt.END
            detail.setPadding(0, 5.dp, 0, 0)
            labels.put(title)
            labels.put(detail)
            container.put(labels, 0, WRAP_CONTENT, 1f)
            container.put(label("›", 23, 0xffa3aeb5.toInt()), 14.dp)
        }
    }

    private fun cover(index: Int): Bitmap {
        val sky = listOf("#244671", "#c4593d", "#f1af69", "#5b9ea5", "#e4c65b", "#7776a5")[index]
        val hill = listOf("#142644", "#682e30", "#953d31", "#145464", "#466646", "#3d355f")[index]
        val image = Bitmap.createBitmap(46.dp, 62.dp, Bitmap.Config.ARGB_8888)
        val paint = Paint(Paint.ANTI_ALIAS_FLAG)
        with(Canvas(image)) {
            scale(width / 46f, height / 62f)
            clipPath(Path().apply { addRoundRect(0f, 0f, 46f, 62f, 4f, 4f, Path.Direction.CW) })
            drawColor(Color.parseColor(sky))
            paint.color = Color.parseColor("#fff2cd")
            drawCircle(if (index % 2 == 0) 32f else 18f, 19f, 7f, paint)
            if (index == 0 || index == 5) {
                for ((x, y) in listOf(12 to 9, 19 to 19, 39 to 7, 13 to 29, 32 to 32)) {
                    drawCircle(x.toFloat(), y.toFloat(), 0.65f, paint)
                }
            }
            paint.color = Color.parseColor(hill)
            for (y in listOf(40f, 50f)) {
                paint.alpha = if (y == 40f) 128 else 255
                drawPath(Path().apply {
                    moveTo(0f, y)
                    quadTo(24f, if (y == 40f) 13f else 63f, 46f, y - 10f)
                    lineTo(46f, 62f)
                    lineTo(0f, 62f)
                }, paint)
            }
            paint.color = 0x2b000000
            drawRect(0f, 0f, 4f, 62f, paint)
            paint.color = 0x66ffffff
            drawRect(4f, 0f, 4.7f, 62f, paint)
        }
        return image
    }
}

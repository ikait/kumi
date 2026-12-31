package dev.kumi.aozora

import android.app.Dialog
import android.graphics.Color
import android.graphics.drawable.ColorDrawable
import android.text.Spannable
import android.text.SpannableString
import android.text.TextUtils
import android.text.style.BackgroundColorSpan
import android.view.Gravity
import android.view.View
import android.view.ViewGroup
import android.view.ViewGroup.LayoutParams.MATCH_PARENT
import android.view.ViewGroup.LayoutParams.WRAP_CONTENT
import android.widget.BaseAdapter
import android.widget.FrameLayout
import android.widget.LinearLayout
import android.widget.ListView

// 同じ章番号が別の部にもあるので、現在の見出しには上位の題名も添える。
fun List<Heading>.caption(index: Int): String {
    val path = mutableListOf(get(index).title)
    var level = get(index).level
    for (i in index - 1 downTo 0) {
        if (level == 3) break
        if (get(i).level < level) {
            level = get(i).level
            path.add(0, get(i).title)
        }
    }
    return path.joinToString("  /  ")
}

/** 本文の範囲を含む見出し。最初の見出しより前にあるときは null。 */
fun List<Heading>.caption(range: BookRange): String? =
    indexOfLast { it.section < range.section || (it.section == range.section && it.offset <= range.start) }
        .takeIf { it >= 0 }?.let(::caption)

/** しおりとマーカーの一覧に表示する一件。isMissing は、作品の更新で元の箇所が見つからなくなったもの。 */
class AnnotationRow(val item: Annotation, val caption: String, val isMissing: Boolean)

/** 一覧での操作。edit と delete は、変更が済んだら最後の引数を呼んで一覧を更新する。 */
class ContentsActions(val choose: (Int) -> Unit, val open: (Annotation) -> Unit,
                      val edit: (Annotation, () -> Unit) -> Unit, val delete: (Annotation, () -> Unit) -> Unit)

/** 目次、しおり、マーカーとメモの一覧。 */
fun Screen.showContents(headings: List<Heading>, current: Int?, rows: () -> List<AnnotationRow>,
                        actions: ContentsActions): Dialog {
    val dialog = Dialog(this)
    val sheet = stack(LinearLayout.VERTICAL).apply {
        background = pill(PAPER, 20)
        setPadding(0, 6.dp, 0, 12.dp)
    }
    val header = stack().apply { setPadding(16.dp, 0, 8.dp, 0) }
    var tab = if (headings.isEmpty()) 1 else 0
    var shown = emptyList<AnnotationRow>()
    val list = ListView(this)
    val message = label("", 15, SECONDARY).apply {
        gravity = Gravity.CENTER
        setPadding(28.dp, 0, 28.dp, 0)
        setLineSpacing(0f, 1.3f)
    }

    fun headingRow(position: Int): View {
        val item = headings[position]
        val active = position == current
        val row = stack().apply {
            minimumHeight = 52.dp
            setPadding((20 + 18 * (item.level - 3)).dp, 12.dp, 20.dp, 12.dp)
            contentDescription = headings.caption(position) + if (active) "、現在の章" else ""
        }
        row.put(label(item.title, 21 - item.level, if (active) ACCENT else INK,
            item.level == 3 || active), 0, WRAP_CONTENT, 1f)
        if (active) row.put(label("✓", 17, ACCENT, true), 22.dp, 24.dp)
        return row
    }

    fun reload() {
        val kind = if (tab == 1) Annotation.Kind.BOOKMARK else Annotation.Kind.MARKER
        shown = if (tab == 0) emptyList() else rows().filter { it.item.kind == kind }
        message.text = when {
            tab == 0 -> if (headings.isEmpty()) "この作品には見出しがありません" else ""
            shown.isNotEmpty() -> ""
            tab == 1 -> "読書画面の右上から、今のページにしおりを付けられます"
            else -> "本文を長押しして選ぶと、マーカーとメモを付けられます"
        }
        (list.adapter as BaseAdapter).notifyDataSetChanged()
    }

    fun annotationRow(row: AnnotationRow): View {
        val item = row.item
        val view = stack().apply { setPadding(20.dp, 12.dp, 4.dp, 12.dp) }
        val texts = stack(LinearLayout.VERTICAL)
        texts.put(label("", 16).apply {
            // 長い範囲を選んだときも、一覧の組版に時間がかからないようにする。
            text = SpannableString(item.quote(120)).apply {
                if (item.kind == Annotation.Kind.MARKER)
                    setSpan(BackgroundColorSpan(getColor(R.color.marker)), 0, length, Spannable.SPAN_EXCLUSIVE_EXCLUSIVE)
            }
            maxLines = 2
            ellipsize = TextUtils.TruncateAt.END
            setLineSpacing(0f, 1.25f)
        })
        if (item.note.isNotEmpty()) texts.put(label(item.note.take(400), 15).apply {
            maxLines = 3
            ellipsize = TextUtils.TruncateAt.END
            setLineSpacing(0f, 1.2f)
            setPadding(0, 6.dp, 0, 0)
        })
        texts.put(label(row.caption, 13, SECONDARY).apply { setPadding(0, 6.dp, 0, 0) })
        view.put(texts, 0, WRAP_CONTENT, 1f)
        fun button(title: String, name: String, action: () -> Unit) = view.put(label(title, 14, ACCENT, true).apply {
            gravity = Gravity.CENTER
            contentDescription = name
            setOnClickListener { action() }
        }, 52.dp, 48.dp)
        if (item.kind == Annotation.Kind.MARKER) button("編集", "メモを編集") { actions.edit(item, ::reload) }
        button("削除", if (item.kind == Annotation.Kind.MARKER) "マーカーを削除" else "しおりを削除") { actions.delete(item, ::reload) }
        return view
    }

    header.put(choices(listOf("目次", "しおり", "メモ"), tab) {
        tab = it
        reload()
        list.setSelection(0)
    }, 0, 38.dp, 1f)
    header.put(label("閉じる", 15, ACCENT, true).apply {
        gravity = Gravity.CENTER
        setOnClickListener { dialog.dismiss() }
    }, 76.dp, 54.dp)
    sheet.put(header)
    list.apply {
        divider = ColorDrawable(MIST)
        dividerHeight = 1.dp
        // 行の中のボタンと、行そのものを別々に押せるようにする。
        itemsCanFocus = false
        adapter = object : BaseAdapter() {
            override fun getCount() = if (tab == 0) headings.size else shown.size
            override fun getItem(position: Int): Any = if (tab == 0) headings[position] else shown[position]
            override fun getItemId(position: Int) = position.toLong()
            override fun getView(position: Int, convertView: View?, parent: ViewGroup) =
                if (tab == 0) headingRow(position) else annotationRow(shown[position])
        }
        setOnItemClickListener { _, _, index, _ ->
            if (tab == 0) {
                dialog.dismiss()
                actions.choose(index)
            } else {
                val row = shown[index]
                if (!row.isMissing) {
                    dialog.dismiss()
                    actions.open(row.item)
                } else if (row.item.kind == Annotation.Kind.MARKER) actions.edit(row.item, ::reload)
            }
        }
    }
    val body = FrameLayout(this)
    body.addView(list, FrameLayout.LayoutParams(MATCH_PARENT, MATCH_PARENT))
    body.addView(message, FrameLayout.LayoutParams(MATCH_PARENT, WRAP_CONTENT, Gravity.CENTER))
    sheet.put(body, MATCH_PARENT, 0, 1f)
    reload()
    dialog.setContentView(sheet)
    dialog.window?.setBackgroundDrawable(ColorDrawable(Color.TRANSPARENT))
    dialog.show()
    dialog.window?.setLayout(minOf(520.dp, root.width - 32.dp), (root.height * 0.8).toInt())
    if (tab == 0 && current != null) list.setSelection(maxOf(0, current - 2))
    return dialog
}

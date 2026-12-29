package dev.pine.aozora

import android.app.AlertDialog
import android.app.Dialog
import android.graphics.Color
import android.graphics.drawable.ColorDrawable
import android.text.Spannable
import android.text.SpannableString
import android.text.TextUtils
import android.text.style.BackgroundColorSpan
import android.view.Gravity
import android.view.ViewGroup.LayoutParams.MATCH_PARENT
import android.view.WindowManager
import android.widget.EditText
import android.widget.LinearLayout
import java.io.IOException

/**
 * マーカーに付けるメモを編集する。保存できるまで画面を閉じず、入力した文章を失わないようにする。
 * draft は、画面が作り直される前に入力していた文章。
 */
class NoteEditor(private val screen: Screen, val item: Annotation, val isNew: Boolean, draft: String?,
                 save: (Annotation) -> Unit, delete: (NoteEditor) -> Unit) {
    private val field = EditText(screen)
    val text get() = field.text.toString()
    // 破棄を確かめる間に画面が作り直されても書きかけの文章を復元できるよう、決まるまで閉じない。
    private val dialog = object : Dialog(screen) {
        override fun cancel() {
            if (text == item.note) super.cancel() else confirmDiscard()
        }
    }
    private var confirmation: AlertDialog? = null
    val isShowing get() = dialog.isShowing

    init {
        with(screen) {
            val sheet = stack(LinearLayout.VERTICAL).apply {
                background = pill(PAPER, 20)
                setPadding(20.dp, 6.dp, 20.dp, 16.dp)
            }
            val header = stack()
            fun action(title: String, run: () -> Unit) = label(title, 15, ACCENT, true).apply {
                gravity = Gravity.CENTER
                setOnClickListener { run() }
            }
            header.put(action("キャンセル") { dialog.cancel() }, 84.dp, 50.dp)
            header.put(label("メモ", 17, bold = true).apply { gravity = Gravity.CENTER }, 0, 50.dp, 1f)
            header.put(action("保存") {
                try {
                    save(item.copy(note = text.trim()))
                    dialog.dismiss()
                } catch (error: IOException) {
                    showSaveFailure()
                }
            }, 84.dp, 50.dp)
            sheet.put(header)
            sheet.put(label("", 15).apply {
                text = SpannableString(item.quote(200)).apply {
                    setSpan(BackgroundColorSpan(getColor(R.color.marker)), 0, length, Spannable.SPAN_EXCLUSIVE_EXCLUSIVE)
                }
                maxLines = 2
                ellipsize = TextUtils.TruncateAt.END
                setLineSpacing(0f, 1.25f)
                setPadding(0, 0, 0, 12.dp)
            })
            field.apply {
                background = pill(MIST, 12)
                setPadding(14.dp, 12.dp, 14.dp, 12.dp)
                gravity = Gravity.TOP or Gravity.START
                setTextColor(INK)
                setHintTextColor(SECONDARY)
                textSize = 16f
                hint = "メモを入力"
                minLines = 2
                maxLines = 8
                setText(draft ?: item.note)
                setSelection(length())
            }
            sheet.put(field)
            if (!isNew) sheet.put(label("マーカーとメモを削除", 15, getColor(R.color.danger), true).apply {
                gravity = Gravity.CENTER
                setOnClickListener { delete(this@NoteEditor) }
            }, MATCH_PARENT, 52.dp)
            dialog.setContentView(sheet)
            dialog.setCanceledOnTouchOutside(false)
            dialog.window?.apply {
                setBackgroundDrawable(ColorDrawable(Color.TRANSPARENT))
                @Suppress("DEPRECATION")
                setSoftInputMode(WindowManager.LayoutParams.SOFT_INPUT_STATE_VISIBLE or
                    WindowManager.LayoutParams.SOFT_INPUT_ADJUST_RESIZE)
            }
            dialog.show()
            dialog.window?.setLayout(minOf(520.dp, resources.displayMetrics.widthPixels - 32.dp), WindowManager.LayoutParams.WRAP_CONTENT)
            field.requestFocus()
        }
    }

    // 戻る操作で書きかけのメモを捨てないよう、確かめてから閉じる。
    private fun confirmDiscard() {
        confirmation = AlertDialog.Builder(screen).setMessage("変更を破棄しますか？")
            .setPositiveButton("破棄") { _, _ -> dialog.dismiss() }
            .setNegativeButton("編集を続ける", null)
            .show()
    }

    fun dismiss() {
        confirmation?.dismiss()
        dialog.dismiss()
    }
}

fun Screen.showSaveFailure() {
    AlertDialog.Builder(this).setTitle("保存できませんでした")
        .setMessage("端末の空き容量を確認してください。以前のしおりとメモは残っています。")
        .setPositiveButton("閉じる", null).show()
}

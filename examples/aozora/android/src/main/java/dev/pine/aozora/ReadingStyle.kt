package dev.pine.aozora

import android.app.Dialog
import dev.pine.reader.PageTaps
import android.content.Context
import android.content.SharedPreferences
import android.graphics.Color
import android.graphics.drawable.ColorDrawable
import android.view.Gravity
import android.view.ViewGroup.LayoutParams.MATCH_PARENT
import android.view.ViewGroup.LayoutParams.WRAP_CONTENT
import android.widget.LinearLayout
import android.widget.ScrollView
import android.widget.SeekBar
import dev.pine.PineTextStyle
import org.json.JSONArray
import org.json.JSONObject
import kotlin.math.roundToInt

typealias StyleValues = Map<String, String>

class ReadingStyle(private val context: Context, private val store: SharedPreferences) {
    data class Field(val group: String, val id: String, val title: String, val choices: List<String>,
                     val labels: List<String>, val initial: String)

    private fun JSONArray.strings() = List(length()) { getString(it) }
    private val config = context.assets.open("styles.json").bufferedReader().use { JSONObject(it.readText()) }
    val fields = config.getJSONArray("fields").let { array ->
        List(array.length()) { index ->
            val obj = array.getJSONObject(index)
            val choices = obj.getJSONArray("choices").strings()
            Field(obj.getString("group"), obj.getString("id"), obj.getString("title"), choices,
                obj.optJSONArray("labels")?.strings() ?: choices, obj.optString("initial", choices.first()))
        }
    }
    val presets = config.getJSONArray("presets").let { array ->
        List(array.length()) { index ->
            val obj = array.getJSONObject(index)
            obj.getString("name") to normalized(obj.getJSONObject("values"))
        }
    }

    // 選択肢を並べ替えても復元できるよう、位置ではなく値を保存する。
    private fun normalized(saved: JSONObject): StyleValues = fields.associate { field ->
        val value = saved.optString(field.id)
        field.id to if (value in field.choices) value else field.initial
    }

    fun restore(custom: Boolean = false): StyleValues {
        val raw = store.getString(if (custom) "style.custom" else "style.current", null)
        if (raw != null) runCatching { normalized(JSONObject(raw)) }.getOrNull()?.let { return it }
        val defaults = presets.first().second
        return if (!custom && store.getBoolean("horizontal", false))
            defaults + ("writing-mode" to "horizontal-tb") else defaults
    }

    // 端末の文字サイズに合わせるかは読む人に必要な大きさの設定なので、プリセットを替えても引き継ぐ。
    fun applying(next: StyleValues, current: StyleValues): StyleValues =
        next + ("system-text-size" to current.getValue("system-text-size"))

    fun presetIndex(values: StyleValues) = presets.indexOfFirst { applying(it.second, values) == values }

    fun save(values: StyleValues) {
        val encoded = JSONObject(values).toString()
        val change = store.edit().putString("style.current", encoded)
        if (presetIndex(values) < 0) change.putString("style.custom", encoded)
        change.apply()
    }

    /** 端末の設定に合わせて拡大した後の、本文の文字サイズ（dp）。 */
    fun fontSize(values: StyleValues): Float {
        val size = values.getValue("font-size").toFloat()
        if (values["system-text-size"] != "on") return size
        return size * PineTextStyle.systemTextScale(size, context.resources.displayMetrics)
    }

    fun style(values: StyleValues, extent: Float): PineTextStyle {
        fun number(key: String) = values.getValue(key).toFloat()
        // 行送りは画面に整数行入る値に寄せ、ルビが本文と重ならない幅を残す。
        val size = fontSize(values)
        val minimum = maxOf(1.5f, 1f + number("--pine-ruby-scale") + number("--pine-ruby-gap") + 1f / 16f)
        val lines = (extent / size / maxOf(minimum, number("line-height"))).roundToInt().coerceAtLeast(1)
        val pitch = (extent / lines / size).coerceIn(minimum, 2.5f)
        val css = (values - listOf("paragraphRows", "line-height", "system-text-size"))
            .filterNot { it.key == "font-family" && it.value == "system" }
            .entries.joinToString(";") { "${it.key}:${it.value}" }
        return PineTextStyle(styleSheet = "body{$css}" + config.getString("headings"), lineHeight = pitch,
            paragraphSpacing = number("paragraphRows") * pitch, colorRGBA = 0x192935ff,
            // 別スレッドで測るページの寸法と表示を一致させるため、ここで倍率を決める。
            followsSystemTextSize = values["system-text-size"] == "on")
            .resolvingSystemTextSize(context.resources.displayMetrics)
    }
}

class StyleEditor(
    private val screen: Screen,
    private val catalog: ReadingStyle,
    private val previous: StyleValues,
    private val previousPaged: Boolean,
    private val applyStyle: (StyleValues, Boolean) -> Unit
) {
    private var draft = previous
    private var custom = catalog.restore(custom = true)
    private var effect = PageEffect.load(screen.prefs)
    private var taps = PageTaps.load(screen)
    private var single = screen.prefs.getBoolean("singlePage", false)
    private val groups = listOf("文字", "段落", "組版", "操作")
    private var group = groups.first()
    private val form = screen.stack(LinearLayout.VERTICAL)
    private val scroll = ScrollView(screen)
    private lateinit var presets: LinearLayout

    fun show() = with(screen) {
        val dialog = Dialog(screen)
        val sheet = stack(LinearLayout.VERTICAL)
        sheet.background = pill(PAPER, 20)
        sheet.setPadding(0, 8.dp, 0, 10.dp)
        form.setPadding(18.dp, 0, 18.dp, 0)
        fun button(text: String, action: () -> Unit) = label(text, 15, ACCENT, true).apply {
            gravity = Gravity.CENTER
            setOnClickListener { action() }
        }
        var paged = previousPaged
        val navigation = choices(listOf("ページ送り", "連続スクロール"), if (paged) 0 else 1) { paged = it == 0 }
        val header = stack()
        header.put(button("キャンセル") { dialog.dismiss() }, 0, 48.dp, 1f)
        header.put(label("表示設定", 18, bold = true), WRAP_CONTENT)
        header.put(button("適用") {
            prefs.edit().putString("pageEffect", effect.name).putBoolean("singlePage", single).apply()
            taps.save(screen)
            applyStyle(draft, paged)
            dialog.dismiss()
        }, 0, 48.dp, 1f)
        sheet.put(header)
        presets = choices(catalog.presets.map { it.first } + "カスタム", 0) { index ->
            draft = catalog.applying(catalog.presets.getOrNull(index)?.second ?: custom, draft)
            rebuild()
        }
        sheet.put(navigation, MATCH_PARENT, 38.dp)
        sheet.put(presets, MATCH_PARENT, 38.dp)
        (presets.layoutParams as LinearLayout.LayoutParams).topMargin = 12.dp
        val categories = choices(groups, 0) { index ->
            group = groups[index]
            rebuild()
        }
        sheet.put(categories, MATCH_PARENT, 38.dp)
        (categories.layoutParams as LinearLayout.LayoutParams).topMargin = 12.dp
        scroll.addView(form)
        sheet.put(scroll, MATCH_PARENT, 0, 1f)
        fun reset(style: StyleValues, turnPages: Boolean) {
            paged = turnPages
            selectChoice(navigation, if (paged) 0 else 1)
            draft = style
            rebuild()
        }
        val resets = stack()
        resets.put(button("前回の設定に戻す") {
            effect = PageEffect.load(prefs)
            taps = PageTaps.load(screen)
            single = prefs.getBoolean("singlePage", false)
            reset(previous, previousPaged)
        }, 0, 48.dp, 1f)
        resets.put(button("初期値に戻す") {
            effect = PageEffect.SLIDE
            taps = PageTaps()
            single = false
            reset(catalog.presets.first().second, true)
        }, 0, 48.dp, 1f)
        sheet.put(resets)
        for (item in listOf(header, navigation, presets, categories, resets)) {
            val params = item.layoutParams as LinearLayout.LayoutParams
            params.leftMargin = 18.dp
            params.rightMargin = 18.dp
        }
        rebuild()
        dialog.setContentView(sheet)
        dialog.window?.setBackgroundDrawable(ColorDrawable(Color.TRANSPARENT))
        dialog.show()
        val height = minOf((root.height * 0.91f).toInt(), 770.dp)
        dialog.window?.setLayout(minOf(root.width - 24.dp, 530.dp), height)
    }

    private fun markPreset() {
        val preset = catalog.presetIndex(draft)
        screen.selectChoice(presets, if (preset < 0) catalog.presets.size else preset)
        if (preset < 0) custom = draft
    }

    private fun rebuild() = with(screen) {
        markPreset()
        form.removeAllViews()
        scroll.scrollTo(0, 0)
        if (group == "操作") {
            form.put(label("ページめくり", 16, bold = true).apply { setPadding(0, 16.dp, 0, 6.dp) })
            form.put(choices(PageEffect.entries.map { it.title }, effect.ordinal) {
                effect = PageEffect.entries[it]
            }, MATCH_PARENT, 42.dp)
            form.put(label("スライダー移動時は「なし」以外で紙がめくれます。", 14), MATCH_PARENT, 36.dp)
            form.put(label("大きな横長の画面", 16, bold = true).apply { setPadding(0, 16.dp, 0, 6.dp) })
            form.put(choices(listOf("見開き", "単ページ"), if (single) 1 else 0) { single = it == 1 }, MATCH_PARENT, 42.dp)
            form.put(label("ページ送りで使います。画面が狭いときは自動で単ページになります。", 14).apply { setPadding(0, 8.dp, 0, 0) })
            form.put(label("次のページに進むタップ位置", 16, bold = true).apply { setPadding(0, 20.dp, 0, 6.dp) })
            fun side(name: String, right: Boolean, change: (Boolean) -> Unit) {
                form.put(label(name, 15).apply { setPadding(0, 14.dp, 0, 6.dp) })
                form.put(choices(listOf("左側", "右側"), if (right) 1 else 0) { change(it == 1) }, MATCH_PARENT, 42.dp)
            }
            side("縦書き", taps.verticalRight) { taps = taps.copy(verticalRight = it) }
            side("横書き", taps.horizontalRight) { taps = taps.copy(horizontalRight = it) }
            form.put(label("中央をタップすると移動スライダーを表示します。スワイプで進む方向は、縦書きでは左から右、横書きでは右から左です。", 14).apply { setPadding(0, 16.dp, 0, 0) })
        }
        for (field in catalog.fields.filter { it.group == group }) {
            val index = field.choices.indexOf(draft[field.id])
            val title = label(field.title, 15, bold = true)
            title.setPadding(0, 16.dp, 0, 7.dp)
            form.put(title)
            fun select(value: Int) {
                draft = draft + (field.id to field.choices[value])
                markPreset()
            }
            if (field.id == "font-size") {
                val slider = SeekBar(screen)
                slider.contentDescription = field.title
                slider.max = field.choices.lastIndex
                slider.progress = index
                val value = label(getString(R.string.text_size, field.choices[index]), 16, ACCENT, true)
                slider.setOnSeekBarChangeListener(object : SeekBar.OnSeekBarChangeListener {
                    override fun onStartTrackingTouch(bar: SeekBar) {}
                    override fun onStopTrackingTouch(bar: SeekBar) {}
                    override fun onProgressChanged(bar: SeekBar, at: Int, user: Boolean) {
                        if (user) {
                            value.text = getString(R.string.text_size, field.choices[at])
                            select(at)
                        }
                    }
                })
                val row = stack()
                row.put(slider, 0, 42.dp, 1f)
                row.put(value, 54.dp)
                form.put(row)
            } else {
                form.put(choices(field.labels, index, ::select), MATCH_PARENT, 38.dp)
            }
        }
    }
}

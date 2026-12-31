package dev.kumi.sample

import android.app.AlertDialog
import android.content.Context
import android.content.Intent
import dev.kumi.reader.PageTaps
import android.content.res.ColorStateList
import android.graphics.Color
import android.graphics.drawable.GradientDrawable
import android.graphics.drawable.StateListDrawable
import android.view.Gravity
import android.view.View
import android.widget.Button
import android.widget.LinearLayout
import android.widget.RadioButton
import android.widget.RadioGroup
import android.widget.ScrollView
import android.widget.SeekBar
import android.widget.TextView
import org.json.JSONArray
import org.json.JSONObject
import kotlin.math.roundToInt

internal class ReaderCatalog(context: Context) {
    data class Field(val id: String, val title: String, val group: String, val choices: List<String>,
                     val labels: List<String>, val initial: String)
    data class Preset(val name: String, val options: ReaderOptions)
    private val json = context.assets.open("reader-settings.json").bufferedReader().use { JSONObject(it.readText()) }
    private fun JSONArray.strings() = List(length()) { getString(it) }
    val fields = json.getJSONArray("fields").let { array ->
        List(array.length()) { index ->
            val field = array.getJSONObject(index)
            val choices = field.getJSONArray("choices").strings()
            Field(field.getString("id"), field.getString("title"), field.optString("group"), choices,
                field.optJSONArray("labels")?.strings() ?: choices, field.optString("initial", choices.first()))
        }
    }
    val presets = json.getJSONArray("presets").let { array ->
        List(array.length()) { index ->
            val preset = array.getJSONObject(index)
            Preset(preset.getString("name"), options(preset.getJSONObject("values")))
        }
    }

    // 設定項目の追加や削除があっても、現在の選択肢に合う値だけを引き継ぐ。
    fun options(saved: JSONObject = JSONObject()) = ReaderOptions(fields.associate { field ->
        val value = saved.optString(field.id)
        field.id to if (value in field.choices) value else field.initial
    })

    fun decode(raw: String?) = options(raw?.let { runCatching { JSONObject(it) }.getOrNull() } ?: JSONObject())
    fun presetIndex(options: ReaderOptions) = presets.indexOfFirst { it.options.typography == options.typography }
        .takeIf { it >= 0 } ?: presets.size
}

internal data class ReaderOptions(val values: Map<String, String>) {
    val vertical = values.getValue("writing-mode") == "vertical-rl"
    val count = values.getValue("copies").toInt()
    val speed = values.getValue("speed").toInt()
    val panes = values.getValue("panes").toInt()
    val typography = values - listOf("panes", "copies", "speed")
    val layout = values - "speed"
    private fun number(id: String) = values.getValue(id).toFloat()

    // ルビと本文が指定の行送りに収まらないときはコアと同じ幅に広げる。
    private val spacing = maxOf(number("line-height"),
        1f + number("--kumi-ruby-scale") + number("--kumi-ruby-gap") + 1f / 16f)
    val pitch = number("font-size") * spacing

    fun source(story: String): String {
        val css = typography.toMutableMap()
        css.remove("paragraphRows")
        css["--kumi-paragraph-spacing"] = (number("paragraphRows") * spacing).toString()
        css["line-height"] = spacing.toString()
        val style = css.entries.joinToString(";") { "${it.key}:${it.value}" }
        return story.replace("<body>", "<body style='$style'>")
    }
}

internal class ReaderPreferences(context: Context, private val catalog: ReaderCatalog, name: String = "reader.settings.v1") {
    private val prefs = context.getSharedPreferences(name, Context.MODE_PRIVATE)
    fun restore(custom: Boolean = false) =
        catalog.decode(prefs.getString(if (custom) "custom" else "current", null))

    fun save(options: ReaderOptions) {
        val encoded = JSONObject(options.values).toString()
        val edit = prefs.edit().putString("current", encoded)
        if (catalog.presetIndex(options) == catalog.presets.size) edit.putString("custom", encoded)
        edit.apply()
    }
}

internal class ReaderSettings(
    private val context: Context,
    private val catalog: ReaderCatalog,
    private val preferences: ReaderPreferences,
    private var draft: ReaderOptions,
) {
    private var taps = PageTaps.load(context)
    private var custom = preferences.restore(custom = true)
    private val form = LinearLayout(context).apply { orientation = LinearLayout.VERTICAL }
    private val accent = Color.rgb(0, 100, 88)
    private val refreshers = mutableListOf<() -> Unit>()
    private lateinit var preset: RadioGroup
    private fun dp(n: Int) = (n * context.resources.displayMetrics.density).roundToInt()
    private fun label(title: String, heading: Boolean = false) = TextView(context).apply {
        text = title
        setPadding(0, dp(if (heading) 20 else 12), 0, dp(5))
        if (heading) {
            textSize = 17f
            setTextColor(accent)
            if (android.os.Build.VERSION.SDK_INT >= 28) isAccessibilityHeading = true
        }
        form.addView(this)
    }

    private fun segments(title: String, labels: List<String>, select: (Int) -> Unit): RadioGroup {
        val group = RadioGroup(context).apply { orientation = RadioGroup.HORIZONTAL }
        val checked = intArrayOf(android.R.attr.state_checked)
        val normal = intArrayOf()
        for ((index, name) in labels.withIndex()) {
            val item = RadioButton(context).apply {
                id = View.generateViewId()
                buttonDrawable = null
                text = name
                contentDescription = "$title、$name"
                gravity = Gravity.CENTER
                textSize = 13f
                setPadding(dp(1), 0, dp(1), 0)
                setTextColor(ColorStateList(arrayOf(checked, normal), intArrayOf(Color.WHITE, Color.DKGRAY)))
                background = StateListDrawable().apply {
                    fun tile(color: Int) = GradientDrawable().apply {
                        cornerRadius = dp(8).toFloat()
                        setColor(color)
                    }
                    addState(checked, tile(accent))
                    addState(normal, tile(Color.rgb(235, 241, 240)))
                }
                setOnClickListener { select(index) }
            }
            group.addView(item, RadioGroup.LayoutParams(0, dp(46), 1f).apply { marginEnd = dp(2) })
        }
        form.addView(group)
        return group
    }

    private fun RadioGroup.choose(index: Int) = check(getChildAt(index).id)
    private fun update(options: ReaderOptions) {
        draft = options
        preset.choose(catalog.presetIndex(draft))
        refreshers.forEach { it() }
    }

    fun show(apply: (ReaderOptions) -> Unit) {
        form.setPadding(dp(16), dp(12), dp(16), dp(20))
        preset = segments("プリセット", catalog.presets.map { it.name } + "カスタム") { index ->
            if (catalog.presetIndex(draft) == catalog.presets.size) custom = draft
            val style = catalog.presets.getOrNull(index)?.options ?: custom
            update(ReaderOptions(draft.values + style.typography))
        }
        val actions = LinearLayout(context)
        fun action(title: String, change: () -> Unit) {
            actions.addView(Button(context, null, android.R.attr.borderlessButtonStyle).apply {
                text = title
                textSize = 13f
                setTextColor(accent)
                setPadding(0, 0, 0, 0)
                setOnClickListener { change() }
            }, LinearLayout.LayoutParams(0, dp(44), 1f))
        }
        action("前回の設定に戻す") { taps = PageTaps.load(context); update(preferences.restore()) }
        action("初期値に戻す") { taps = PageTaps(); update(catalog.options()) }
        form.addView(actions)
        // 性能計測用のビルドには見本の画面を含めない。
        if (BuildConfig.FLAVOR == "standard") form.addView(Button(context, null, android.R.attr.borderlessButtonStyle).apply {
            text = "組版見本を見る"
            setTextColor(accent)
            setOnClickListener {
                context.startActivity(Intent().setClassName(context, "dev.kumi.sample.TypographyGalleryActivity"))
            }
        })
        for (field in catalog.fields) {
            if (field.group.isNotEmpty()) label(field.group, true)
            val title = field.title + if (field.id == "speed") "（dp/秒）" else ""
            val caption = label(title)
            fun value() = draft.values.getValue(field.id)
            fun change(index: Int) {
                draft = ReaderOptions(draft.values + (field.id to field.choices[index]))
                preset.choose(catalog.presetIndex(draft))
            }
            if (field.id == "font-size") {
                val slider = SeekBar(context).apply {
                    max = field.choices.lastIndex
                    contentDescription = title
                    setOnSeekBarChangeListener(object : SeekBar.OnSeekBarChangeListener {
                        override fun onStartTrackingTouch(bar: SeekBar) = Unit
                        override fun onStopTrackingTouch(bar: SeekBar) = Unit
                        override fun onProgressChanged(bar: SeekBar, progress: Int, fromUser: Boolean) {
                            if (fromUser) change(progress)
                            caption.text = "$title　${value()} dp"
                        }
                    })
                }
                form.addView(slider, LinearLayout.LayoutParams(-1, dp(44)))
                refreshers.add {
                    slider.progress = field.choices.indexOf(value())
                    caption.text = "$title　${value()} dp"
                }
            } else {
                val group = segments(title, field.labels, ::change)
                refreshers.add { group.choose(field.choices.indexOf(value())) }
            }
            if (field.id == "panes") {
                label("次のページに進むタップ位置", true)
                val sides = listOf("左側", "右側")
                label("縦書き")
                val v = segments("縦書きの次ページ", sides) { taps = taps.copy(verticalRight = it == 1) }
                label("横書き")
                val h = segments("横書きの次ページ", sides) { taps = taps.copy(horizontalRight = it == 1) }
                refreshers.add {
                    v.choose(if (taps.verticalRight) 1 else 0)
                    h.choose(if (taps.horizontalRight) 1 else 0)
                }
                label("中央タップで移動スライダーを表示します。スワイプで進む方向は縦書きでは左から右、横書きでは右から左です。")
            }
        }
        label("適用すると次回も同じ設定で開きます。書体によっては最も近い太さを使います。ルビが大きいときは行送りを自動で広げます。")
        update(draft)
        AlertDialog.Builder(context)
            .setTitle("開発者メニュー")
            .setView(ScrollView(context).apply { addView(form) })
            .setNegativeButton("キャンセル", null)
            .setPositiveButton("適用") { _, _ -> taps.save(context); apply(draft) }
            .show()
    }
}

package dev.kumi.sample

import android.content.ClipData
import android.content.ClipboardManager
import android.content.Context
import android.graphics.Color
import android.os.Build
import android.os.Bundle
import android.os.Debug
import android.os.Handler
import android.os.Looper
import android.view.Choreographer
import android.view.FrameMetrics
import android.view.Gravity
import android.view.View
import android.view.Window
import android.widget.Button
import android.widget.LinearLayout
import android.widget.TextView
import android.widget.SeekBar
import dev.kumi.reader.PageTaps
import android.widget.Toast
import java.util.Locale
import kotlin.math.roundToInt

internal class ReaderTools(
    private val activity: KumiNativeDemoActivity,
    column: LinearLayout,
    vertical: Boolean,
    state: Bundle?,
    private val render: (ReaderOptions, Int) -> Unit,
) : Choreographer.FrameCallback {
    private val density = activity.resources.displayMetrics.density
    private val catalog = activity.surface.catalog
    private val preferences = ReaderPreferences(activity, catalog)
    private var options = state?.getString("readerOptions")?.let(catalog::decode) ?: preferences.restore().let {
        if (vertical) ReaderOptions(it.values + ("writing-mode" to "vertical-rl")) else it
    }
    private val reader = activity.surface
    private var running = false
    private var measuring = state?.getBoolean("measuring") ?: false
    private var fraction = 0.0
    private var previous = 0L
    private var elapsed = 0.0
    private var frames = 0
    private var missed = 0
    private var drawNs = 0L
    private var draws = 0
    private var stopMetrics: (() -> Unit)? = null
    private val stats = label(12f)
    private val position = label(11f)
    private val row = LinearLayout(activity).apply { gravity = Gravity.CENTER_VERTICAL }
    private val scrubber = LinearLayout(activity).apply { gravity = Gravity.CENTER_VERTICAL; visibility = View.GONE }
    private val preview = label(12f)
    private val slider = SeekBar(activity)
    private var tracking = false
    private val play = button("再生") { togglePlay() }
    private val meter = button("計測") {
        if (reader.selection != null) return@button reader.clearSelection()
        measuring = !measuring
        missed = 0
        refresh()
    }
    private val left = button("‹") { reader.step(if (options.vertical) 1 else -1) }
    private val right = button("›") { reader.step(if (options.vertical) -1 else 1) }
    private val back get() = if (options.vertical) right else left
    private val next get() = if (options.vertical) left else right

    init {
        val height = (48 * density).roundToInt()
        for (v in listOf(button("設定") { settings() }, left, position, right, play, meter)) {
            row.addView(v, LinearLayout.LayoutParams(0, height, if (v === position) 1.55f else 1f))
        }
        column.addView(stats, LinearLayout.LayoutParams(-1, (40 * density).roundToInt()))
        column.addView(row)
        scrubber.addView(preview, LinearLayout.LayoutParams(-2, height))
        scrubber.addView(slider, LinearLayout.LayoutParams(0, height, 1f))
        scrubber.addView(button("閉じる") { toggleSlider() }, LinearLayout.LayoutParams(-2, height))
        column.addView(scrubber)
        slider.contentDescription = "読書位置"
        slider.setOnSeekBarChangeListener(object : SeekBar.OnSeekBarChangeListener {
            override fun onStartTrackingTouch(bar: SeekBar) { tracking = true }
            override fun onStopTrackingTouch(bar: SeekBar) {
                tracking = false
                reader.jump(bar.progress)
            }
            override fun onProgressChanged(bar: SeekBar, value: Int, user: Boolean) {
                if (user && tracking) preview.text = reader.preview(value)
                else if (user) reader.jump(value)
            }
        })
        reader.onCenter = ::toggleSlider
        position.setOnClickListener { toggleSlider() }
        reader.onPosition = ::updatePosition
        reader.onSelect = {
            showSlider(false)
            running = false
            refresh()
        }
        render(options, state?.getInt("anchor") ?: 0)
    }

    private fun label(size: Float) = TextView(activity).apply {
        gravity = Gravity.CENTER
        textSize = size
        setTextColor(Color.DKGRAY)
    }

    private fun button(title: String, action: () -> Unit) =
        Button(activity, null, android.R.attr.borderlessButtonStyle).apply {
            text = title
            setTextColor(Color.rgb(0, 96, 86))
            textSize = 14f
            setPadding(0, 0, 0, 0)
            setOnClickListener { action() }
        }

    private fun showSlider(show: Boolean) {
        row.visibility = if (show) View.GONE else View.VISIBLE
        scrubber.visibility = if (show) View.VISIBLE else View.GONE
    }

    private fun toggleSlider() {
        if (reader.limit <= 0f) return
        running = false
        showSlider(scrubber.visibility != View.VISIBLE)
        refresh()
    }

    private fun updatePosition() {
        val label = reader.indicator
        if (position.text != label) position.text = label
        if (scrubber.visibility == View.VISIBLE && !tracking) {
            if (reader.limit <= 0f) showSlider(false)
            slider.scaleX = if (reader.vertical) -1f else 1f
            slider.max = reader.lastStop.coerceAtLeast(1)
            slider.progress = reader.currentStop
            preview.text = label
        }
        val show = if (reader.limit > 0 || reader.paged) View.VISIBLE else View.GONE
        back.visibility = show
        next.visibility = show
        position.visibility = show
        back.isEnabled = reader.distance > 0
        next.isEnabled = reader.distance < reader.limit
        back.alpha = if (back.isEnabled) 1f else 0.35f
        next.alpha = if (next.isEnabled) 1f else 0.35f
    }

    private fun settings() {
        running = false
        refresh()
        ReaderSettings(activity, catalog, preferences, options).show { updated ->
            reader.taps = PageTaps.load(activity)
            val changed = updated.layout != options.layout
            val anchor = if (updated.count == options.count) reader.anchor else 0
            options = updated
            if (changed) render(options, anchor)
            preferences.save(updated)
            refresh()
        }
    }

    fun save(state: Bundle) {
        state.putString("readerOptions", org.json.JSONObject(options.values).toString())
        state.putInt("anchor", reader.anchor)
        state.putBoolean("measuring", measuring)
    }

    fun resume() = refresh()

    fun pause() {
        running = false
        Choreographer.getInstance().removeFrameCallback(this)
        stopMetrics?.invoke()
        stopMetrics = null
    }

    private fun togglePlay() {
        reader.selection?.let { range ->
            val clipboard = activity.getSystemService(Context.CLIPBOARD_SERVICE) as ClipboardManager
            clipboard.setPrimaryClip(ClipData.newPlainText("本文", reader.book?.text(range)))
            reader.clearSelection()
            return
        }
        if (!running && reader.distance >= reader.limit) {
            if (reader.limit == 0f) {
                Toast.makeText(activity, "全文が表示されています。設定で文章量を増やせます", Toast.LENGTH_SHORT).show()
                return
            }
            reader.seek(0f)
        }
        running = !running
        refresh()
    }

    private fun refresh() {
        fraction = 0.0
        val selected = reader.selection != null
        play.text = if (selected) "コピー" else if (running) "停止" else "再生"
        meter.text = if (selected) "解除" else if (measuring) "隠す" else "計測"
        back.contentDescription = "前へ"
        next.contentDescription = "次へ"
        updatePosition()
        stats.visibility = if (measuring) View.VISIBLE else View.GONE
        stats.text = "計測中…"
        previous = 0
        elapsed = 0.0
        frames = 0
        drawNs = 0
        draws = 0
        val clock = Choreographer.getInstance()
        clock.removeFrameCallback(this)
        if (running || measuring) clock.postFrameCallback(this)
        stopMetrics?.invoke()
        stopMetrics = null
        if (measuring && Build.VERSION.SDK_INT >= 24) {
            val listener = Window.OnFrameMetricsAvailableListener { _, metrics, _ ->
                val duration = metrics.getMetric(FrameMetrics.DRAW_DURATION)
                if (duration >= 0) {
                    drawNs += duration
                    draws++
                }
            }
            activity.window.addOnFrameMetricsAvailableListener(listener, Handler(Looper.getMainLooper()))
            stopMetrics = { activity.window.removeOnFrameMetricsAvailableListener(listener) }
        }
    }

    override fun doFrame(frameTimeNanos: Long) {
        val dt = (frameTimeNanos - previous) / 1e9
        val ready = previous != 0L
        previous = frameTimeNanos
        if (ready && dt > 0) {
            if (running && !reader.moving) {
                if (reader.distance >= reader.limit) {
                    running = false
                    refresh()
                    return
                }
                fraction += options.speed * dt.coerceAtMost(0.1)
                if (reader.paged) {
                    if (fraction >= reader.width / density) {
                        reader.step(1)
                        fraction = 0.0
                    }
                } else {
                    val delta = (fraction * density).toInt() / density
                    fraction -= delta
                    reader.seek(reader.distance + delta)
                }
            }
            if (measuring) record(dt)
        }
        Choreographer.getInstance().postFrameCallback(this)
    }

    private fun record(dt: Double) {
        elapsed += dt
        frames++
        val rate = stats.display?.refreshRate ?: 0f
        if (rate > 0) missed += ((dt * rate).roundToInt() - 1).coerceAtLeast(0)
        if (elapsed < 0.5) return
        val draw = if (draws > 0) String.format(Locale.ROOT, "%.2f ms", drawNs / 1e6 / draws) else "—"
        stats.text = String.format(Locale.ROOT,
            "%.1f FPS  ·  %.1f ms  ·  遅延推定 %d\n描画 %s  ·  メモリ %d MiB",
            frames / elapsed, elapsed * 1000 / frames, missed, draw, Debug.getPss() / 1024)
        elapsed = 0.0
        frames = 0
        drawNs = 0
        draws = 0
    }
}

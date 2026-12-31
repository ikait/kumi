package dev.kumi

import android.content.Context
import android.content.res.Configuration
import android.util.AttributeSet
import android.widget.FrameLayout
import dev.kumi.sample.KumiNativeRendererSample
import dev.kumi.sample.KumiNativeTextView

/** 縦書きでは高さ、横書きでは幅を親から指定する。 */
class KumiLabel @JvmOverloads constructor(context: Context, attrs: AttributeSet? = null) :
    FrameLayout(context, attrs) {
    val renderer = KumiNativeTextView(context)
    private var vertical = false
    private var appliedStyle = KumiTextStyle()
    private var source = ""
    private var format = KumiNativeRendererSample.SOURCE_FORMAT_PLAIN_TEXT
    var text: String
        get() = source
        set(value) = setSource(value, KumiNativeRendererSample.SOURCE_FORMAT_PLAIN_TEXT)
    var style = KumiTextStyle()
        set(value) { if (field != value) { field = value; refresh() } }
    var maxLines = 0
        set(value) { if (field != value) { field = value; refresh() } }
    var truncatesTail = true
        set(value) { if (field != value) { field = value; refresh() } }

    init { addView(renderer) }

    fun setXhtml(value: String) = setSource(value, KumiNativeRendererSample.SOURCE_FORMAT_XHTML)

    private fun setSource(value: String, kind: Int) {
        if (source == value && format == kind) return
        source = value
        format = kind
        refresh()
    }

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
        if (style.resolvingSystemTextSize(resources.displayMetrics) != appliedStyle) refresh()
    }

    private fun refresh() {
        val style = style.resolvingSystemTextSize(resources.displayMetrics)
        appliedStyle = style
        val (value, kind) = style.input(source, format, maxLines, truncatesTail)
        vertical = style.writingMode == KumiTextStyle.Direction.VERTICAL_RL
        if (style.writingMode == null && source.isNotEmpty() &&
            (format == KumiNativeRendererSample.SOURCE_FORMAT_XHTML || style.styleSheet != null)) {
            val (query, queryKind) = style.input(source, format, probe = true)
            val probe = KumiNativeRendererSample()
            val handle = probe.layoutSource(query.toByteArray(), queryKind, 128f, 128f,
                KumiNativeRendererSample.AndroidPaintHostShaper(resources.displayMetrics.density))
            if (handle != 0L) {
                try {
                    probe.visitSelectionRuns(handle, 0f, 0f, 128f, 128f) { _, _, _, _, _, _, _, mode ->
                        vertical = mode
                    }
                } finally {
                    probe.freeLayout(handle)
                }
            }
        }
        renderer.setSource(value, kind)
        requestLayout()
    }

    override fun onMeasure(widthMeasureSpec: Int, heightMeasureSpec: Int) {
        val dx = paddingLeft + paddingRight
        val dy = paddingTop + paddingBottom
        val w = (MeasureSpec.getSize(widthMeasureSpec) - dx).coerceAtLeast(0)
        val h = (MeasureSpec.getSize(heightMeasureSpec) - dy).coerceAtLeast(0)
        val inline = if (vertical) h else w
        val extent = if (inline == 0 || source.isEmpty()) 0 else {
            // 段組は一段の送りを決めるため両辺が必要。制約がない辺は行長と同じ寸法で測る。
            renderer.relayoutForViewport(if (w > 0) w else inline, if (h > 0) h else inline)
            if (renderer.layoutHandleIsEmpty) 0 else if (vertical) renderer.contentWidthPx() else renderer.intrinsicHeightPx()
        }
        val width = resolveSize((if (vertical) extent else w) + dx, widthMeasureSpec)
        val height = resolveSize((if (vertical) h else extent) + dy, heightMeasureSpec)
        val innerWidth = (width - dx).coerceAtLeast(0)
        val innerHeight = (height - dy).coerceAtLeast(0)
        if (innerWidth > 0 && innerHeight > 0) renderer.relayoutForViewport(innerWidth, innerHeight)
        renderer.measure(MeasureSpec.makeMeasureSpec(innerWidth, MeasureSpec.EXACTLY),
            MeasureSpec.makeMeasureSpec(innerHeight, MeasureSpec.EXACTLY))
        setMeasuredDimension(width, height)
    }
}

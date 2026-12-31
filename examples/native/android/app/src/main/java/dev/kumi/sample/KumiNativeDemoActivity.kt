package dev.kumi.sample

import android.app.Activity
import android.graphics.Bitmap
import android.graphics.Canvas
import android.graphics.Color
import android.graphics.Paint
import android.os.Build
import android.os.Bundle
import android.view.WindowInsets
import android.view.WindowInsetsController
import android.widget.FrameLayout
import android.widget.LinearLayout
import android.widget.HorizontalScrollView
import kotlin.math.roundToInt
import dev.kumi.KumiNativeRenderer
import dev.kumi.KumiNativeScrollView
import dev.kumi.KumiNativeTextView

class KumiNativeDemoActivity : Activity() {
    lateinit var scrollView: KumiNativeScrollView
        private set
    private val demoImage by lazy { createDemoImage() }

    override fun onCreate(savedInstanceState: Bundle?) {
        super.onCreate(savedInstanceState)
        scrollView = KumiNativeScrollView(this)
        scrollView.textView.imageProvider = KumiNativeTextView.ImageProvider { demoImage }
        if (intent.getBooleanExtra(GOLDEN_CAPTURE_EXTRA, false)) {
            setContentView(scrollView)
            return
        }
        if (BuildConfig.FLAVOR == "profile" && intent.hasExtra(PROFILE_EXTRA)) {
            setContentView(scrollView)
            KumiNativeProfileLaunch.start(this, scrollView)
            scrollView.post {
                KumiNativeProfileLaunch.layout(this) {
                    scrollView.setXhtml(KumiNativeRenderer.longXhtmlFixture(repetitions = 64))
                }
            }
            return
        }

        actionBar?.hide()
        val page = FrameLayout(this)
        page.setBackgroundColor(Color.WHITE)
        val margin = (24 * resources.displayMetrics.density).roundToInt()
        val fixture = intent.getBooleanExtra(SAMPLE_FIXTURE_EXTRA, false)
        val sideInset = if (fixture) margin else 0
        page.setPadding(sideInset, margin, sideInset, margin)
        if (Build.VERSION.SDK_INT >= Build.VERSION_CODES.R) {
            window.setDecorFitsSystemWindows(false)
            window.insetsController?.setSystemBarsAppearance(
                WindowInsetsController.APPEARANCE_LIGHT_STATUS_BARS,
                WindowInsetsController.APPEARANCE_LIGHT_STATUS_BARS,
            )
            page.setOnApplyWindowInsetsListener { view, insets ->
                val bars = insets.getInsets(WindowInsets.Type.systemBars() or WindowInsets.Type.displayCutout())
                view.setPadding(sideInset + bars.left, margin + bars.top, sideInset + bars.right, margin + bars.bottom)
                insets
            }
        }
        val column = LinearLayout(this).apply { orientation = LinearLayout.VERTICAL }
        page.addView(column)
        reader = FrameLayout(this)
        column.addView(reader, LinearLayout.LayoutParams(-1, 0, 1f).apply {
            if (!fixture) bottomMargin = margin / 2
        })
        val vertical = intent.getBooleanExtra(VERTICAL_DEMO_EXTRA, false)
        if (fixture) {
            showText(vertical, if (vertical) KumiNativeRenderer.verticalXhtmlFixture
                else KumiNativeRenderer.longXhtmlFixture(repetitions = 64))
        } else {
            surface = ReaderSurface(this, margin)
            reader.addView(surface)
            val controls = LinearLayout(this).apply {
                orientation = LinearLayout.VERTICAL
                setPadding(margin, 0, margin, 0)
            }
            column.addView(controls, LinearLayout.LayoutParams(-1, -2))
            tools = ReaderTools(this, controls, vertical, savedInstanceState) { options, anchor ->
                val file = if (options.count == 1) "novel.xhtml" else "chapter.xhtml"
                val text = assets.open(file).bufferedReader().use { it.readText() }
                surface.configure(options.source(text), options, anchor)
            }
        }
        setContentView(page)
    }

    private lateinit var reader: FrameLayout
    private var tools: ReaderTools? = null
    internal lateinit var surface: ReaderSurface
        private set

    private fun showText(vertical: Boolean, text: String) {
        reader.addView(if (vertical) verticalReader() else scrollView)
        if (vertical) scrollView.textView.setXhtml(text)
        else scrollView.post { scrollView.setXhtml(text) }
    }

    override fun onSaveInstanceState(outState: Bundle) {
        tools?.save(outState)
        super.onSaveInstanceState(outState)
    }

    override fun onResume() {
        super.onResume()
        tools?.resume()
    }

    private fun verticalReader() = object : HorizontalScrollView(this) {
        private var resetToStart = true

        init {
            addView(scrollView)
        }

        private var viewportWidth = 0
        private var viewportHeight = 0
        private var contentWidth = 0

        override fun onMeasure(widthMeasureSpec: Int, heightMeasureSpec: Int) {
            super.onMeasure(widthMeasureSpec, heightMeasureSpec)
            val w = measuredWidth
            val h = measuredHeight
            if (w <= 0 || h <= 0) return
            if (w != viewportWidth || h != viewportHeight) {
                // 高さで列数が決まり、描画面の左に負の座標で続く分だけ横スクロールが必要になる。
                val text = scrollView.textView
                text.relayoutForViewport(w, h)
                contentWidth = w + text.leftOverflowPx()
                viewportWidth = w
                viewportHeight = h
                resetToStart = true
            }
            scrollView.measure(
                MeasureSpec.makeMeasureSpec(contentWidth, MeasureSpec.EXACTLY),
                MeasureSpec.makeMeasureSpec(h, MeasureSpec.EXACTLY),
            )
        }

        override fun onLayout(changed: Boolean, l: Int, t: Int, r: Int, b: Int) {
            super.onLayout(changed, l, t, r, b)
            if (resetToStart) {
                scrollTo(scrollView.width - width, 0)
                resetToStart = false
            }
        }

        override fun onScrollChanged(l: Int, t: Int, oldl: Int, oldt: Int) {
            super.onScrollChanged(l, t, oldl, oldt)
            scrollView.textView.onViewportChanged(l, 0, l + width, height)
            scrollView.textView.invalidate()
        }
    }

    override fun onPause() {
        tools?.pause()
        KumiNativeProfileLaunch.interrupt(this)
        super.onPause()
    }

    override fun onDestroy() {
        KumiNativeProfileLaunch.stop(this)
        super.onDestroy()
    }

    private fun createDemoImage(): Bitmap {
        val bitmap = Bitmap.createBitmap(48, 48, Bitmap.Config.ARGB_8888)
        val canvas = Canvas(bitmap)
        canvas.drawColor(Color.rgb(19, 121, 107))
        val paint = Paint(Paint.ANTI_ALIAS_FLAG).apply {
            color = Color.WHITE
        }
        canvas.drawCircle(24f, 24f, 10f, paint)
        return bitmap
    }

    companion object {
        const val PROFILE_EXTRA = "dev.kumi.sample.PROFILE"
        const val SAMPLE_FIXTURE_EXTRA = "dev.kumi.sample.SAMPLE_FIXTURE"
        const val VERTICAL_DEMO_EXTRA = "dev.kumi.sample.VERTICAL_DEMO"
        const val GOLDEN_CAPTURE_EXTRA = "dev.kumi.sample.GOLDEN_CAPTURE"
    }
}

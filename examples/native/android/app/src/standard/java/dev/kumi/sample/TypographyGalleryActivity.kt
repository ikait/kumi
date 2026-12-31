package dev.kumi.sample

import android.app.Activity
import android.content.res.AssetManager
import android.graphics.BitmapFactory
import android.graphics.Color
import android.os.Build
import android.os.Bundle
import android.view.Gravity
import android.view.View
import android.view.WindowInsets
import android.widget.AdapterView
import android.widget.ArrayAdapter
import android.widget.FrameLayout
import android.widget.LinearLayout
import android.widget.RadioButton
import android.widget.RadioGroup
import android.widget.Spinner
import android.widget.TextView
import dev.kumi.KumiTextStyle
import dev.kumi.KumiTextView
import org.json.JSONArray
import kotlin.math.roundToInt
import dev.kumi.KumiNativeTextView

/** 両 OS で共有する組版見本。gallery.json に一行加え、同じ名前の XHTML を置くと一覧に増える。 */
internal class GallerySample(
    val id: String,
    val title: String,
    /** 画面に出ているかを自動テストで確かめる文字列。画像は代替テキストで指定する。 */
    val expect: List<String>,
) {
    fun source(assets: AssetManager) = assets.open("gallery/$id.xhtml").bufferedReader().use { it.readText() }

    /** 描画側から渡されるのは文書内の出現順の番号だけなので、img の src を同じ順に並べておく。 */
    fun images(assets: AssetManager, source: String) = IMAGE.findAll(source).map { match ->
        assets.open("gallery/${match.groupValues[1]}").use(BitmapFactory::decodeStream)
    }.toList()

    companion object {
        private val IMAGE = Regex("""<img\b[^>]*?\bsrc="([^"]+)"""")

        fun load(assets: AssetManager): List<GallerySample> {
            val list = JSONArray(assets.open("gallery/gallery.json").bufferedReader().use { it.readText() })
            return List(list.length()) { index ->
                val item = list.getJSONObject(index)
                val expect = item.getJSONArray("expect")
                GallerySample(item.getString("id"), item.getString("title"),
                    List(expect.length()) { expect.getString(it) })
            }
        }
    }
}

/**
 * 読書画面は同じ行送りの行へ描画命令を集め直すため、段組や表の座標を保てない。
 * ここでは組版結果の座標のまま描く SDK の表示部品を使う。
 */
class TypographyGalleryActivity : Activity() {
    internal val samples by lazy { GallerySample.load(assets) }
    internal lateinit var body: KumiTextView
        private set
    internal var failure: Throwable? = null
        private set
    private lateinit var message: TextView
    private lateinit var picker: Spinner
    private lateinit var directions: RadioGroup
    private var index = 0
    private var vertical = false

    override fun onCreate(savedInstanceState: Bundle?) {
        super.onCreate(savedInstanceState)
        index = savedInstanceState?.getInt("index") ?: 0
        vertical = savedInstanceState?.getBoolean("vertical") ?: false
        val density = resources.displayMetrics.density
        fun dp(value: Int) = (value * density).roundToInt()

        picker = Spinner(this).apply {
            contentDescription = "見本"
            adapter = ArrayAdapter(this@TypographyGalleryActivity,
                android.R.layout.simple_spinner_dropdown_item, samples.map { it.title })
            setSelection(index)
            onItemSelectedListener = object : AdapterView.OnItemSelectedListener {
                override fun onItemSelected(parent: AdapterView<*>, view: View?, position: Int, id: Long) {
                    if (position != index) show(position, vertical)
                }
                override fun onNothingSelected(parent: AdapterView<*>) = Unit
            }
        }
        directions = RadioGroup(this).apply {
            orientation = RadioGroup.HORIZONTAL
            for ((title, value) in listOf("横書き" to false, "縦書き" to true)) {
                addView(RadioButton(context).apply {
                    id = View.generateViewId()
                    text = title
                    isChecked = value == vertical
                    setOnClickListener { show(index, value) }
                })
            }
        }
        val controls = LinearLayout(this).apply {
            gravity = Gravity.CENTER_VERTICAL
            addView(picker, LinearLayout.LayoutParams(0, dp(48), 1f))
            addView(directions)
        }
        body = KumiTextView(this).apply {
            // 紙面の寸法を組版に渡すので、配置で大きさが決まるたびに組み直す。
            addOnLayoutChangeListener { _, left, top, right, bottom, oldLeft, oldTop, oldRight, oldBottom ->
                if (right - left != oldRight - oldLeft || bottom - top != oldBottom - oldTop) {
                    post { show(index, vertical) }
                }
            }
        }
        message = TextView(this).apply {
            gravity = Gravity.CENTER
            setTextColor(Color.DKGRAY)
            visibility = View.GONE
        }
        val margin = dp(24)
        val page = LinearLayout(this).apply {
            orientation = LinearLayout.VERTICAL
            setBackgroundColor(Color.WHITE)
            setPadding(margin, dp(8), margin, margin)
            addView(controls)
            addView(FrameLayout(context).apply {
                addView(body)
                addView(message)
            }, LinearLayout.LayoutParams(-1, 0, 1f).apply { topMargin = dp(12) })
        }
        if (Build.VERSION.SDK_INT >= Build.VERSION_CODES.R) {
            window.setDecorFitsSystemWindows(false)
            page.setOnApplyWindowInsetsListener { view, insets ->
                val bars = insets.getInsets(WindowInsets.Type.systemBars() or WindowInsets.Type.displayCutout())
                view.setPadding(margin + bars.left, dp(8) + bars.top, margin + bars.right, margin + bars.bottom)
                insets
            }
        }
        setContentView(page)
    }

    override fun onSaveInstanceState(outState: Bundle) {
        outState.putInt("index", index)
        outState.putBoolean("vertical", vertical)
        super.onSaveInstanceState(outState)
    }

    internal fun show(position: Int, verticalText: Boolean) {
        index = position
        vertical = verticalText
        picker.setSelection(index)
        (directions.getChildAt(if (vertical) 1 else 0) as RadioButton).isChecked = true
        if (body.width == 0 || body.height == 0) return
        val density = resources.displayMetrics.density
        val width = body.width / density
        val height = body.height / density
        // 脚注を紙面の末尾に置く処理と改ページの指定は、紙面の寸法があるときだけ働く。
        val style = KumiTextStyle(
            writingMode = if (vertical) KumiTextStyle.Direction.VERTICAL_RL else KumiTextStyle.Direction.HORIZONTAL,
            pageExtent = if (vertical) width else height,
        )
        failure = try {
            val source = samples[index].source(assets)
            val images = samples[index].images(assets, source)
            // 表示部品の組版は配置中に走り、そこで失敗するとアプリが終了する。先に測って確かめる。
            style.measureXhtml(source, width, height, density)
            body.renderer.imageProvider = KumiNativeTextView.ImageProvider { images.getOrNull(it) }
            body.style = style
            body.setXhtml(source)
            null
        } catch (error: Exception) {
            message.text = "この大きさでは表示できません\n${error.message}"
            error
        }
        message.visibility = if (failure == null) View.GONE else View.VISIBLE
        body.visibility = if (failure == null) View.VISIBLE else View.INVISIBLE
    }
}

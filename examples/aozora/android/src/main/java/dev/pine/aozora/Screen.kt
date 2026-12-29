package dev.pine.aozora

import android.annotation.TargetApi
import android.app.Activity
import android.content.res.Configuration
import android.graphics.Typeface
import android.graphics.drawable.GradientDrawable
import android.os.Build
import android.os.Bundle
import android.view.Gravity
import android.view.View
import android.view.ViewGroup.LayoutParams.MATCH_PARENT
import android.view.ViewGroup.LayoutParams.WRAP_CONTENT
import android.view.WindowInsets
import android.view.WindowInsetsController
import android.widget.LinearLayout
import android.widget.TextView
import java.util.concurrent.Executors
import kotlin.math.roundToInt

abstract class Screen : Activity() {
    val dark get() = resources.configuration.uiMode and Configuration.UI_MODE_NIGHT_MASK == Configuration.UI_MODE_NIGHT_YES
    val PAPER get() = getColor(R.color.paper)
    val INK get() = getColor(R.color.ink)
    val ACCENT get() = getColor(R.color.accent)
    val SECONDARY get() = getColor(R.color.secondary)
    val MIST get() = getColor(R.color.mist)
    val work = Executors.newSingleThreadExecutor()
    val prefs by lazy { getSharedPreferences("library", MODE_PRIVATE) }
    val root by lazy { stack(LinearLayout.VERTICAL) }
    val Int.dp get() = (this * resources.displayMetrics.density).roundToInt()

    /** 本文や操作部と重ねない、システムの表示。 */
    @TargetApi(30)
    protected open fun safeAreaTypes() =
        WindowInsets.Type.systemBars() or WindowInsets.Type.displayCutout() or WindowInsets.Type.ime()

    override fun onCreate(state: Bundle?) {
        super.onCreate(state)
        root.setBackgroundColor(PAPER)
        setContentView(root)
        if (Build.VERSION.SDK_INT >= 35) {
            val light = WindowInsetsController.APPEARANCE_LIGHT_NAVIGATION_BARS or
                WindowInsetsController.APPEARANCE_LIGHT_STATUS_BARS
            window.insetsController?.setSystemBarsAppearance(if (dark) 0 else light, light)
            root.setOnApplyWindowInsetsListener { _, insets ->
                val safe = insets.getInsets(safeAreaTypes())
                applySafeArea(safe.left, safe.top, safe.right, safe.bottom)
                insets
            }
        }
    }

    protected open fun applySafeArea(left: Int, top: Int, right: Int, bottom: Int) {
        root.setPadding(left, top, right, bottom)
    }

    override fun onDestroy() {
        work.shutdownNow()
        super.onDestroy()
    }

    fun stack(axis: Int = LinearLayout.HORIZONTAL) = LinearLayout(this).apply {
        orientation = axis
        gravity = Gravity.CENTER_VERTICAL
    }

    fun label(value: String, size: Int, color: Int = INK, bold: Boolean = false) = TextView(this).apply {
        text = value
        textSize = size.toFloat()
        setTextColor(color)
        if (bold) setTypeface(typeface, Typeface.BOLD)
        gravity = Gravity.CENTER_VERTICAL
        includeFontPadding = false
    }

    fun LinearLayout.put(child: View, width: Int = MATCH_PARENT, height: Int = WRAP_CONTENT, weight: Float = 0f) {
        addView(child, LinearLayout.LayoutParams(width, height, weight))
    }

    fun pill(color: Int, radius: Int = 18) = GradientDrawable().apply {
        cornerRadius = radius.dp.toFloat()
        setColor(color)
    }

    fun choices(items: List<String>, selected: Int, change: (Int) -> Unit): LinearLayout {
        val group = stack()
        group.background = pill(MIST)
        items.forEachIndexed { index, title ->
            val item = label(title, 14, bold = true)
            item.gravity = Gravity.CENTER
            item.setOnClickListener { selectChoice(group, index); change(index) }
            group.put(item, 0, MATCH_PARENT, 1f)
        }
        selectChoice(group, selected)
        return group
    }

    fun selectChoice(group: LinearLayout, active: Int) {
        for (index in 0 until group.childCount) {
            val item = group.getChildAt(index) as TextView
            item.isSelected = active == index
            item.background = if (item.isSelected) pill(ACCENT) else null
            item.setTextColor(if (item.isSelected) PAPER else INK)
        }
    }
}

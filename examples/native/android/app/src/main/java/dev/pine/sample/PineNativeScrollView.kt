package dev.pine.sample

import android.content.Context
import android.util.AttributeSet
import android.view.ViewGroup
import android.view.accessibility.AccessibilityEvent
import android.widget.ScrollView

class PineNativeScrollView @JvmOverloads constructor(
    context: Context,
    attrs: AttributeSet? = null,
) : ScrollView(context, attrs) {
    internal fun interface AccessibilityEventDispatcher {
        fun send(source: PineNativeScrollView, event: AccessibilityEvent)
    }

    val textView = PineNativeTextView(context)
    private var lastAccessibilityScrollX = Int.MIN_VALUE
    private var lastAccessibilityScrollY = Int.MIN_VALUE

    internal var accessibilityEventDispatcher = AccessibilityEventDispatcher { _, event ->
        sendAccessibilityEventUncheckedToFramework(event)
    }

    init {
        isFillViewport = false
        textView.contentCoordinateMode = NativeContentCoordinateMode.DocumentChild
        addView(
            textView,
            LayoutParams(
                ViewGroup.LayoutParams.MATCH_PARENT,
                ViewGroup.LayoutParams.WRAP_CONTENT,
            ),
        )
    }

    fun setPlainText(text: String) {
        textView.setPlainText(text)
        relayoutTextView()
    }

    fun setXhtml(text: String) {
        textView.setXhtml(text)
        relayoutTextView()
    }

    fun setSource(text: String, sourceFormat: Int) {
        textView.setSource(text, sourceFormat)
        relayoutTextView()
    }

    override fun onSizeChanged(width: Int, height: Int, oldWidth: Int, oldHeight: Int) {
        super.onSizeChanged(width, height, oldWidth, oldHeight)
        if (width != oldWidth || height != oldHeight) {
            relayoutTextView()
        }
    }

    override fun onScrollChanged(left: Int, top: Int, oldLeft: Int, oldTop: Int) {
        super.onScrollChanged(left, top, oldLeft, oldTop)
        if (left == oldLeft && top == oldTop) {
            return
        }
        val viewportWidth = width - paddingLeft - paddingRight
        val viewportHeight = height - paddingTop - paddingBottom
        textView.onViewportChanged(
            left,
            top,
            left + viewportWidth,
            top + viewportHeight,
        )
        textView.invalidate()
    }

    override fun sendAccessibilityEventUnchecked(event: AccessibilityEvent) {
        if (event.eventType == AccessibilityEvent.TYPE_VIEW_SCROLLED) {
            val currentScrollX = scrollX
            val currentScrollY = scrollY
            if (
                lastAccessibilityScrollX == currentScrollX &&
                    lastAccessibilityScrollY == currentScrollY
            ) {
                return
            }
            lastAccessibilityScrollX = currentScrollX
            lastAccessibilityScrollY = currentScrollY
            accessibilityEventDispatcher.send(this, event)
            return
        }
        super.sendAccessibilityEventUnchecked(event)
    }

    private fun sendAccessibilityEventUncheckedToFramework(event: AccessibilityEvent) {
        super.sendAccessibilityEventUnchecked(event)
    }

    private fun relayoutTextView() {
        val viewportWidth = width - paddingLeft - paddingRight
        val viewportHeight = height - paddingTop - paddingBottom
        textView.relayoutForViewport(viewportWidth, viewportHeight)
    }
}

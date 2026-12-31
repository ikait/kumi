package dev.kumi

import android.content.Context
import android.graphics.Bitmap
import android.graphics.Canvas
import android.graphics.Color
import android.graphics.Paint
import android.graphics.PointF
import android.graphics.Rect
import android.graphics.RectF
import android.graphics.Typeface
import android.os.Build
import android.os.Bundle
import android.util.AttributeSet
import android.view.MotionEvent
import android.view.View
import android.view.ViewConfiguration
import android.view.accessibility.AccessibilityEvent
import android.view.accessibility.AccessibilityManager
import android.view.accessibility.AccessibilityNodeInfo
import android.view.accessibility.AccessibilityNodeProvider
import dev.kumi.sample.kumiProfileAccessibilityAccessor
import dev.kumi.sample.kumiProfileAccessibilityCacheUpdate
import dev.kumi.sample.kumiProfileAccessibilityExtraction
import dev.kumi.sample.kumiProfileCoreRelayout
import dev.kumi.sample.kumiProfileDrawImage
import dev.kumi.sample.kumiProfileDrawTextRun
import dev.kumi.sample.kumiProfilePrepareLayout
import dev.kumi.sample.kumiProfileViewDraw
import dev.kumi.sample.kumiProfileViewportUpdate
import java.util.Locale
import kotlin.math.ceil
import kotlin.math.floor

internal class PositiveVirtualIdAllocator(initialNext: Int = 1) {
    private var next = initialNext

    var exhausted: Boolean = false
        private set

    init {
        require(initialNext > 0)
    }

    fun allocate(): Int? {
        val reserved = reserve(1) ?: return null
        commit(reserved)
        return reserved.single()
    }

    fun reserve(count: Int): List<Int>? {
        require(count >= 0)
        if (count == 0) {
            return emptyList()
        }
        if (exhausted || next <= 0 || count - 1 > Int.MAX_VALUE - next) {
            exhausted = true
            return null
        }
        return List(count) { offset -> next + offset }
    }

    fun commit(reserved: List<Int>) {
        if (reserved.isEmpty()) {
            return
        }
        check(!exhausted || next == Int.MAX_VALUE)
        check(reserved.first() == next)
        check(reserved.indices.all { reserved[it] == next + it })
        val last = reserved.last()
        if (last == Int.MAX_VALUE) {
            exhausted = true
        } else {
            next = last + 1
        }
    }
}

class KumiNativeTextView @JvmOverloads constructor(
    context: Context,
    attrs: AttributeSet? = null,
) : View(context, attrs), KumiNativeRenderer.DrawSink {
    fun interface ImageProvider {
        fun bitmapForAsset(assetId: Int): Bitmap?
    }

    internal interface AccessibilityEventSink {
        val isEnabled: Boolean
        val isTouchExplorationEnabled: Boolean

        fun send(
            eventType: Int,
            virtualId: Int,
            contentChangeTypes: Int,
            item: KumiNativeRenderer.AccessibilityItem?,
        )
    }

    internal fun interface AccessibilityExtractor {
        fun extract(
            layoutHandle: Long,
            viewportX: Float,
            viewportY: Float,
            viewportWidth: Float,
            viewportHeight: Float,
            sink: KumiNativeRenderer.AccessibilitySink,
        ): Int
    }

    internal data class AccessibilityStateSnapshot(
        val virtualIds: List<Int>,
        val focusedVirtualId: Int,
        val hoveredVirtualId: Int,
        val isDirty: Boolean,
        val isBuilding: Boolean,
        val hasLayout: Boolean,
    )

    private val displayDensity = resources.displayMetrics.density.coerceAtLeast(1f)
    private val touchSlop = ViewConfiguration.get(context).scaledTouchSlop.toFloat()
    private val renderer = KumiNativeRenderer()
    internal var accessibilityExtractor = AccessibilityExtractor {
            layoutHandle, viewportX, viewportY, viewportWidth, viewportHeight, sink ->
        renderer.accessibilityVisible(
            layoutHandle,
            viewportX,
            viewportY,
            viewportWidth,
            viewportHeight,
            sink,
        )
    }
    private val hostShaper = KumiNativeRenderer.AndroidPaintHostShaper(displayDensity)
    // 漢字の字形は端末の言語設定で変わる。計測と同じく、本文の言語を指定する。
    private val textPaint = Paint(Paint.ANTI_ALIAS_FLAG).apply { textLocale = Locale.JAPANESE }
    private val verticalTextPaint = Paint(Paint.ANTI_ALIAS_FLAG).apply {
        textLocale = Locale.JAPANESE
        textAlign = Paint.Align.CENTER
        fontFeatureSettings = "'vert' 1"
    }
    private val imagePaint = Paint(Paint.ANTI_ALIAS_FLAG or Paint.FILTER_BITMAP_FLAG)
    private val imagePlaceholderPaint = Paint(Paint.ANTI_ALIAS_FLAG).apply {
        color = Color.rgb(225, 228, 232)
        style = Paint.Style.FILL
    }
    private val visibleRectScratch = Rect()
    private val accessibilityVisibleRect = Rect()
    private val verticalLayoutCache = object : LinkedHashMap<VerticalRunKey, KumiVerticalRunLayout>(
        MAX_VERTICAL_LAYOUT_CACHE_ENTRIES,
        0.75f,
        true,
    ) {
        override fun removeEldestEntry(
            eldest: MutableMap.MutableEntry<VerticalRunKey, KumiVerticalRunLayout>?,
        ): Boolean = size > MAX_VERTICAL_LAYOUT_CACHE_ENTRIES
    }
    private var installedLayout: InstalledLayout? = null
    private val layoutHandle: Long
        get() = installedLayout?.handle ?: 0L
    private var sourceGeneration = CheckedULongCounter()
    private var layoutGeneration = CheckedULongCounter()
    private var actionDispatchDisabled = false
    private var tapCandidate = false
    private var touchDownX = 0f
    private var touchDownY = 0f
    private var touchDownTime = 0L
    internal var actionQueryInvocationCount = 0
        private set
    private var sourceText: String = ""
    private var sourceFormat: Int = KumiNativeRenderer.SOURCE_FORMAT_PLAIN_TEXT
    private var layoutSourceText: String = ""
    private var layoutSourceFormat: Int = KumiNativeRenderer.SOURCE_FORMAT_PLAIN_TEXT
    private var layoutViewportWidth: Int = 0
    private var layoutViewportHeight: Int = 0
    private var drawingCanvas: Canvas? = null

    internal fun paintReader(canvas: Canvas, draw: () -> Unit) {
        lastFrameTextRunCount = 0
        lastFrameRubyCount = 0
        lastFrameInlineAtomCount = 0
        drawingCanvas = canvas
        try {
            draw()
        } finally {
            drawingCanvas = null
        }
    }
    private var contentHeightPx: Int = 0
    private var accessibilityItems: List<KumiNativeRenderer.AccessibilityItem> = emptyList()
    private var accessibilityVirtualIds: List<Int> = emptyList()
    private var accessibilityItemsByVirtualId:
        Map<Int, KumiNativeRenderer.AccessibilityItem> = emptyMap()
    private var accessibilityVirtualIdsByKey: Map<AccessibilityNodeKey, Int> = emptyMap()
    private var accessibilityCachedNodesByVirtualId: Map<Int, AccessibilityCachedNode> = emptyMap()
    private var accessibilityVirtualIdAllocator = PositiveVirtualIdAllocator()
    private var accessibilityVirtualTreeStopped = false
    private var accessibilityItemsDirty = true
    private var accessibilityItemsBuildInProgress = false
    private var accessibilityCacheGeneration = 0L
    private var accessibilityInteractionState = AccessibilityInteractionState(View.NO_ID, View.NO_ID)
    private var accessibilityFocusedVirtualId: Int
        get() = accessibilityInteractionState.focusedVirtualId
        set(value) {
            if (accessibilityInteractionState.focusedVirtualId != value) {
                accessibilityInteractionState = accessibilityInteractionState.copy(focusedVirtualId = value)
            }
        }
    private var hoveredVirtualId: Int
        get() = accessibilityInteractionState.hoveredVirtualId
        set(value) {
            if (accessibilityInteractionState.hoveredVirtualId != value) {
                accessibilityInteractionState = accessibilityInteractionState.copy(hoveredVirtualId = value)
            }
        }
    private var accessibilityActionTableCallbackCount = 0
    private val kumiAccessibilityNodeProvider = KumiAccessibilityNodeProvider()

    internal var accessibilityEventSink: AccessibilityEventSink = FrameworkAccessibilityEventSink()
    var onAction: ((NativeAction) -> Boolean)? = null
    /** ホストが受け取らなかった操作の渡し先。SDK が標準の画面を有効にしたときだけ設定する。 */
    internal var onUnhandledAction: ((NativeAction) -> Boolean)? = null
    private val actionHandler: ((NativeAction) -> Boolean)?
        get() {
            val fallback = onUnhandledAction ?: return onAction
            val host = onAction
            return { action ->
                // ホストが本文を差し替えてから断った場合は、前の本文の位置を使わない。
                host?.invoke(action) == true ||
                    (sourceGeneration.value == action.sourceGeneration && fallback(action))
            }
        }
    internal var actionQuery:
        (Long, Float, Float, RectF, ULong, ULong) -> NativeResolvedAction? =
        { handle, x, y, viewport, installedSourceGeneration, installedLayoutGeneration ->
            renderer.actionAt(
                handle,
                x,
                y,
                viewport.left,
                viewport.top,
                viewport.width(),
                viewport.height(),
                installedSourceGeneration,
                installedLayoutGeneration,
            )
        }

    internal var contentCoordinateMode = NativeContentCoordinateMode.ViewportTranslated
        set(value) {
            if (field == value) {
                return
            }
            invalidateActiveTap()
            field = value
        }

    var lastFrameTextRunCount: Int = 0
        private set
    var lastFrameRubyCount: Int = 0
        private set
    var lastFrameInlineAtomCount: Int = 0
        private set
    var verticalLayoutBuildCount: Int = 0
        private set

    var imageProvider: ImageProvider? = null
        set(value) {
            field = value
            invalidate()
        }

    init {
        setBackgroundColor(Color.WHITE)
        importantForAccessibility = IMPORTANT_FOR_ACCESSIBILITY_YES
    }

    internal constructor(
        context: Context,
        sourceGeneration: CheckedULongCounter,
        layoutGeneration: CheckedULongCounter,
        accessibilityVirtualIdAllocator: PositiveVirtualIdAllocator = PositiveVirtualIdAllocator(),
    ) : this(context, null) {
        this.sourceGeneration = sourceGeneration
        this.layoutGeneration = layoutGeneration
        this.accessibilityVirtualIdAllocator = accessibilityVirtualIdAllocator
    }

    internal fun leftOverflowPx(): Int = ceil(renderer.leftOverflow(layoutHandle) * displayDensity).toInt()

    val contentHeight: Int
        get() = contentHeightPx

    internal val sourceGenerationValue: ULong
        get() = sourceGeneration.value
    internal val layoutGenerationValue: ULong
        get() = layoutGeneration.value
    internal val sourceGenerationExhausted: Boolean
        get() = sourceGeneration.exhausted
    internal val layoutGenerationExhausted: Boolean
        get() = layoutGeneration.exhausted
    internal val layoutHandleIsEmpty: Boolean
        get() = layoutHandle == 0L

    fun setPlainText(text: String) {
        setSource(text, KumiNativeRenderer.SOURCE_FORMAT_PLAIN_TEXT)
    }

    fun setXhtml(text: String) {
        setSource(text, KumiNativeRenderer.SOURCE_FORMAT_XHTML)
    }

    fun setSource(text: String, sourceFormat: Int) {
        val sourceChanged = sourceText != text || this.sourceFormat != sourceFormat
        if (!sourceChanged) {
            val (viewportWidth, viewportHeight) = relayoutViewportForCurrentState()
            relayoutForViewport(viewportWidth, viewportHeight)
            return
        }
        invalidateActiveTap()
        sourceText = text
        this.sourceFormat = sourceFormat
        if (sourceGeneration.advance() == null) {
            actionDispatchDisabled = true
            invalidateActiveTap()
            clearLayoutAndAccessibilityCache(sendCleanupEvents = true)
            completeLayoutLifecycle(null, notifySubtree = true)
            return
        }
        if (layoutViewportWidth > 0 && layoutViewportHeight > 0) {
            relayoutForViewport(layoutViewportWidth, layoutViewportHeight)
        } else {
            relayout()
        }
    }

    fun relayout() {
        relayoutForViewport(width, height)
    }

    private fun relayoutViewportForCurrentState(): Pair<Int, Int> {
        if (
            installedLayout != null &&
                layoutViewportWidth > 0 &&
                layoutViewportHeight > 0
        ) {
            return layoutViewportWidth to layoutViewportHeight
        }
        val currentWidth = measuredWidth.takeIf { it > 0 } ?: width
        val currentHeight = measuredHeight.takeIf { it > 0 } ?: height
        return currentWidth to currentHeight
    }

    fun relayoutForViewport(viewportWidth: Int, viewportHeight: Int) {
        if (sourceText.isEmpty()) {
            val replacedLayout = layoutHandle != 0L || accessibilityItems.isNotEmpty()
            if (!replacedLayout) {
                return
            }
            invalidateActiveTap()
            if (!advanceLayoutGenerationOrDisableActions()) {
                return
            }
            var failure: Throwable? = null
            failure = captureFailure(failure) {
                prepareForLayoutReplacement()
            }
            completeLayoutLifecycle(failure, notifySubtree = replacedLayout)
            return
        }
        if (viewportWidth <= 0 || viewportHeight <= 0) {
            if (
                layoutHandle != 0L &&
                    (layoutSourceText != sourceText || layoutSourceFormat != sourceFormat)
            ) {
                invalidateActiveTap()
                if (!advanceLayoutGenerationOrDisableActions()) {
                    return
                }
                var failure: Throwable? = null
                failure = captureFailure(failure) {
                    prepareForLayoutReplacement()
                }
                completeLayoutLifecycle(failure, notifySubtree = true)
            }
            return
        }
        val effectiveViewportHeight = viewportHeight
        if (
            layoutHandle != 0L &&
                layoutSourceText == sourceText &&
                layoutSourceFormat == sourceFormat &&
                layoutViewportWidth == viewportWidth &&
                layoutViewportHeight == effectiveViewportHeight
        ) {
            return
        }

        invalidateActiveTap()
        if (!advanceLayoutGenerationOrDisableActions()) {
            return
        }

        var failure: Throwable? = null
        failure = captureFailure(failure) {
            prepareForLayoutReplacement()
        }
        failure = captureFailure(failure) {
            installLayout(viewportWidth, effectiveViewportHeight)
        }
        completeLayoutLifecycle(failure, notifySubtree = true)
    }

    private fun advanceLayoutGenerationOrDisableActions(): Boolean {
        if (!sourceGeneration.exhausted && layoutGeneration.advance() != null) {
            return true
        }
        actionDispatchDisabled = true
        invalidateActiveTap()
        var failure: Throwable? = null
        failure = captureFailure(failure) {
            clearLayoutAndAccessibilityCache(sendCleanupEvents = true)
        }
        completeLayoutLifecycle(failure, notifySubtree = true)
        return false
    }

    private fun installLayout(viewportWidth: Int, viewportHeight: Int) {
        var candidateLayoutHandle = 0L
        try {
            candidateLayoutHandle = kumiProfileCoreRelayout {
                renderer.layoutSource(
                    sourceText.toByteArray(Charsets.UTF_8),
                    sourceFormat,
                    viewportWidth / displayDensity,
                    viewportHeight / displayDensity,
                    hostShaper,
                )
            }
            val candidateContentHeight = ceil(
                renderer.contentHeight(candidateLayoutHandle) * displayDensity,
            ).toInt().coerceAtLeast(viewportHeight)
            kumiProfilePrepareLayout(candidateLayoutHandle)
            layoutSourceText = sourceText
            layoutSourceFormat = sourceFormat
            layoutViewportWidth = viewportWidth
            layoutViewportHeight = viewportHeight
            contentHeightPx = candidateContentHeight
            installedLayout = InstalledLayout(
                handle = candidateLayoutHandle,
                sourceGeneration = sourceGeneration.value,
                layoutGeneration = layoutGeneration.value,
            )
            candidateLayoutHandle = 0L
        } catch (error: Throwable) {
            if (candidateLayoutHandle != 0L) {
                invalidateActiveTap()
                try {
                    renderer.freeLayout(candidateLayoutHandle)
                } catch (releaseError: Throwable) {
                    appendFailure(error, releaseError)
                }
            }
            throw error
        }
    }

    private fun completeLayoutLifecycle(
        initialFailure: Throwable?,
        notifySubtree: Boolean,
    ) {
        accessibilityItemsDirty = !accessibilityVirtualTreeStopped
        var failure = initialFailure
        if (notifySubtree) {
            failure = captureFailure(failure) {
                sendSubtreeChangedEvent()
            }
        }
        failure = captureFailure(failure) {
            requestLayout()
        }
        failure = captureFailure(failure) {
            invalidate()
        }
        failure?.let { throw it }
    }

    private inline fun captureFailure(
        primaryFailure: Throwable?,
        operation: () -> Unit,
    ): Throwable? = try {
        operation()
        primaryFailure
    } catch (error: Throwable) {
        appendFailure(primaryFailure, error)
    }

    private fun appendFailure(primaryFailure: Throwable?, error: Throwable): Throwable {
        if (primaryFailure == null) {
            return error
        }
        if (primaryFailure !== error) {
            primaryFailure.addSuppressed(error)
        }
        return primaryFailure
    }

    override fun onSizeChanged(width: Int, height: Int, oldWidth: Int, oldHeight: Int) {
        super.onSizeChanged(width, height, oldWidth, oldHeight)
        if (width != oldWidth || height != oldHeight) {
            relayout()
        }
    }

    override fun onDraw(canvas: Canvas) {
        kumiProfileViewDraw {
            super.onDraw(canvas)
            if (layoutHandle == 0L) {
                return@kumiProfileViewDraw
            }
            if (!getLocalVisibleRect(visibleRectScratch)) {
                return@kumiProfileViewDraw
            }
            recordVisibleRect(visibleRectScratch, notifySubtree = false)

            drawingCanvas = canvas
            lastFrameTextRunCount = 0
            lastFrameRubyCount = 0
            lastFrameInlineAtomCount = 0
            val viewportLeft = visibleRectScratch.left / displayDensity
            val viewportTop = visibleRectScratch.top / displayDensity
            val viewportWidth = visibleRectScratch.width() / displayDensity
            val viewportHeight = visibleRectScratch.height() / displayDensity
            canvas.save()
            canvas.scale(displayDensity, displayDensity)
            canvas.clipRect(
                viewportLeft,
                viewportTop,
                viewportLeft + viewportWidth,
                viewportTop + viewportHeight,
            )
            renderer.drawVisible(
                layoutHandle,
                viewportLeft,
                viewportTop,
                viewportWidth,
                viewportHeight,
                this,
            )
            canvas.restore()
            drawingCanvas = null
        }
    }

    override fun computeVerticalScrollRange(): Int {
        return contentHeightPx.coerceAtLeast(super.computeVerticalScrollRange())
    }

    override fun onTouchEvent(event: MotionEvent): Boolean {
        if (event.actionMasked == MotionEvent.ACTION_POINTER_DOWN || event.pointerCount > 1) {
            invalidateActiveTap()
            parent?.requestDisallowInterceptTouchEvent(false)
            return true
        }
        when (event.actionMasked) {
            MotionEvent.ACTION_DOWN -> {
                if (actionDispatchDisabled || layoutHandle == 0L || actionHandler == null) {
                    invalidateActiveTap()
                    return super.onTouchEvent(event)
                }
                touchDownX = event.x
                touchDownY = event.y
                touchDownTime = event.eventTime
                tapCandidate = true
                return true
            }

            MotionEvent.ACTION_MOVE -> {
                val deltaX = event.x - touchDownX
                val deltaY = event.y - touchDownY
                if (tapCandidate && deltaX * deltaX + deltaY * deltaY > touchSlop * touchSlop) {
                    invalidateActiveTap()
                    parent?.requestDisallowInterceptTouchEvent(false)
                }
                return true
            }

            MotionEvent.ACTION_CANCEL -> {
                invalidateActiveTap()
                return false
            }

            MotionEvent.ACTION_UP -> {
                val isTap = tapCandidate &&
                    event.eventTime - touchDownTime <= ViewConfiguration.getLongPressTimeout()
                invalidateActiveTap()
                if (!isTap) {
                    return false
                }
                val handled = dispatchActionAt(event.x, event.y, contentCoordinateMode)
                if (handled) {
                    performClick()
                }
                return handled
            }

            else -> return super.onTouchEvent(event)
        }
    }

    override fun performClick(): Boolean {
        super.performClick()
        return true
    }

    internal fun dispatchActionAt(
        localX: Float,
        localY: Float,
        coordinateMode: NativeContentCoordinateMode,
    ): Boolean {
        val callback = actionHandler ?: return false
        val installed = installedLayout ?: return false
        if (actionDispatchDisabled || sourceGeneration.exhausted || layoutGeneration.exhausted ||
            installed.sourceGeneration != sourceGeneration.value ||
            installed.layoutGeneration != layoutGeneration.value ||
            !getLocalVisibleRect(visibleRectScratch) || visibleRectScratch.isEmpty
        ) {
            return false
        }
        val expectedSourceGeneration = installed.sourceGeneration
        val expectedLayoutGeneration = installed.layoutGeneration
        val viewport = RectF(
            visibleRectScratch.left / displayDensity,
            visibleRectScratch.top / displayDensity,
            visibleRectScratch.right / displayDensity,
            visibleRectScratch.bottom / displayDensity,
        )
        val documentPoint = nativeDocumentPoint(
            PointF(localX / displayDensity, localY / displayDensity),
            PointF(viewport.left, viewport.top),
            coordinateMode,
        )
        actionQueryInvocationCount += 1
        fun query(x: Float, y: Float) = actionQuery(
            installed.handle,
            documentPoint.x + x,
            documentPoint.y + y,
            viewport,
            installed.sourceGeneration,
            installed.layoutGeneration,
        )
        // 注の番号は一文字ほどしかなく、指で正確に触れにくい。標準の画面を使うときだけ周囲も調べる。
        val resolved = query(0f, 0f) ?: NEARBY.takeIf { onUnhandledAction != null }
            ?.firstNotNullOfOrNull { (x, y) -> query(x, y) } ?: return false
        if (resolved.action.sourceGeneration != expectedSourceGeneration ||
            resolved.layoutGeneration != expectedLayoutGeneration ||
            installedLayout !== installed ||
            sourceGeneration.value != expectedSourceGeneration ||
            layoutGeneration.value != expectedLayoutGeneration ||
            sourceGeneration.exhausted || layoutGeneration.exhausted
        ) {
            return false
        }
        val copiedAction = resolved.action
        val copiedCallback = callback
        return copiedCallback(copiedAction)
    }

    override fun onMeasure(widthMeasureSpec: Int, heightMeasureSpec: Int) {
        super.onMeasure(widthMeasureSpec, heightMeasureSpec)
        if (contentHeightPx > 0) {
            setMeasuredDimension(measuredWidth, contentHeightPx.coerceAtLeast(measuredHeight))
        }
    }

    override fun onDetachedFromWindow() {
        invalidateActiveTap()
        clearLayoutAndAccessibilityCache(sendCleanupEvents = false)
        super.onDetachedFromWindow()
    }

    override fun onAttachedToWindow() {
        super.onAttachedToWindow()
        if (
            sourceText.isNotEmpty() &&
                installedLayout == null &&
                !actionDispatchDisabled &&
                !sourceGeneration.exhausted &&
                !layoutGeneration.exhausted
        ) {
            val (viewportWidth, viewportHeight) = relayoutViewportForCurrentState()
            if (viewportWidth > 0 && viewportHeight > 0) {
                relayoutForViewport(viewportWidth, viewportHeight)
            }
        }
    }

    override fun getAccessibilityNodeProvider(): AccessibilityNodeProvider =
        kumiAccessibilityNodeProvider

    override fun dispatchHoverEvent(event: MotionEvent): Boolean =
        handleAccessibilityHoverEvent(event)

    internal fun handleAccessibilityHoverEvent(event: MotionEvent): Boolean {
        if (!accessibilityEventSink.isEnabled || !accessibilityEventSink.isTouchExplorationEnabled) {
            return super.dispatchHoverEvent(event)
        }
        ensureAccessibilityItemsCurrent()
        return when (event.action) {
            MotionEvent.ACTION_HOVER_ENTER,
            MotionEvent.ACTION_HOVER_MOVE,
            -> {
                val virtualId = virtualIdAt(event.x, event.y)
                updateHoveredVirtualId(virtualId)
            }

            MotionEvent.ACTION_HOVER_EXIT -> {
                updateHoveredVirtualId(View.NO_ID)
            }

            else -> super.dispatchHoverEvent(event)
        }
    }

    internal fun firstVisibleOffset(x: Int, y: Int, width: Int, height: Int): Int =
        renderer.readingAnchor(layoutHandle, x / displayDensity, y / displayDensity,
            (x + width) / displayDensity, (y + height) / displayDensity, -1, null)

    internal fun readingPoint(offset: Int): android.graphics.Point? {
        val point = FloatArray(2)
        if (renderer.readingAnchor(layoutHandle, 0f, 0f, 0f, 0f, offset, point) < 0) return null
        // 端数で手前の行や列がわずかに見え、次の保存で一行ずれるのを防ぐ。
        return android.graphics.Point(
            kotlin.math.floor(point[0] * displayDensity).toInt(),
            ceil(point[1] * displayDensity).toInt(),
        )
    }

    val nativeAccessibilityItems: List<KumiNativeRenderer.AccessibilityItem>
        get() = kumiProfileAccessibilityAccessor {
            ensureAccessibilityItemsCurrent()
            accessibilityItems
        }

    /**
     * 指定した原文位置の要素へ読み上げの焦点を移す。
     *
     * 仮想要素の番号は表示範囲や組版が変わると替わるため、呼ばれた時点の一覧から探す。
     */
    internal fun focusAccessibility(offset: Int): Boolean {
        ensureAccessibilityItemsCurrent()
        // 段落の原文範囲は中の参照を含む。操作できる要素との一致を先に調べる。
        val id = accessibilityVirtualIds.firstOrNull {
            accessibilityCachedNodesByVirtualId[it]?.action?.sourceStart?.toInt() == offset
        } ?: accessibilityVirtualIds.filter { (accessibilityItemsByVirtualId[it]?.sourceEnd ?: 0) > offset }
            .minByOrNull { accessibilityItemsByVirtualId.getValue(it).sourceStart } ?: return false
        return accessibilityFocusedVirtualId == id || kumiAccessibilityNodeProvider.performAction(
            id, AccessibilityNodeInfo.ACTION_ACCESSIBILITY_FOCUS, null)
    }

    val nativeAccessibilityExtractionCount: Int
        get() = renderer.accessibilityVisibleCallCount

    internal val nativeAccessibilityState: AccessibilityStateSnapshot
        get() = AccessibilityStateSnapshot(
            virtualIds = accessibilityVirtualIds,
            focusedVirtualId = accessibilityFocusedVirtualId,
            hoveredVirtualId = hoveredVirtualId,
            isDirty = accessibilityItemsDirty,
            isBuilding = accessibilityItemsBuildInProgress,
            hasLayout = layoutHandle != 0L,
        )

    internal fun nativeAccessibilityVirtualId(recordIndex: Int): Int? {
        ensureAccessibilityItemsCurrent()
        val installed = installedLayout ?: return null
        return accessibilityVirtualIdsByKey[
            AccessibilityNodeKey(installed.layoutGeneration, recordIndex)
        ]
    }

    internal fun nativeAccessibilityAction(recordIndex: Int): NativeAction? {
        val virtualId = nativeAccessibilityVirtualId(recordIndex) ?: return null
        return accessibilityCachedNodesByVirtualId[virtualId]?.action
    }

    internal val nativeAccessibilityActionTableCallbackCount: Int
        get() = accessibilityActionTableCallbackCount

    override fun drawTextRun(
        sectionId: Int,
        chunkId: Int,
        text: String,
        fontFamily: String,
        x: Float,
        y: Float,
        width: Float,
        height: Float,
        baseline: Float,
        fontSize: Float,
        fontWeight: Int,
        lineHeight: Float,
        colorRgba: Int,
        writingMode: Int,
    ) = kumiProfileDrawTextRun {
        val canvas = drawingCanvas ?: return@kumiProfileDrawTextRun
        lastFrameTextRunCount += 1
        configurePaint(fontFamily, fontSize, fontWeight, colorRgba)
        if (writingMode == WRITING_MODE_VERTICAL_RL) {
            drawVerticalText(canvas, text, fontFamily, x, y, width, height, fontSize, fontWeight)
        } else {
            canvas.drawText(text, x, bodyBaseline(y, height), textPaint)
        }
    }

    override fun drawRuby(
        sectionId: Int,
        chunkId: Int,
        text: String,
        fontFamily: String,
        baseX: Float,
        baseY: Float,
        baseWidth: Float,
        baseHeight: Float,
        rubyX: Float,
        rubyY: Float,
        rubyWidth: Float,
        rubyHeight: Float,
        fontSize: Float,
        fontWeight: Int,
        lineHeight: Float,
        colorRgba: Int,
        writingMode: Int,
    ) {
        val canvas = drawingCanvas ?: return
        lastFrameRubyCount += 1
        val vertical = writingMode == WRITING_MODE_VERTICAL_RL
        val length = if (vertical) rubyHeight else rubyWidth
        val thickness = if (vertical) rubyWidth else rubyHeight
        // 親文字の送りに読み全体を収め、次の文字や行に重ならないようにする。
        val rubySize = minOf(thickness, length / text.codePointCount(0, text.length).coerceAtLeast(1))
        if (rubySize <= 0f) return
        configurePaint(fontFamily, rubySize, fontWeight, colorRgba)
        if (vertical) {
            drawVerticalText(
                canvas,
                text,
                fontFamily,
                rubyX,
                rubyY,
                rubyWidth,
                rubyHeight,
                rubySize,
                fontWeight,
            )
        } else {
            // 和文の代替フォントは本文が枠の上端に寄る。読みの下端に余白を残し、
            // 小さい表示倍率でも本文と同じ画素に丸められないようにする。
            textPaint.textAlign = Paint.Align.CENTER
            val baseline = centeredBaseline(rubyY, rubyHeight) - fontSize / 32f
            val rubyBaseline = floor(baseline * displayDensity) / displayDensity
            canvas.drawText(text, rubyX + rubyWidth * 0.5f, rubyBaseline, textPaint)
        }
    }

    override fun drawInlineAtom(
        sectionId: Int,
        chunkId: Int,
        kind: Int,
        text: String,
        fontFamily: String,
        x: Float,
        y: Float,
        width: Float,
        height: Float,
        fontSize: Float,
        fontWeight: Int,
        lineHeight: Float,
        colorRgba: Int,
        writingMode: Int,
    ) {
        val canvas = drawingCanvas ?: return
        lastFrameInlineAtomCount += 1
        configurePaint(fontFamily, fontSize, fontWeight, colorRgba)
        if (writingMode == WRITING_MODE_VERTICAL_RL && kind != INLINE_ATOM_TATE_CHU_YOKO) {
            drawVerticalText(canvas, text, fontFamily, x, y, width, height, fontSize, fontWeight)
        } else if (writingMode == WRITING_MODE_VERTICAL_RL) {
            drawCenteredHorizontalText(canvas, text, x, y, width, height)
        } else {
            canvas.drawText(text, x, bodyBaseline(y, height), textPaint)
        }
    }

    override fun drawImage(
        sectionId: Int,
        chunkId: Int,
        assetId: Int,
        x: Float,
        y: Float,
        width: Float,
        height: Float,
        intrinsicWidth: Float,
        intrinsicHeight: Float,
    ) = kumiProfileDrawImage {
        val canvas = drawingCanvas ?: return@kumiProfileDrawImage
        val destination = RectF(x, y, x + width, y + height)
        val bitmap = imageProvider?.bitmapForAsset(assetId)
        if (bitmap != null) {
            canvas.drawBitmap(bitmap, null, destination, imagePaint)
        } else {
            canvas.drawRect(destination, imagePlaceholderPaint)
        }
    }

    private fun configurePaint(
        fontFamily: String,
        fontSize: Float,
        fontWeight: Int,
        colorRgba: Int,
    ) {
        textPaint.textSize = fontSize
        textPaint.color = rgbaToArgb(colorRgba)
        textPaint.typeface = typeface(fontFamily, fontWeight)
        textPaint.textAlign = Paint.Align.LEFT
        textPaint.fontFeatureSettings = null
    }

    private fun drawVerticalText(
        canvas: Canvas,
        text: String,
        fontFamily: String,
        x: Float,
        y: Float,
        width: Float,
        height: Float,
        fontSize: Float,
        fontWeight: Int,
    ) {
        verticalTextPaint.textSize = textPaint.textSize
        verticalTextPaint.color = textPaint.color
        verticalTextPaint.typeface = textPaint.typeface
        textPaint.textAlign = Paint.Align.CENTER
        val key = VerticalRunKey(text, fontFamily, width, height, fontSize, fontWeight)
        val layout = verticalLayoutCache.getOrPut(key) {
            verticalLayoutBuildCount += 1
            KumiVerticalTextLayout.create(text, height, textPaint, verticalTextPaint)
        }
        val centerX = x + width * 0.5f
        val rotatedFontMetrics = textPaint.fontMetrics
        val rotatedBaselineOffset =
            -(rotatedFontMetrics.ascent + rotatedFontMetrics.descent) * 0.5f
        val verticalFontMetrics = verticalTextPaint.fontMetrics
        val verticalBaselineOffset =
            -(verticalFontMetrics.ascent + verticalFontMetrics.descent) * 0.5f
        for (cell in layout.cells) {
            val centerY = y + cell.centerY
            if (cell.rotateClockwise) {
                canvas.save()
                canvas.rotate(90f, centerX, centerY)
                canvas.drawText(
                    cell.text,
                    centerX,
                    centerY + rotatedBaselineOffset,
                    textPaint,
                )
                canvas.restore()
            } else {
                canvas.drawText(
                    cell.text,
                    centerX + cell.offsetX,
                    centerY + verticalBaselineOffset + cell.offsetY,
                    verticalTextPaint,
                )
            }
        }
    }

    private fun drawCenteredHorizontalText(
        canvas: Canvas,
        text: String,
        x: Float,
        y: Float,
        width: Float,
        height: Float,
    ) {
        textPaint.textAlign = Paint.Align.CENTER
        textPaint.fontFeatureSettings = null
        canvas.drawText(text, x + width * 0.5f, centeredBaseline(y, height), textPaint)
    }

    private fun bodyBaseline(y: Float, height: Float): Float {
        val baseline = centeredBaseline(y, height)
        // 行間を含まない本文の枠では、上のルビと逆向きに画素境界へ丸める。
        return if (height == textPaint.textSize) {
            ceil(baseline * displayDensity) / displayDensity
        } else {
            baseline
        }
    }

    private fun centeredBaseline(y: Float, height: Float): Float =
        y + (height - textPaint.ascent() - textPaint.descent()) * 0.5f

    private fun typeface(fontFamily: String, fontWeight: Int): Typeface {
        val family = fontFamily.takeUnless { it == "system" }
        return if (Build.VERSION.SDK_INT >= Build.VERSION_CODES.P) {
            Typeface.create(Typeface.create(family, Typeface.NORMAL), fontWeight, false)
        } else {
            val style = if (fontWeight >= 700) Typeface.BOLD else Typeface.NORMAL
            Typeface.create(family, style)
        }
    }

    private fun rgbaToArgb(rgba: Int): Int {
        val red = rgba ushr 24 and 0xff
        val green = rgba ushr 16 and 0xff
        val blue = rgba ushr 8 and 0xff
        val alpha = rgba and 0xff
        return Color.argb(alpha, red, green, blue)
    }

    internal fun onViewportChanged(left: Int, top: Int, right: Int, bottom: Int) {
        kumiProfileViewportUpdate {
            recordVisibleRect(left, top, right, bottom, notifySubtree = true)
        }
    }

    private fun prepareForLayoutReplacement() {
        invalidateActiveTap()
        clearLayoutAndAccessibilityCache(sendCleanupEvents = true)
    }

    private fun clearLayoutAndAccessibilityCache(sendCleanupEvents: Boolean) {
        invalidateActiveTap()
        val staleInstalledLayout = installedLayout
        installedLayout = null
        var cleanupFailure: Throwable? = null
        if (sendCleanupEvents) {
            cleanupFailure = clearAccessibilityFocusAndHover(accessibilityItemsByVirtualId)
        }
        accessibilityFocusedVirtualId = View.NO_ID
        hoveredVirtualId = View.NO_ID
        accessibilityCacheGeneration += 1
        verticalLayoutCache.clear()
        accessibilityItems = emptyList()
        accessibilityVirtualIds = emptyList()
        accessibilityItemsByVirtualId = emptyMap()
        accessibilityVirtualIdsByKey = emptyMap()
        accessibilityCachedNodesByVirtualId = emptyMap()
        accessibilityItemsDirty = !accessibilityVirtualTreeStopped
        layoutSourceText = ""
        layoutSourceFormat = KumiNativeRenderer.SOURCE_FORMAT_PLAIN_TEXT
        layoutViewportWidth = 0
        layoutViewportHeight = 0
        contentHeightPx = 0
        if (staleInstalledLayout != null) {
            cleanupFailure = captureFailure(cleanupFailure) {
                renderer.freeLayout(staleInstalledLayout.handle)
            }
        }
        cleanupFailure?.let { throw it }
    }

    private fun invalidateActiveTap() {
        tapCandidate = false
        touchDownX = 0f
        touchDownY = 0f
        touchDownTime = 0L
    }

    private data class InstalledLayout(
        val handle: Long,
        val sourceGeneration: ULong,
        val layoutGeneration: ULong,
    )

    private data class AccessibilityNodeKey(
        val layoutGeneration: ULong,
        val recordIndex: Int,
    )

    private data class AccessibilityCachedNode(
        val key: AccessibilityNodeKey,
        val item: KumiNativeRenderer.AccessibilityItem,
        val action: NativeAction?,
    )

    private data class AccessibilityActionRecord(
        val documentVersion: ULong,
        val sectionId: UInt,
        val sourceStart: UInt,
        val sourceEnd: UInt,
        val actionKind: Int,
        val payload: String,
    )

    private data class AccessibilityInteractionState(
        val focusedVirtualId: Int,
        val hoveredVirtualId: Int,
    )

    private inner class AccessibilityBuildSink(
        private val items: MutableList<KumiNativeRenderer.AccessibilityItem>,
        private val actionRecords: MutableMap<ULong, AccessibilityActionRecord>,
        private val invalidActionIds: MutableSet<ULong>,
    ) : KumiNativeRenderer.AccessibilitySink {
        override fun recordAccessibilityAction(
            documentVersionBits: Long,
            actionIdBits: Long,
            sectionIdBits: Int,
            sourceStartBits: Int,
            sourceEndBits: Int,
            actionKind: Int,
            payload: String,
        ) {
            if (accessibilityActionTableCallbackCount != Int.MAX_VALUE) {
                accessibilityActionTableCallbackCount += 1
            }
            val actionId = actionIdBits.toULong()
            val actionRecord = AccessibilityActionRecord(
                documentVersionBits.toULong(),
                sectionIdBits.toUInt(),
                sourceStartBits.toUInt(),
                sourceEndBits.toUInt(),
                actionKind,
                payload,
            )
            if (actionRecords[actionId] != null) {
                invalidActionIds.add(actionId)
            } else {
                actionRecords[actionId] = actionRecord
            }
        }

        override fun recordAccessibility(
            recordIndex: Int,
            sectionId: Int,
            chunkId: Int,
            rangeIndex: Int,
            rectIndex: Int,
            role: Int,
            sourceStart: Int,
            sourceEnd: Int,
            x: Float,
            y: Float,
            width: Float,
            height: Float,
            label: String,
            actionIdBits: Long,
        ) {
            items.add(
                KumiNativeRenderer.AccessibilityItem(
                    recordIndex,
                    sectionId,
                    chunkId,
                    rangeIndex,
                    rectIndex,
                    role,
                    sourceStart,
                    sourceEnd,
                    x,
                    y,
                    width,
                    height,
                    label,
                    actionIdBits.toULong(),
                ),
            )
        }
    }

    private data class AccessibilitySnapshotToken(
        val cacheGeneration: Long,
        val installedLayout: InstalledLayout?,
        val virtualIdsByKey: Map<AccessibilityNodeKey, Int>,
        val nodesByVirtualId: Map<Int, AccessibilityCachedNode>,
        val interactionState: AccessibilityInteractionState,
    )

    private data class VerticalRunKey(
        val text: String,
        val fontFamily: String,
        val width: Float,
        val height: Float,
        val fontSize: Float,
        val fontWeight: Int,
    )

    private fun ensureAccessibilityItemsCurrent() {
        if (getLocalVisibleRect(visibleRectScratch)) {
            recordVisibleRect(visibleRectScratch, notifySubtree = false)
        } else {
            recordVisibleRect(0, 0, 0, 0, notifySubtree = false)
        }
        if (accessibilityVirtualTreeStopped) {
            accessibilityItemsDirty = false
            return
        }
        if (!accessibilityItemsDirty || accessibilityItemsBuildInProgress) {
            return
        }

        val oldVirtualIdsByKey = accessibilityVirtualIdsByKey
        val buildGeneration = accessibilityCacheGeneration
        val buildInstalledLayout = installedLayout
        val buildLayoutHandle = buildInstalledLayout?.handle ?: 0L
        val buildVisibleRect = Rect(accessibilityVisibleRect)
        accessibilityItemsBuildInProgress = true
        val next = ArrayList<KumiNativeRenderer.AccessibilityItem>()
        val nextActionRecords = LinkedHashMap<ULong, AccessibilityActionRecord>()
        val invalidActionIds = HashSet<ULong>()
        try {
            if (buildLayoutHandle != 0L && !buildVisibleRect.isEmpty) {
                kumiProfileAccessibilityExtraction {
                    accessibilityExtractor.extract(
                        buildLayoutHandle,
                        buildVisibleRect.left / displayDensity,
                        buildVisibleRect.top / displayDensity,
                        buildVisibleRect.width() / displayDensity,
                        buildVisibleRect.height() / displayDensity,
                        AccessibilityBuildSink(next, nextActionRecords, invalidActionIds),
                    )
                }
            }
        } catch (error: Throwable) {
            accessibilityItemsBuildInProgress = false
            accessibilityItemsDirty = !accessibilityVirtualTreeStopped
            throw error
        }

        if (!isAccessibilityBuildCurrent(buildGeneration, buildInstalledLayout, buildVisibleRect)) {
            accessibilityItemsBuildInProgress = false
            accessibilityItemsDirty = true
            return
        }

        val installed = buildInstalledLayout
        val nextActions = if (installed == null) {
            List(next.size) { null }
        } else {
            buildAccessibilityActions(
                next,
                nextActionRecords,
                invalidActionIds,
                installed,
            )
        }
        if (!isAccessibilityBuildCurrent(buildGeneration, buildInstalledLayout, buildVisibleRect)) {
            accessibilityItemsBuildInProgress = false
            accessibilityItemsDirty = true
            return
        }

        val nextKeys = next.map { item ->
            AccessibilityNodeKey(requireNotNull(installed).layoutGeneration, item.recordIndex)
        }
        val newKeyCount = nextKeys.count { it !in oldVirtualIdsByKey }
        val reservedVirtualIds = accessibilityVirtualIdAllocator.reserve(newKeyCount)
        if (reservedVirtualIds == null) {
            stopVirtualAccessibilityTree(accessibilityItemsByVirtualId)
            return
        }
        val reservedIterator = reservedVirtualIds.iterator()
        val nextVirtualIds = ArrayList<Int>(next.size)
        val nextByVirtualId = LinkedHashMap<Int, KumiNativeRenderer.AccessibilityItem>(next.size)
        val nextVirtualIdsByKey = LinkedHashMap<AccessibilityNodeKey, Int>(next.size)
        val nextCachedNodesByVirtualId = LinkedHashMap<Int, AccessibilityCachedNode>(next.size)
        for (index in next.indices) {
            val item = next[index]
            val key = nextKeys[index]
            val virtualId = oldVirtualIdsByKey[key] ?: reservedIterator.next()
            nextVirtualIds.add(virtualId)
            nextByVirtualId[virtualId] = item
            nextVirtualIdsByKey[key] = virtualId
            nextCachedNodesByVirtualId[virtualId] = AccessibilityCachedNode(
                key,
                item,
                nextActions[index],
            )
        }

        val removedFocusVirtualId = accessibilityFocusedVirtualId.takeIf {
            it != View.NO_ID && it !in nextByVirtualId
        }
        val removedHoverVirtualId = hoveredVirtualId.takeIf {
            it != View.NO_ID && it !in nextByVirtualId
        }
        if (removedFocusVirtualId != null) {
            accessibilityFocusedVirtualId = View.NO_ID
        }
        if (removedHoverVirtualId != null) {
            hoveredVirtualId = View.NO_ID
        }
        val oldSnapshot = captureAccessibilitySnapshotToken()
        var cleanupFailure: Throwable? = null
        if (removedFocusVirtualId != null) {
            val removedNode = oldSnapshot.nodesByVirtualId[removedFocusVirtualId]
            if (removedNode != null && isCurrentAccessibilityNode(oldSnapshot, removedFocusVirtualId, removedNode)) {
                cleanupFailure = captureFailure(cleanupFailure) {
                    sendVirtualAccessibilityEvent(
                        removedFocusVirtualId,
                        AccessibilityEvent.TYPE_VIEW_ACCESSIBILITY_FOCUS_CLEARED,
                        removedNode.item,
                    )
                }
            }
        }
        if (removedHoverVirtualId != null && isAccessibilitySnapshotCurrent(oldSnapshot)) {
            val removedNode = oldSnapshot.nodesByVirtualId[removedHoverVirtualId]
            if (removedNode != null && isCurrentAccessibilityNode(oldSnapshot, removedHoverVirtualId, removedNode)) {
                cleanupFailure = captureFailure(cleanupFailure) {
                    sendVirtualAccessibilityEvent(
                        removedHoverVirtualId,
                        AccessibilityEvent.TYPE_VIEW_HOVER_EXIT,
                        removedNode.item,
                    )
                }
            }
        }

        val canPublish = isAccessibilityBuildCurrent(
            buildGeneration,
            buildInstalledLayout,
            buildVisibleRect,
        ) && isAccessibilitySnapshotCurrent(oldSnapshot)
        if (canPublish) {
            accessibilityVirtualIdAllocator.commit(reservedVirtualIds)
            kumiProfileAccessibilityCacheUpdate {
                accessibilityItems = next
                accessibilityVirtualIds = nextVirtualIds
                accessibilityItemsByVirtualId = nextByVirtualId
                accessibilityVirtualIdsByKey = nextVirtualIdsByKey
                accessibilityCachedNodesByVirtualId = nextCachedNodesByVirtualId
                accessibilityItemsDirty = false
            }
        } else if (!accessibilityVirtualTreeStopped) {
            accessibilityItemsDirty = true
        }
        accessibilityItemsBuildInProgress = false
        cleanupFailure?.let { throw it }
    }

    private fun buildAccessibilityActions(
        items: List<KumiNativeRenderer.AccessibilityItem>,
        actionRecords: Map<ULong, AccessibilityActionRecord>,
        invalidActionIds: Set<ULong>,
        installed: InstalledLayout,
    ): List<NativeAction?> {
        val actionsById = actionRecords.mapValues { (actionId, record) ->
            val kind = when {
                record.actionKind == ACTION_LINK && record.payload.isNotEmpty() ->
                    NativeAction.Kind.Link(record.payload)
                record.actionKind == ACTION_NOTE && record.payload.isNotEmpty() ->
                    NativeAction.Kind.Note(record.payload)
                else -> return@mapValues null
            }
            if (
                actionId == 0uL || actionId in invalidActionIds ||
                record.documentVersion == 0uL
            ) {
                return@mapValues null
            }
            NativeAction(
                sourceGeneration = installed.sourceGeneration,
                documentVersion = record.documentVersion,
                actionId = actionId,
                sectionId = record.sectionId,
                sourceStart = record.sourceStart,
                sourceEnd = record.sourceEnd,
                kind = kind,
            )
        }
        return items.map { item ->
            val action = actionsById[item.actionId] ?: return@map null
            action.takeIf {
                item.actionId != 0uL &&
                    item.sectionId.toUInt() == action.sectionId &&
                    item.sourceStart.toUInt() == action.sourceStart &&
                    item.sourceEnd.toUInt() == action.sourceEnd &&
                    ((item.role == KumiNativeRenderer.ACCESSIBILITY_ROLE_LINK &&
                        action.kind is NativeAction.Kind.Link) ||
                        (item.role == KumiNativeRenderer.ACCESSIBILITY_ROLE_NOTE &&
                            action.kind is NativeAction.Kind.Note))
            }
        }
    }

    private fun isAccessibilityBuildCurrent(
        buildGeneration: Long,
        buildInstalledLayout: InstalledLayout?,
        buildVisibleRect: Rect,
    ): Boolean = accessibilityCacheGeneration == buildGeneration &&
        installedLayout === buildInstalledLayout &&
        accessibilityVisibleRect == buildVisibleRect

    private fun captureAccessibilitySnapshotToken() = AccessibilitySnapshotToken(
        accessibilityCacheGeneration,
        installedLayout,
        accessibilityVirtualIdsByKey,
        accessibilityCachedNodesByVirtualId,
        accessibilityInteractionState,
    )

    private fun isAccessibilitySnapshotCurrent(token: AccessibilitySnapshotToken): Boolean =
        accessibilityCacheGeneration == token.cacheGeneration &&
            installedLayout === token.installedLayout &&
            accessibilityVirtualIdsByKey === token.virtualIdsByKey &&
            accessibilityCachedNodesByVirtualId === token.nodesByVirtualId &&
            accessibilityInteractionState === token.interactionState

    private fun isCurrentAccessibilityNode(
        token: AccessibilitySnapshotToken,
        virtualId: Int,
        node: AccessibilityCachedNode,
    ): Boolean = isAccessibilitySnapshotCurrent(token) &&
        token.nodesByVirtualId[virtualId] === node &&
        token.virtualIdsByKey[node.key] == virtualId

    private fun stopVirtualAccessibilityTree(
        oldItemsByVirtualId: Map<Int, KumiNativeRenderer.AccessibilityItem>,
    ) {
        accessibilityVirtualTreeStopped = true
        val cleanupFailure = clearAccessibilityFocusAndHover(oldItemsByVirtualId)
        accessibilityFocusedVirtualId = View.NO_ID
        hoveredVirtualId = View.NO_ID
        accessibilityItems = emptyList()
        accessibilityVirtualIds = emptyList()
        accessibilityItemsByVirtualId = emptyMap()
        accessibilityVirtualIdsByKey = emptyMap()
        accessibilityCachedNodesByVirtualId = emptyMap()
        accessibilityItemsDirty = false
        accessibilityItemsBuildInProgress = false
        cleanupFailure?.let { throw it }
    }

    private fun recordVisibleRect(rect: Rect, notifySubtree: Boolean) {
        recordVisibleRect(rect.left, rect.top, rect.right, rect.bottom, notifySubtree)
    }

    private fun recordVisibleRect(
        left: Int,
        top: Int,
        right: Int,
        bottom: Int,
        notifySubtree: Boolean,
    ) {
        if (
            accessibilityVisibleRect.left == left &&
                accessibilityVisibleRect.top == top &&
                accessibilityVisibleRect.right == right &&
                accessibilityVisibleRect.bottom == bottom
        ) {
            return
        }

        accessibilityVisibleRect.set(left, top, right, bottom)
        accessibilityCacheGeneration += 1
        accessibilityItemsDirty = !accessibilityVirtualTreeStopped
        if (notifySubtree) {
            sendSubtreeChangedEvent()
        }
    }

    private fun virtualIdAt(x: Float, y: Float): Int {
        val logicalX = x / displayDensity
        val logicalY = y / displayDensity
        val index = accessibilityItems.indexOfFirst { item ->
            logicalX >= item.x && logicalX < item.x + item.width &&
                logicalY >= item.y && logicalY < item.y + item.height
        }
        return accessibilityVirtualIds.getOrNull(index) ?: View.NO_ID
    }

    private fun updateHoveredVirtualId(virtualId: Int): Boolean {
        if (hoveredVirtualId == virtualId) {
            return true
        }
        var snapshot = captureAccessibilitySnapshotToken()
        val previous = hoveredVirtualId
        if (previous != View.NO_ID) {
            val previousNode = snapshot.nodesByVirtualId[previous] ?: return false
            if (!isCurrentAccessibilityNode(snapshot, previous, previousNode)) {
                return false
            }
            hoveredVirtualId = View.NO_ID
            snapshot = captureAccessibilitySnapshotToken()
            if (!isCurrentAccessibilityNode(snapshot, previous, previousNode)) {
                return false
            }
            sendVirtualAccessibilityEvent(
                previous,
                AccessibilityEvent.TYPE_VIEW_HOVER_EXIT,
                previousNode.item,
            )
            if (!isAccessibilitySnapshotCurrent(snapshot)) {
                return false
            }
        }
        if (virtualId != View.NO_ID) {
            val nextNode = snapshot.nodesByVirtualId[virtualId] ?: return false
            if (!isCurrentAccessibilityNode(snapshot, virtualId, nextNode)) {
                return false
            }
            hoveredVirtualId = virtualId
            snapshot = captureAccessibilitySnapshotToken()
            if (!isCurrentAccessibilityNode(snapshot, virtualId, nextNode)) {
                return false
            }
            sendVirtualAccessibilityEvent(
                virtualId,
                AccessibilityEvent.TYPE_VIEW_HOVER_ENTER,
                nextNode.item,
            )
            if (!isCurrentAccessibilityNode(snapshot, virtualId, nextNode)) {
                if (
                    hoveredVirtualId == virtualId &&
                    accessibilityVirtualIdsByKey[nextNode.key] != virtualId
                ) {
                    hoveredVirtualId = View.NO_ID
                }
                return false
            }
        }
        return true
    }

    private fun clearAccessibilityFocusAndHover(
        itemsByVirtualId: Map<Int, KumiNativeRenderer.AccessibilityItem>,
    ): Throwable? {
        val snapshot = captureAccessibilitySnapshotToken()
        var cleanupFailure: Throwable? = null
        if (accessibilityFocusedVirtualId != View.NO_ID) {
            val focusedId = accessibilityFocusedVirtualId
            val focusedNode = snapshot.nodesByVirtualId[focusedId]
            if (focusedNode != null && isCurrentAccessibilityNode(snapshot, focusedId, focusedNode)) {
                cleanupFailure = captureFailure(cleanupFailure) {
                    sendVirtualAccessibilityEvent(
                        focusedId,
                        AccessibilityEvent.TYPE_VIEW_ACCESSIBILITY_FOCUS_CLEARED,
                        itemsByVirtualId[focusedId],
                    )
                }
            }
        }
        if (hoveredVirtualId != View.NO_ID && isAccessibilitySnapshotCurrent(snapshot)) {
            val hoveredId = hoveredVirtualId
            val hoveredNode = snapshot.nodesByVirtualId[hoveredId]
            if (hoveredNode != null && isCurrentAccessibilityNode(snapshot, hoveredId, hoveredNode)) {
                cleanupFailure = captureFailure(cleanupFailure) {
                    sendVirtualAccessibilityEvent(
                        hoveredId,
                        AccessibilityEvent.TYPE_VIEW_HOVER_EXIT,
                        itemsByVirtualId[hoveredId],
                    )
                }
            }
        }
        return cleanupFailure
    }

    private fun sendSubtreeChangedEvent() {
        sendAccessibilityEvent(
            AccessibilityEvent.TYPE_WINDOW_CONTENT_CHANGED,
            View.NO_ID,
            AccessibilityEvent.CONTENT_CHANGE_TYPE_SUBTREE,
            null,
        )
    }

    private fun sendVirtualAccessibilityEvent(
        virtualId: Int,
        eventType: Int,
        item: KumiNativeRenderer.AccessibilityItem?,
    ) {
        if (item == null) {
            return
        }
        sendAccessibilityEvent(eventType, virtualId, 0, item)
    }

    private fun sendAccessibilityEvent(
        eventType: Int,
        virtualId: Int,
        contentChangeTypes: Int,
        item: KumiNativeRenderer.AccessibilityItem?,
    ) {
        if (accessibilityEventSink.isEnabled) {
            accessibilityEventSink.send(eventType, virtualId, contentChangeTypes, item)
        }
    }

    private fun accessibilityClassName(role: Int): String = when (role) {
        KumiNativeRenderer.ACCESSIBILITY_ROLE_LINK -> "android.widget.TextView"
        KumiNativeRenderer.ACCESSIBILITY_ROLE_IMAGE -> "android.widget.ImageView"
        KumiNativeRenderer.ACCESSIBILITY_ROLE_NOTE -> "android.widget.Button"
        else -> "android.widget.TextView"
    }

    private inner class KumiAccessibilityNodeProvider : AccessibilityNodeProvider() {
        override fun createAccessibilityNodeInfo(virtualViewId: Int): AccessibilityNodeInfo? {
            ensureAccessibilityItemsCurrent()
            if (virtualViewId == View.NO_ID) {
                return AccessibilityNodeInfo.obtain(this@KumiNativeTextView).apply {
                    className = KumiNativeTextView::class.java.name
                    for (virtualId in accessibilityVirtualIds) {
                        addChild(this@KumiNativeTextView, virtualId)
                    }
                }
            }
            val item = accessibilityItemsByVirtualId[virtualViewId] ?: return null
            val cachedNode = accessibilityCachedNodesByVirtualId[virtualViewId] ?: return null
            return AccessibilityNodeInfo.obtain().apply {
                setSource(this@KumiNativeTextView, virtualViewId)
                setParent(this@KumiNativeTextView)
                packageName = context.packageName
                className = accessibilityClassName(item.role)
                if (item.role == KumiNativeRenderer.ACCESSIBILITY_ROLE_IMAGE) {
                    contentDescription = item.label
                } else {
                    text = item.label
                }
                isEnabled = true
                isFocusable = true
                isClickable = cachedNode.action != null
                isVisibleToUser = isItemVisible(item)
                isAccessibilityFocused = accessibilityFocusedVirtualId == virtualViewId
                val boundsInParent = itemBounds(item)
                setBoundsInParent(boundsInParent)
                setBoundsInScreen(itemBoundsInScreen(boundsInParent))
                if (isAccessibilityFocused) {
                    addAction(AccessibilityNodeInfo.ACTION_CLEAR_ACCESSIBILITY_FOCUS)
                } else {
                    addAction(AccessibilityNodeInfo.ACTION_ACCESSIBILITY_FOCUS)
                }
                if (cachedNode.action != null) {
                    addAction(AccessibilityNodeInfo.ACTION_CLICK)
                }
            }
        }

        override fun performAction(virtualViewId: Int, action: Int, arguments: Bundle?): Boolean {
            if (virtualViewId == View.NO_ID) {
                return this@KumiNativeTextView.performAccessibilityAction(action, arguments)
            }
            ensureAccessibilityItemsCurrent()
            if (accessibilityCachedNodesByVirtualId[virtualViewId] == null) {
                return false
            }
            return when (action) {
                AccessibilityNodeInfo.ACTION_ACCESSIBILITY_FOCUS ->
                    performAccessibilityFocus(virtualViewId)

                AccessibilityNodeInfo.ACTION_CLEAR_ACCESSIBILITY_FOCUS ->
                    clearAccessibilityFocus(virtualViewId)

                AccessibilityNodeInfo.ACTION_CLICK -> performAccessibilityClick(virtualViewId)

                else -> false
            }
        }

        private fun performAccessibilityFocus(virtualViewId: Int): Boolean {
            if (accessibilityFocusedVirtualId == virtualViewId) {
                return false
            }
            var snapshot = captureAccessibilitySnapshotToken()
            val targetNode = snapshot.nodesByVirtualId[virtualViewId] ?: return false
            if (!isCurrentAccessibilityNode(snapshot, virtualViewId, targetNode)) {
                return false
            }
            val previous = accessibilityFocusedVirtualId
            if (previous != View.NO_ID) {
                val previousNode = snapshot.nodesByVirtualId[previous] ?: return false
                if (!isCurrentAccessibilityNode(snapshot, previous, previousNode)) {
                    return false
                }
                accessibilityFocusedVirtualId = View.NO_ID
                snapshot = captureAccessibilitySnapshotToken()
                if (!isCurrentAccessibilityNode(snapshot, previous, previousNode) ||
                    !isCurrentAccessibilityNode(snapshot, virtualViewId, targetNode)
                ) {
                    return false
                }
                sendVirtualAccessibilityEvent(
                    previous,
                    AccessibilityEvent.TYPE_VIEW_ACCESSIBILITY_FOCUS_CLEARED,
                    previousNode.item,
                )
                if (!isCurrentAccessibilityNode(snapshot, virtualViewId, targetNode)) {
                    return false
                }
            }
            if (!isCurrentAccessibilityNode(snapshot, virtualViewId, targetNode)) {
                return false
            }
            accessibilityFocusedVirtualId = virtualViewId
            snapshot = captureAccessibilitySnapshotToken()
            if (!isCurrentAccessibilityNode(snapshot, virtualViewId, targetNode)) {
                return false
            }
            invalidate()
            sendVirtualAccessibilityEvent(
                virtualViewId,
                AccessibilityEvent.TYPE_VIEW_ACCESSIBILITY_FOCUSED,
                targetNode.item,
            )
            if (!isCurrentAccessibilityNode(snapshot, virtualViewId, targetNode)) {
                if (
                    accessibilityFocusedVirtualId == virtualViewId &&
                    accessibilityVirtualIdsByKey[targetNode.key] != virtualViewId
                ) {
                    accessibilityFocusedVirtualId = View.NO_ID
                }
                return false
            }
            return true
        }

        private fun clearAccessibilityFocus(virtualViewId: Int): Boolean {
            if (accessibilityFocusedVirtualId != virtualViewId) {
                return false
            }
            var snapshot = captureAccessibilitySnapshotToken()
            val node = snapshot.nodesByVirtualId[virtualViewId] ?: return false
            if (!isCurrentAccessibilityNode(snapshot, virtualViewId, node)) {
                return false
            }
            accessibilityFocusedVirtualId = View.NO_ID
            snapshot = captureAccessibilitySnapshotToken()
            if (!isCurrentAccessibilityNode(snapshot, virtualViewId, node)) {
                return false
            }
            invalidate()
            sendVirtualAccessibilityEvent(
                virtualViewId,
                AccessibilityEvent.TYPE_VIEW_ACCESSIBILITY_FOCUS_CLEARED,
                node.item,
            )
            return isCurrentAccessibilityNode(snapshot, virtualViewId, node)
        }

        private fun performAccessibilityClick(virtualViewId: Int): Boolean {
            val cachedNode = accessibilityCachedNodesByVirtualId[virtualViewId] ?: return false
            val action = cachedNode.action ?: return false
            val installed = installedLayout ?: return false
            if (
                cachedNode.key.layoutGeneration != installed.layoutGeneration ||
                    accessibilityVirtualIdsByKey[cachedNode.key] != virtualViewId ||
                    action.sourceGeneration != installed.sourceGeneration ||
                    sourceGeneration.value != installed.sourceGeneration ||
                    layoutGeneration.value != installed.layoutGeneration
            ) {
                return false
            }
            val callback = actionHandler ?: return false
            val accepted = callback(action)
            if (!accepted) {
                return false
            }
            if (
                installedLayout !== installed ||
                    accessibilityCachedNodesByVirtualId[virtualViewId] !== cachedNode ||
                    accessibilityVirtualIdsByKey[cachedNode.key] != virtualViewId ||
                    sourceGeneration.value != installed.sourceGeneration ||
                    layoutGeneration.value != installed.layoutGeneration
            ) {
                return false
            }
            val eventSnapshot = captureAccessibilitySnapshotToken()
            if (!isCurrentAccessibilityNode(eventSnapshot, virtualViewId, cachedNode)) {
                return false
            }
            sendVirtualAccessibilityEvent(
                virtualViewId,
                AccessibilityEvent.TYPE_VIEW_CLICKED,
                cachedNode.item,
            )
            return isCurrentAccessibilityNode(
                eventSnapshot,
                virtualViewId,
                cachedNode,
            )
        }

        override fun findFocus(focus: Int): AccessibilityNodeInfo? {
            ensureAccessibilityItemsCurrent()
            if (focus != AccessibilityNodeInfo.FOCUS_ACCESSIBILITY) {
                return null
            }
            if (accessibilityFocusedVirtualId == View.NO_ID) {
                return null
            }
            return createAccessibilityNodeInfo(accessibilityFocusedVirtualId)
        }
    }

    private inner class FrameworkAccessibilityEventSink : AccessibilityEventSink {
        private val manager: AccessibilityManager
            get() = context.getSystemService(AccessibilityManager::class.java)

        override val isEnabled: Boolean
            get() = manager.isEnabled
        override val isTouchExplorationEnabled: Boolean
            get() = manager.isTouchExplorationEnabled

        override fun send(
            eventType: Int,
            virtualId: Int,
            contentChangeTypes: Int,
            item: KumiNativeRenderer.AccessibilityItem?,
        ) {
            val event = AccessibilityEvent.obtain(eventType)
            event.packageName = context.packageName
            event.className = item?.let { accessibilityClassName(it.role) }
                ?: KumiNativeTextView::class.java.name
            event.contentChangeTypes = contentChangeTypes
            if (virtualId == View.NO_ID) {
                event.setSource(this@KumiNativeTextView)
            } else {
                event.setSource(this@KumiNativeTextView, virtualId)
            }
            parent?.requestSendAccessibilityEvent(this@KumiNativeTextView, event)
        }
    }

    private fun itemBounds(item: KumiNativeRenderer.AccessibilityItem): Rect = Rect(
        (item.x * displayDensity).toInt(),
        (item.y * displayDensity).toInt(),
        ceil((item.x + item.width) * displayDensity).toInt(),
        ceil((item.y + item.height) * displayDensity).toInt(),
    )

    private fun itemBoundsInScreen(boundsInParent: Rect): Rect {
        val location = IntArray(2)
        getLocationOnScreen(location)
        return Rect(boundsInParent).apply {
            offset(location[0] - scrollX, location[1] - scrollY)
        }
    }

    private fun isItemVisible(item: KumiNativeRenderer.AccessibilityItem): Boolean =
        Rect.intersects(itemBounds(item), accessibilityVisibleRect)

    private companion object {
        const val WRITING_MODE_VERTICAL_RL = 1
        const val INLINE_ATOM_TATE_CHU_YOKO = 1
        const val MAX_VERTICAL_LAYOUT_CACHE_ENTRIES = 512
        val NEARBY = listOf(8f, 16f).flatMap { listOf(0f to -it, 0f to it, -it to 0f, it to 0f) }
    }
}

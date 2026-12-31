package dev.kumi.sample

import android.content.Intent
import android.graphics.Bitmap
import android.graphics.Canvas
import android.graphics.Color
import android.graphics.PointF
import android.graphics.Rect
import android.graphics.RectF
import android.view.MotionEvent
import android.view.View
import android.view.ViewConfiguration
import android.view.accessibility.AccessibilityEvent
import android.view.accessibility.AccessibilityNodeInfo
import android.widget.FrameLayout
import android.widget.ScrollView
import androidx.test.core.app.ActivityScenario
import androidx.test.core.app.ApplicationProvider
import androidx.test.ext.junit.runners.AndroidJUnit4
import androidx.test.platform.app.InstrumentationRegistry
import org.junit.Assert.assertEquals
import org.junit.Assert.assertNotEquals
import org.junit.Assert.assertTrue
import org.junit.Test
import org.junit.runner.RunWith
import kotlin.math.abs

@RunWith(AndroidJUnit4::class)
class KumiNativeRendererUsageSmokeTest {
    private data class ActionFixture(
        val xhtml: String,
        val source: String,
        val role: Int,
        val kind: NativeAction.Kind,
    )

    private data class ExpectedSourceRange(
        val first: Int,
        val last: Int,
    )

    @Test
    fun nativeActionPreservesUnsignedJniBitsAndDecodedPayload() {
        val renderer = KumiNativeRendererSample()
        val target = "https://例.example/😀\u0000x"

        val action = renderer.nativeActionFromJni(
            sourceGenerationBits = Long.MIN_VALUE,
            documentVersionBits = -1L,
            actionIdBits = -1L,
            sectionIdBits = -1,
            sourceStartBits = 0,
            sourceEndBits = 4,
            actionKind = ACTION_LINK,
            payload = target,
        )

        assertEquals(0x8000000000000000UL, action.sourceGeneration)
        assertEquals(ULong.MAX_VALUE, action.documentVersion)
        assertEquals(ULong.MAX_VALUE, action.actionId)
        assertEquals(UInt.MAX_VALUE, action.sectionId)
        assertEquals(0u, action.sourceStart)
        assertEquals(4u, action.sourceEnd)
        assertEquals(NativeAction.Kind.Link(target), action.kind)
    }

    @Test
    fun checkedUnsignedCounterIssuesMaxOnceThenPermanentlyExhausts() {
        val counter = CheckedULongCounter(ULong.MAX_VALUE - 1uL)

        assertEquals(ULong.MAX_VALUE, counter.advance())
        assertEquals(null, counter.advance())
        assertTrue(counter.exhausted)
        assertEquals(null, counter.advance())
        assertEquals(ULong.MAX_VALUE, counter.value)
    }

    @Test
    fun coordinateModesApplyViewportOriginExactlyOnce() {
        val local = PointF(7f, 11f)
        val origin = PointF(100f, 200f)

        assertEquals(
            PointF(7f, 11f),
            nativeDocumentPoint(local, origin, NativeContentCoordinateMode.DocumentChild),
        )
        assertEquals(
            PointF(107f, 211f),
            nativeDocumentPoint(local, origin, NativeContentCoordinateMode.ViewportTranslated),
        )
    }

    @Test
    fun debugNativeUnsignedRoundTripAndCandidateOrderingAreBitExact() {
        val renderer = KumiNativeRendererSample()

        assertEquals(Long.MIN_VALUE.toULong(), renderer.debugRoundTripU64(Long.MIN_VALUE).toULong())
        assertEquals(ULong.MAX_VALUE, renderer.debugRoundTripU64(-1L).toULong())
        assertEquals(
            3,
            renderer.debugSelectActionCandidate(
                floatArrayOf(1f, 1f, Float.NaN, 4f, 4f, Float.POSITIVE_INFINITY),
                intArrayOf(0, ACTION_LINK, ACTION_NOTE, ACTION_NOTE, ACTION_LINK, ACTION_LINK),
                intArrayOf(1, 0, 1, 1, 1, 1),
            ),
        )
    }

    @Test
    fun nativeLinkNoteAndLinkedImageTapsDispatchExactActionsOnce() {
        val instrumentation = InstrumentationRegistry.getInstrumentation()
        val context = ApplicationProvider.getApplicationContext<android.content.Context>()
        val intent = Intent(context, KumiNativeDemoActivity::class.java).apply {
            putExtra(KumiNativeDemoActivity.GOLDEN_CAPTURE_EXTRA, true)
        }
        ActivityScenario.launch<KumiNativeDemoActivity>(intent).use { scenario ->
            scenario.onActivity { activity ->
                val view = activity.scrollView.textView
                layoutView(activity.scrollView, 720, 1280)
                val cases = listOf(
                    ActionFixture(
                        xhtml = "<html><body><p><a href=\"https://example.com/text\">link</a></p></body></html>",
                        source = "<a href=\"https://example.com/text\">link</a>",
                        role = KumiNativeRendererSample.ACCESSIBILITY_ROLE_LINK,
                        kind = NativeAction.Kind.Link("https://example.com/text"),
                    ),
                    ActionFixture(
                        xhtml = "<html><body><p><a data-kumi-noteref=\"note-7\">*</a></p></body></html>",
                        source = "<a data-kumi-noteref=\"note-7\">*</a>",
                        role = KumiNativeRendererSample.ACCESSIBILITY_ROLE_NOTE,
                        kind = NativeAction.Kind.Note("note-7"),
                    ),
                    ActionFixture(
                        xhtml = "<html><body><p><a href=\"https://example.com/image\"><img src=\"linked.png\" width=\"24\" height=\"24\"/></a></p></body></html>",
                        source = "<a href=\"https://example.com/image\"><img src=\"linked.png\" width=\"24\" height=\"24\"/></a>",
                        role = KumiNativeRendererSample.ACCESSIBILITY_ROLE_LINK,
                        kind = NativeAction.Kind.Link("https://example.com/image"),
                    ),
                )

                cases.forEachIndexed { index, fixture ->
                    activity.scrollView.setXhtml(fixture.xhtml)
                    layoutView(activity.scrollView, 720, 1280)
                    val items = view.nativeAccessibilityItems
                    val item = items.firstOrNull { it.role == fixture.role }
                        ?: error("action fixture $index has roles ${items.map { it.role }}")
                    val expectedRange = sourceRange(fixture.xhtml, fixture.source)
                    val expected = NativeAction(
                        sourceGeneration = (index + 1).toULong(),
                        documentVersion = 1uL,
                        actionId = 1uL,
                        sectionId = 0u,
                        sourceStart = expectedRange.first.toUInt(),
                        sourceEnd = expectedRange.last.toUInt(),
                        kind = fixture.kind,
                    )
                    val received = mutableListOf<NativeAction>()
                    view.onAction = { action ->
                        received += action
                        true
                    }

                    val eventTime = android.os.SystemClock.uptimeMillis()
                    val x = (item.x + item.width / 2f) * activity.resources.displayMetrics.density
                    val y = (item.y + item.height / 2f) * activity.resources.displayMetrics.density
                    assertTrue(view.onTouchEvent(MotionEvent.obtain(eventTime, eventTime, MotionEvent.ACTION_DOWN, x, y, 0)))
                    assertTrue(view.onTouchEvent(MotionEvent.obtain(eventTime, eventTime + 1, MotionEvent.ACTION_UP, x, y, 0)))
                    assertEquals(listOf(expected), received)
                }
            }
            instrumentation.waitForIdleSync()
        }
    }

    @Test
    fun dispatchHonorsCallbackResultStalenessAndReentrantSourceReplacement() {
        val context = ApplicationProvider.getApplicationContext<android.content.Context>()
        val view = KumiNativeTextView(context)
        layoutView(view, 360, 720)
        view.setXhtml("<p><a href=\"https://example.com/old\">old</a></p>")
        val action = NativeAction(
            view.sourceGenerationValue,
            1uL,
            7uL,
            0u,
            0u,
            3u,
            NativeAction.Kind.Link("https://example.com/old"),
        )
        val currentLayout = view.layoutGenerationValue
        var queryCount = 0
        view.actionQuery = { _, _, _, _, _, _ ->
            queryCount += 1
            NativeResolvedAction(action, currentLayout)
        }

        assertEquals(false, view.dispatchActionAt(0f, 0f, NativeContentCoordinateMode.DocumentChild))
        view.onAction = { false }
        assertEquals(false, view.dispatchActionAt(0f, 0f, NativeContentCoordinateMode.DocumentChild))
        var callbackCount = 0
        view.onAction = { received ->
            callbackCount += 1
            assertEquals(action, received)
            view.setPlainText("replacement")
            true
        }
        assertEquals(true, view.dispatchActionAt(0f, 0f, NativeContentCoordinateMode.DocumentChild))
        assertEquals(1, callbackCount)
        assertEquals(2, queryCount)

        view.onAction = {
            callbackCount += 1
            true
        }
        assertEquals(false, view.dispatchActionAt(0f, 0f, NativeContentCoordinateMode.DocumentChild))
        assertEquals(1, callbackCount)

        val currentSource = view.sourceGenerationValue
        view.actionQuery = { _, _, _, _, _, _ ->
            NativeResolvedAction(action.copy(sourceGeneration = currentSource), currentLayout)
        }
        assertEquals(false, view.dispatchActionAt(0f, 0f, NativeContentCoordinateMode.DocumentChild))
        assertEquals(1, callbackCount)
    }

    @Test
    fun generationsAdvanceByOwnershipAndExhaustionClearsActionState() {
        val context = ApplicationProvider.getApplicationContext<android.content.Context>()
        val view = KumiNativeTextView(context)
        layoutView(view, 360, 720)
        view.setPlainText("first")
        val initialSource = view.sourceGenerationValue
        val initialLayout = view.layoutGenerationValue

        view.relayoutForViewport(320, 720)
        assertEquals(initialSource, view.sourceGenerationValue)
        assertTrue(view.layoutGenerationValue > initialLayout)
        val viewportLayout = view.layoutGenerationValue
        view.setPlainText("changed")
        assertTrue(view.sourceGenerationValue > initialSource)
        assertTrue(view.layoutGenerationValue > viewportLayout)
        val unchangedSource = view.sourceGenerationValue
        val unchangedLayout = view.layoutGenerationValue
        view.setPlainText("changed")
        assertEquals(unchangedSource, view.sourceGenerationValue)
        assertEquals(unchangedLayout, view.layoutGenerationValue)

        val exhausted = KumiNativeTextView(
            context,
            CheckedULongCounter(ULong.MAX_VALUE - 1uL),
            CheckedULongCounter(ULong.MAX_VALUE - 1uL),
        )
        layoutView(exhausted, 360, 720)
        exhausted.setPlainText("last")
        assertEquals(ULong.MAX_VALUE, exhausted.sourceGenerationValue)
        assertEquals(ULong.MAX_VALUE, exhausted.layoutGenerationValue)
        exhausted.onAction = { true }
        exhausted.setPlainText("overflow")
        assertTrue(exhausted.sourceGenerationExhausted)
        assertTrue(exhausted.layoutHandleIsEmpty)
        assertEquals(false, exhausted.dispatchActionAt(0f, 0f, NativeContentCoordinateMode.DocumentChild))

        val layoutExhausted = KumiNativeTextView(
            context,
            CheckedULongCounter(),
            CheckedULongCounter(ULong.MAX_VALUE - 1uL),
        )
        layoutView(layoutExhausted, 360, 720)
        layoutExhausted.setPlainText("last layout")
        layoutExhausted.relayoutForViewport(320, 720)
        assertTrue(layoutExhausted.layoutGenerationExhausted)
        assertTrue(layoutExhausted.layoutHandleIsEmpty)
    }

    @Test
    fun cleanupEventReentrantActionDispatchCannotQueryRetiringLayout() {
        val fixture =
            "<html><body><p><a href=\"https://example.com/old\">old</a></p></body></html>"
        withFixtureView(fixture) { view ->
            val sink = RecordingAccessibilityEventSink()
            view.accessibilityEventSink = sink
            focusAndHoverFirstItem(view)
            sink.events.clear()
            var queryCount = 0
            var callbackCount = 0
            val reentrantResults = mutableListOf<Boolean>()
            view.actionQuery = { _, _, _, _, _, _ ->
                queryCount += 1
                NativeResolvedAction(
                    NativeAction(
                        sourceGeneration = view.sourceGenerationValue,
                        documentVersion = 1uL,
                        actionId = 1uL,
                        sectionId = 0u,
                        sourceStart = 0u,
                        sourceEnd = 1u,
                        kind = NativeAction.Kind.Link("https://example.com/old"),
                    ),
                    view.layoutGenerationValue,
                )
            }
            view.onAction = {
                callbackCount += 1
                true
            }
            sink.onEvent = { event ->
                if (
                    event.eventType == AccessibilityEvent.TYPE_VIEW_ACCESSIBILITY_FOCUS_CLEARED ||
                    event.eventType == AccessibilityEvent.TYPE_VIEW_HOVER_EXIT
                ) {
                    reentrantResults += view.dispatchActionAt(
                        1f,
                        1f,
                        NativeContentCoordinateMode.DocumentChild,
                    )
                }
            }

            view.setXhtml(
                "<html><body><p><a href=\"https://example.com/new\">new</a></p></body></html>",
            )

            assertEquals(listOf(false, false), reentrantResults)
            assertEquals(0, queryCount)
            assertEquals(0, callbackCount)
        }
    }

    @Test
    fun sameSourceRebuildsAfterDetachAndAgainOnAttachWithoutSourceAdvance() {
        val context = ApplicationProvider.getApplicationContext<android.content.Context>()
        val intent = Intent(context, KumiNativeDemoActivity::class.java).apply {
            putExtra(KumiNativeDemoActivity.GOLDEN_CAPTURE_EXTRA, true)
        }
        ActivityScenario.launch<KumiNativeDemoActivity>(intent).use { scenario ->
            scenario.onActivity { activity ->
                val scrollView = activity.scrollView
                val view = scrollView.textView
                val fixture =
                    "<html><body><p><a href=\"https://example.com/rebuild\">rebuild</a></p></body></html>"
                layoutView(scrollView, 720, 1280)
                scrollView.setXhtml(fixture)
                layoutView(scrollView, 720, 1280)
                val sourceGeneration = view.sourceGenerationValue
                val initialLayoutGeneration = view.layoutGenerationValue
                val layoutParams = view.layoutParams

                scrollView.removeView(view)
                assertTrue(view.layoutHandleIsEmpty)
                view.setXhtml(fixture)
                assertEquals(sourceGeneration, view.sourceGenerationValue)
                assertTrue(view.layoutGenerationValue > initialLayoutGeneration)
                assertTrue(!view.layoutHandleIsEmpty)

                scrollView.addView(view, layoutParams)
                layoutView(scrollView, 720, 1280)
                val rebuiltBySetterGeneration = view.layoutGenerationValue
                scrollView.removeView(view)
                assertTrue(view.layoutHandleIsEmpty)
                scrollView.addView(view, layoutParams)
                layoutView(scrollView, 720, 1280)

                assertEquals(sourceGeneration, view.sourceGenerationValue)
                assertTrue(view.layoutGenerationValue > rebuiltBySetterGeneration)
                assertTrue(!view.layoutHandleIsEmpty)
            }
        }
    }

    @Test
    fun explicitDocumentChildModeSurvivesIntermediateContainerWithoutDoubleOrigin() {
        val context = ApplicationProvider.getApplicationContext<android.content.Context>()
        val intent = Intent(context, KumiNativeDemoActivity::class.java).apply {
            putExtra(KumiNativeDemoActivity.GOLDEN_CAPTURE_EXTRA, true)
        }
        ActivityScenario.launch<KumiNativeDemoActivity>(intent).use { scenario ->
            scenario.onActivity { activity ->
                val scrollView = ScrollView(activity)
                val intermediate = FrameLayout(activity)
                val view = KumiNativeTextView(activity)
                assertEquals(
                    NativeContentCoordinateMode.DocumentChild,
                    KumiNativeScrollView(activity).textView.contentCoordinateMode,
                )
                assertEquals(
                    NativeContentCoordinateMode.ViewportTranslated,
                    view.contentCoordinateMode,
                )
                view.contentCoordinateMode = NativeContentCoordinateMode.DocumentChild
                intermediate.addView(
                    view,
                    FrameLayout.LayoutParams(
                        FrameLayout.LayoutParams.MATCH_PARENT,
                        FrameLayout.LayoutParams.WRAP_CONTENT,
                    ),
                )
                scrollView.addView(
                    intermediate,
                    FrameLayout.LayoutParams(
                        FrameLayout.LayoutParams.MATCH_PARENT,
                        FrameLayout.LayoutParams.WRAP_CONTENT,
                    ),
                )
                activity.setContentView(scrollView)
                layoutView(scrollView, 720, 1000)
                view.setXhtml(KumiNativeRendererSample.longXhtmlFixture(repetitions = 80))
                view.relayoutForViewport(720, 1000)
                view.layoutParams.height = view.contentHeight
                intermediate.layoutParams.height = view.contentHeight
                layoutView(scrollView, 720, 1000)
                val stableLayoutGeneration = view.layoutGenerationValue
                view.contentCoordinateMode = NativeContentCoordinateMode.DocumentChild
                assertEquals(stableLayoutGeneration, view.layoutGenerationValue)

                val maximumScroll = (view.contentHeight - scrollView.height).coerceAtLeast(0)
                assertTrue("fixture did not create a document viewport", maximumScroll > 0)
                scrollView.scrollTo(0, maximumScroll)
                var queriedDocumentY = Float.NaN
                var queriedViewportTop = Float.NaN
                view.actionQuery = { _, _, documentY, viewport, _, _ ->
                    queriedDocumentY = documentY
                    queriedViewportTop = viewport.top
                    NativeResolvedAction(
                        NativeAction(
                            sourceGeneration = view.sourceGenerationValue,
                            documentVersion = 1uL,
                            actionId = 1uL,
                            sectionId = 0u,
                            sourceStart = 0u,
                            sourceEnd = 1u,
                            kind = NativeAction.Kind.Link("https://example.com/document"),
                        ),
                        view.layoutGenerationValue,
                    )
                }
                view.onAction = { true }
                val density = activity.resources.displayMetrics.density
                val documentY = maximumScroll + 10f
                val time = android.os.SystemClock.uptimeMillis()
                assertTrue(
                    view.onTouchEvent(
                        MotionEvent.obtain(time, time, MotionEvent.ACTION_DOWN, 10f, documentY, 0),
                    ),
                )
                assertTrue(
                    view.onTouchEvent(
                        MotionEvent.obtain(time, time + 1, MotionEvent.ACTION_UP, 10f, documentY, 0),
                    ),
                )

                assertTrue(queriedViewportTop > 0f)
                assertEquals(documentY / density, queriedDocumentY)
            }
        }
    }

    @Test
    fun multiTouchPermanentlyCancelsTapAndParentRemainsScrollable() {
        val context = ApplicationProvider.getApplicationContext<android.content.Context>()
        val intent = Intent(context, KumiNativeDemoActivity::class.java).apply {
            putExtra(KumiNativeDemoActivity.GOLDEN_CAPTURE_EXTRA, true)
        }
        ActivityScenario.launch<KumiNativeDemoActivity>(intent).use { scenario ->
            scenario.onActivity { activity ->
                val scrollView = activity.scrollView
                val view = scrollView.textView
                layoutView(scrollView, 720, 1000)
                scrollView.setXhtml(KumiNativeRendererSample.longXhtmlFixture(repetitions = 80))
                layoutView(scrollView, 720, 1000)
                var callbackCount = 0
                view.onAction = {
                    callbackCount += 1
                    true
                }
                val initialQueryCount = view.actionQueryInvocationCount
                val downTime = android.os.SystemClock.uptimeMillis()
                val directEvents = listOf(
                    pointerEvent(downTime, downTime, MotionEvent.ACTION_DOWN, 0, 200f to 850f),
                    pointerEvent(
                        downTime,
                        downTime + 1,
                        MotionEvent.ACTION_POINTER_DOWN,
                        1,
                        200f to 850f,
                        240f to 900f,
                    ),
                    pointerEvent(
                        downTime,
                        downTime + 2,
                        MotionEvent.ACTION_POINTER_UP,
                        1,
                        200f to 850f,
                        240f to 900f,
                    ),
                    pointerEvent(downTime, downTime + 3, MotionEvent.ACTION_UP, 0, 200f to 850f),
                )
                try {
                    directEvents.forEach(view::onTouchEvent)
                } finally {
                    directEvents.forEach(MotionEvent::recycle)
                }
                assertEquals(initialQueryCount, view.actionQueryInvocationCount)
                assertEquals(0, callbackCount)

                val parentEvents = listOf(
                    pointerEvent(downTime, downTime + 10, MotionEvent.ACTION_DOWN, 0, 200f to 850f),
                    pointerEvent(
                        downTime,
                        downTime + 20,
                        MotionEvent.ACTION_POINTER_DOWN,
                        1,
                        200f to 850f,
                        240f to 900f,
                    ),
                    pointerEvent(
                        downTime,
                        downTime + 30,
                        MotionEvent.ACTION_MOVE,
                        0,
                        200f to 600f,
                        240f to 650f,
                    ),
                    pointerEvent(
                        downTime,
                        downTime + 40,
                        MotionEvent.ACTION_POINTER_UP,
                        1,
                        200f to 400f,
                        240f to 450f,
                    ),
                    pointerEvent(downTime, downTime + 50, MotionEvent.ACTION_MOVE, 0, 200f to 250f),
                    pointerEvent(downTime, downTime + 60, MotionEvent.ACTION_UP, 0, 200f to 250f),
                )
                try {
                    parentEvents.forEach(scrollView::dispatchTouchEvent)
                } finally {
                    parentEvents.forEach(MotionEvent::recycle)
                }

                assertEquals(0, callbackCount)
                assertTrue("parent did not remain scrollable after multi-touch", scrollView.scrollY > 0)
            }
        }
    }

    @Test
    fun relayoutClearAndFailureInvalidateActiveTapBeforeUp() {
        val context = ApplicationProvider.getApplicationContext<android.content.Context>()
        val intent = Intent(context, KumiNativeDemoActivity::class.java).apply {
            putExtra(KumiNativeDemoActivity.GOLDEN_CAPTURE_EXTRA, true)
        }
        ActivityScenario.launch<KumiNativeDemoActivity>(intent).use { scenario ->
            scenario.onActivity { activity ->
                val scrollView = activity.scrollView
                val view = scrollView.textView
                layoutView(scrollView, 720, 1280)
                var callbackCount = 0
                var clickCount = 0
                view.onAction = {
                    callbackCount += 1
                    true
                }
                view.setOnClickListener {
                    clickCount += 1
                }

                fun startTapOnCurrentLink(time: Long): Pair<Float, Float> {
                    drawView(view)
                    val items = view.nativeAccessibilityItems
                    val item = items.singleOrNull {
                        it.role == KumiNativeRendererSample.ACCESSIBILITY_ROLE_LINK
                    } ?: error("tap fixture has roles ${items.map { it.role }}")
                    val density = context.resources.displayMetrics.density
                    val x = (item.x + item.width / 2f) * density
                    val y = (item.y + item.height / 2f) * density
                    assertTrue(
                        view.onTouchEvent(
                            MotionEvent.obtain(time, time, MotionEvent.ACTION_DOWN, x, y, 0),
                        ),
                    )
                    return x to y
                }

                var time = android.os.SystemClock.uptimeMillis()
                scrollView.setXhtml(
                    "<html><body><p><a href=\"https://example.com/old\">old</a></p></body></html>",
                )
                layoutView(scrollView, 720, 1280)
                var point = startTapOnCurrentLink(time)
                scrollView.setXhtml(
                    "<html><body><p><a href=\"https://example.com/replacement\">replacement</a></p></body></html>",
                )
                assertEquals(
                    false,
                    view.onTouchEvent(
                        MotionEvent.obtain(time, time + 1, MotionEvent.ACTION_UP, point.first, point.second, 0),
                    ),
                )

                time += 10
                layoutView(scrollView, 720, 1280)
                point = startTapOnCurrentLink(time)
                scrollView.setPlainText("")
                assertEquals(
                    false,
                    view.onTouchEvent(
                        MotionEvent.obtain(time, time + 1, MotionEvent.ACTION_UP, point.first, point.second, 0),
                    ),
                )

                time += 10
                scrollView.setXhtml(
                    "<html><body><p><a href=\"https://example.com/failure\">failure</a></p></body></html>",
                )
                layoutView(scrollView, 720, 1280)
                point = startTapOnCurrentLink(time)
                var failure: Throwable? = null
                try {
                    scrollView.setXhtml("<html><body><p>broken</body></html>")
                } catch (error: Throwable) {
                    failure = error
                }
                assertTrue("malformed XHTML did not fail layout", failure != null)
                assertEquals(
                    false,
                    view.onTouchEvent(
                        MotionEvent.obtain(time, time + 1, MotionEvent.ACTION_UP, point.first, point.second, 0),
                    ),
                )
                scrollView.setPlainText("")

                assertEquals(0, view.actionQueryInvocationCount)
                assertEquals(0, callbackCount)
                assertEquals(0, clickCount)
            }
        }
    }

    @Test
    fun realNativeTapAfterScrollBeforeRedrawUsesCurrentViewport() {
        val context = ApplicationProvider.getApplicationContext<android.content.Context>()
        val intent = Intent(context, KumiNativeDemoActivity::class.java).apply {
            putExtra(KumiNativeDemoActivity.GOLDEN_CAPTURE_EXTRA, true)
        }
        ActivityScenario.launch<KumiNativeDemoActivity>(intent).use { scenario ->
            scenario.onActivity { activity ->
                val scrollView = activity.scrollView
                val view = scrollView.textView
                val width = activity.resources.displayMetrics.widthPixels
                val height = activity.resources.displayMetrics.heightPixels
                val body = (0 until 64).joinToString(separator = "") { index ->
                    "<p><a href=\"https://example.com/$index\">viewport-link-$index</a></p>"
                }
                layoutView(scrollView, width, height)
                scrollView.setXhtml("<html><body>$body</body></html>")
                layoutView(scrollView, width, height)
                drawView(view)
                val firstTarget = view.nativeAccessibilityItems
                    .first { it.role == KumiNativeRendererSample.ACCESSIBILITY_ROLE_LINK }
                    .label

                val maximumScroll = (view.contentHeight - scrollView.height).coerceAtLeast(0)
                assertTrue("fixture did not create a second viewport", maximumScroll > 0)
                scrollView.scrollTo(0, maximumScroll)
                val currentItem = view.nativeAccessibilityItems
                    .first { it.role == KumiNativeRendererSample.ACCESSIBILITY_ROLE_LINK }
                assertNotEquals(firstTarget, currentItem.label)

                scrollView.scrollTo(0, 0)
                drawView(view)
                scrollView.scrollTo(0, maximumScroll)

                val received = mutableListOf<NativeAction>()
                view.onAction = { action ->
                    received += action
                    true
                }
                val density = activity.resources.displayMetrics.density
                val x = (currentItem.x + currentItem.width / 2f) * density
                val y = (currentItem.y + currentItem.height / 2f) * density
                val time = android.os.SystemClock.uptimeMillis()
                assertTrue(view.onTouchEvent(MotionEvent.obtain(time, time, MotionEvent.ACTION_DOWN, x, y, 0)))
                assertTrue(view.onTouchEvent(MotionEvent.obtain(time, time + 1, MotionEvent.ACTION_UP, x, y, 0)))

                assertEquals(1, view.actionQueryInvocationCount)
                assertEquals(
                    listOf(NativeAction.Kind.Link("https://example.com/${currentItem.label.removePrefix("viewport-link-")}")),
                    received.map(NativeAction::kind),
                )
            }
        }
    }

    @Test
    fun touchCancellationAndCurrentViewportQueryDoNotDispatchStaleTap() {
        val context = ApplicationProvider.getApplicationContext<android.content.Context>()
        val view = KumiNativeTextView(context)
        layoutView(view, 360, 1200)
        view.setPlainText("touch")
        var callbackCount = 0
        var viewport = RectF()
        val action = NativeAction(
            view.sourceGenerationValue,
            1uL,
            1uL,
            0u,
            0u,
            5u,
            NativeAction.Kind.Link("https://example.com"),
        )
        view.onAction = {
            callbackCount += 1
            true
        }
        view.actionQuery = { _, _, _, currentViewport, _, _ ->
            viewport = RectF(currentViewport)
            NativeResolvedAction(action, view.layoutGenerationValue)
        }

        val time = android.os.SystemClock.uptimeMillis()
        val slop = ViewConfiguration.get(context).scaledTouchSlop.toFloat()
        view.onTouchEvent(MotionEvent.obtain(time, time, MotionEvent.ACTION_DOWN, 10f, 10f, 0))
        view.onTouchEvent(MotionEvent.obtain(time, time + 1, MotionEvent.ACTION_MOVE, 10f + slop + 1f, 10f, 0))
        view.onTouchEvent(MotionEvent.obtain(time, time + 2, MotionEvent.ACTION_UP, 10f + slop + 1f, 10f, 0))
        assertEquals(0, callbackCount)

        view.onTouchEvent(MotionEvent.obtain(time, time, MotionEvent.ACTION_DOWN, 10f, 10f, 0))
        view.onTouchEvent(MotionEvent.obtain(time, time + 1, MotionEvent.ACTION_CANCEL, 10f, 10f, 0))
        view.onTouchEvent(MotionEvent.obtain(time, time + 2, MotionEvent.ACTION_UP, 10f, 10f, 0))
        assertEquals(0, callbackCount)

        view.scrollTo(0, 240)
        view.onTouchEvent(MotionEvent.obtain(time, time, MotionEvent.ACTION_DOWN, 10f, 250f, 0))
        assertTrue(view.onTouchEvent(MotionEvent.obtain(time, time + 1, MotionEvent.ACTION_UP, 10f, 250f, 0)))
        assertEquals(1, callbackCount)
        assertEquals(240f / context.resources.displayMetrics.density, viewport.top)
    }

    @Test
    fun parentInterceptCancelsActionAndLeavesScrollUsable() {
        val context = ApplicationProvider.getApplicationContext<android.content.Context>()
        val intent = Intent(context, KumiNativeDemoActivity::class.java).apply {
            putExtra(KumiNativeDemoActivity.GOLDEN_CAPTURE_EXTRA, true)
        }
        ActivityScenario.launch<KumiNativeDemoActivity>(intent).use { scenario ->
            scenario.onActivity { activity ->
                val scrollView = activity.scrollView
                layoutView(scrollView, 720, 1000)
                scrollView.setXhtml(
                    (0 until 80).joinToString(prefix = "<html><body>", postfix = "</body></html>") {
                        "<p><a href=\"https://example.com/$it\">scroll row $it</a></p>"
                    },
                )
                layoutView(scrollView, 720, 1000)
                var callbackCount = 0
                scrollView.textView.onAction = {
                    callbackCount += 1
                    true
                }

                val downTime = android.os.SystemClock.uptimeMillis()
                val events = listOf(
                    MotionEvent.obtain(downTime, downTime, MotionEvent.ACTION_DOWN, 200f, 850f, 0),
                    MotionEvent.obtain(downTime, downTime + 16, MotionEvent.ACTION_MOVE, 200f, 650f, 0),
                    MotionEvent.obtain(downTime, downTime + 32, MotionEvent.ACTION_MOVE, 200f, 450f, 0),
                    MotionEvent.obtain(downTime, downTime + 48, MotionEvent.ACTION_MOVE, 200f, 250f, 0),
                    MotionEvent.obtain(downTime, downTime + 64, MotionEvent.ACTION_UP, 200f, 250f, 0),
                )
                try {
                    events.forEach(scrollView::dispatchTouchEvent)
                } finally {
                    events.forEach(MotionEvent::recycle)
                }

                assertEquals(0, callbackCount)
                assertTrue("parent did not scroll after intercepting the drag", scrollView.scrollY > 0)
            }
        }
    }

    @Test
    fun throwingDrawSinkStopsNativeCallbacksAndKeepsLayoutReusable() {
        val renderer = KumiNativeRendererSample()
        val layoutHandle = renderer.layoutXhtml(
            KumiNativeRendererSample.sampleXhtmlFixture.toByteArray(Charsets.UTF_8),
            360f,
            720f,
            KumiNativeRendererSample.AndroidPaintHostShaper(),
        )
        val delegate = KumiNativeRendererSample.RecordingDrawSink()
        val throwingSink = object : KumiNativeRendererSample.DrawSink {
            var callbackCount = 0

            private fun beforeCallback() {
                callbackCount += 1
                if (callbackCount == 1) {
                    throw IllegalStateException("injected draw sink failure")
                }
            }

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
            ) {
                beforeCallback()
                delegate.drawTextRun(
                    sectionId,
                    chunkId,
                    text,
                    fontFamily,
                    x,
                    y,
                    width,
                    height,
                    baseline,
                    fontSize,
                    fontWeight,
                    lineHeight,
                    colorRgba,
                    writingMode,
                )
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
                beforeCallback()
                delegate.drawRuby(
                    sectionId,
                    chunkId,
                    text,
                    fontFamily,
                    baseX,
                    baseY,
                    baseWidth,
                    baseHeight,
                    rubyX,
                    rubyY,
                    rubyWidth,
                    rubyHeight,
                    fontSize,
                    fontWeight,
                    lineHeight,
                    colorRgba,
                    writingMode,
                )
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
                beforeCallback()
                delegate.drawInlineAtom(
                    sectionId,
                    chunkId,
                    kind,
                    text,
                    fontFamily,
                    x,
                    y,
                    width,
                    height,
                    fontSize,
                    fontWeight,
                    lineHeight,
                    colorRgba,
                    writingMode,
                )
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
            ) {
                beforeCallback()
                delegate.drawImage(
                    sectionId,
                    chunkId,
                    assetId,
                    x,
                    y,
                    width,
                    height,
                    intrinsicWidth,
                    intrinsicHeight,
                )
            }
        }

        try {
            val baselineSink = KumiNativeRendererSample.RecordingDrawSink()
            val baselineVisibleCount = renderer.drawVisible(
                layoutHandle,
                0f,
                0f,
                360f,
                720f,
                baselineSink,
            )
            val baselineEvents = baselineSink.events.toList()
            assertTrue(baselineEvents.size >= 2)
            assertTrue(baselineEvents.any { it is KumiNativeRendererSample.DrawEvent.TextRun })
            assertTrue(baselineEvents.any { it is KumiNativeRendererSample.DrawEvent.Ruby })
            assertTrue(baselineEvents.any { it is KumiNativeRendererSample.DrawEvent.InlineAtom })
            assertTrue(baselineEvents.any { it is KumiNativeRendererSample.DrawEvent.Image })

            var failure: IllegalStateException? = null
            try {
                renderer.drawVisible(layoutHandle, 0f, 0f, 360f, 720f, throwingSink)
            } catch (error: IllegalStateException) {
                failure = error
            }
            assertEquals("injected draw sink failure", failure?.message)
            assertEquals(1, throwingSink.callbackCount)
            assertTrue(delegate.events.isEmpty())

            val recoveredSink = KumiNativeRendererSample.RecordingDrawSink()
            val visibleCount = renderer.drawVisible(
                layoutHandle,
                0f,
                0f,
                360f,
                720f,
                recoveredSink,
            )
            assertEquals(baselineVisibleCount, visibleCount)
            assertEquals(baselineEvents, recoveredSink.events)
        } finally {
            renderer.freeLayout(layoutHandle)
        }
    }

    @Test
    fun nativeAccessibilityExtractionIsLazyAndStableAcrossScroll() {
        val context = ApplicationProvider.getApplicationContext<android.content.Context>()
        val intent = Intent(context, KumiNativeDemoActivity::class.java).apply {
            putExtra(KumiNativeDemoActivity.GOLDEN_CAPTURE_EXTRA, true)
        }
        ActivityScenario.launch<KumiNativeDemoActivity>(intent).use { scenario ->
            scenario.onActivity { activity ->
                val displayMetrics = activity.resources.displayMetrics
                val scrollView = activity.scrollView
                layoutView(scrollView, displayMetrics.widthPixels, displayMetrics.heightPixels)
                scrollView.setXhtml(KumiNativeRendererSample.longXhtmlFixture(repetitions = 64))
                layoutView(scrollView, displayMetrics.widthPixels, displayMetrics.heightPixels)
                val view = scrollView.textView

                drawView(view)
                assertEquals(0, view.nativeAccessibilityExtractionCount)

                val maximumScroll = (view.contentHeight - scrollView.height).coerceAtLeast(0)
                assertTrue("fixture did not create enough scrollable content", maximumScroll >= 2)
                scrollView.scrollTo(0, 1)
                drawView(view)
                assertEquals(0, view.nativeAccessibilityExtractionCount)

                val firstItems = view.nativeAccessibilityItems
                assertEquals(1, view.nativeAccessibilityExtractionCount)
                assertTrue(firstItems.isNotEmpty())
                assertEquals(firstItems.map { it.recordIndex }.sorted(), firstItems.map { it.recordIndex })
                val repeatedItems = view.nativeAccessibilityItems
                assertEquals(1, view.nativeAccessibilityExtractionCount)
                assertTrue(firstItems === repeatedItems)
                assertTrue(firstItems.indices.all { firstItems[it] === repeatedItems[it] })

                scrollView.scrollTo(0, 2)
                drawView(view)
                assertEquals(1, view.nativeAccessibilityExtractionCount)

                val scrolledItems = view.nativeAccessibilityItems
                assertEquals(2, view.nativeAccessibilityExtractionCount)
                assertTrue(scrolledItems.isNotEmpty())
                val firstIds = firstItems.map { view.virtualIdFor(it) }.toSet()
                val scrolledIds = scrolledItems.map { view.virtualIdFor(it) }.toSet()
                assertTrue("scroll retained no stable accessibility ids", firstIds.intersect(scrolledIds).isNotEmpty())
            }
        }
    }

    @Test
    fun accessibilityVisibleCountsFailedNativeAttempts() {
        val renderer = KumiNativeRendererSample()
        val sink = RecordingNativeAccessibilitySink()

        assertEquals(0, renderer.accessibilityVisibleCallCount)
        var failure: IllegalStateException? = null
        try {
            renderer.accessibilityVisible(0L, 0f, 0f, 360f, 720f, sink)
        } catch (error: IllegalStateException) {
            failure = error
        }

        assertTrue(failure?.message?.contains("layout handle") == true)
        assertEquals(1, renderer.accessibilityVisibleCallCount)
    }

    @Test
    fun visibleAccessibilityRecordsPreserveLabelsRolesAndSourceRanges() {
        val renderer = KumiNativeRendererSample()
        val layoutHandle = renderer.layoutXhtml(
            KumiNativeRendererSample.sampleXhtmlFixture.toByteArray(Charsets.UTF_8),
            360f,
            720f,
            KumiNativeRendererSample.AndroidPaintHostShaper(),
        )
        val firstSink = RecordingNativeAccessibilitySink()
        try {
            assertEquals(0, renderer.accessibilityVisibleCallCount)
            val count = renderer.accessibilityVisible(
                layoutHandle,
                0f,
                0f,
                360f,
                720f,
                firstSink,
            )
            assertEquals(1, renderer.accessibilityVisibleCallCount)

            val repeatedSink = RecordingNativeAccessibilitySink()
            renderer.accessibilityVisible(
                layoutHandle,
                0f,
                0f,
                360f,
                720f,
                repeatedSink,
            )

            assertEquals(2, renderer.accessibilityVisibleCallCount)
            val items = firstSink.items
            val repeatedItems = repeatedSink.items
            assertEquals(count, items.size)
            assertEquals(items.map { it.recordIndex }, repeatedItems.map { it.recordIndex })
            assertEquals(items.size, items.map { it.recordIndex }.toSet().size)
            assertTrue(items.any {
                it.role == KumiNativeRendererSample.ACCESSIBILITY_ROLE_TEXT && it.label.contains("本文")
            })
            assertTrue(items.any {
                it.role == KumiNativeRendererSample.ACCESSIBILITY_ROLE_TEXT && it.label == "12"
            })
            assertTrue(items.any {
                it.role == KumiNativeRendererSample.ACCESSIBILITY_ROLE_NOTE && it.label == "*"
            })
            assertTrue(items.any {
                it.role == KumiNativeRendererSample.ACCESSIBILITY_ROLE_IMAGE && it.label == "挿絵"
            })
            assertTrue(items.all { it.sourceEnd > it.sourceStart })
            assertTrue(items.all { it.width > 0f && it.height > 0f && it.label.isNotEmpty() })
        } finally {
            renderer.freeLayout(layoutHandle)
        }
    }

    @Test
    fun nativeViewExposesRoleSpecificVirtualNodesAndFocus() {
        withFixtureView(KumiNativeRendererSample.sampleXhtmlFixture) { view ->
            val items = view.nativeAccessibilityItems
            assertEquals(1, view.nativeAccessibilityExtractionCount)
            val provider = requireNotNull(view.accessibilityNodeProvider)
            val hostNode = requireNotNull(provider.createAccessibilityNodeInfo(View.NO_ID))
            assertEquals(items.size, hostNode.childCount)

            val imageIndex = items.indexOfFirst {
                it.role == KumiNativeRendererSample.ACCESSIBILITY_ROLE_IMAGE
            }
            val imageVirtualId = view.virtualIdFor(items[imageIndex])
            val imageNode = requireNotNull(provider.createAccessibilityNodeInfo(imageVirtualId))
            assertEquals("android.widget.ImageView", imageNode.className)
            assertEquals("挿絵", imageNode.contentDescription)

            val noteIndex = items.indexOfFirst {
                it.role == KumiNativeRendererSample.ACCESSIBILITY_ROLE_NOTE
            }
            val noteVirtualId = view.virtualIdFor(items[noteIndex])
            val noteNode = requireNotNull(provider.createAccessibilityNodeInfo(noteVirtualId))
            assertEquals("android.widget.Button", noteNode.className)
            assertEquals("*", noteNode.text)
            assertTrue(
                provider.performAction(
                    noteVirtualId,
                    AccessibilityNodeInfo.ACTION_ACCESSIBILITY_FOCUS,
                    null,
                ),
            )
            assertTrue(
                requireNotNull(provider.createAccessibilityNodeInfo(noteVirtualId))
                    .isAccessibilityFocused,
            )
            assertTrue(
                provider.performAction(
                    noteVirtualId,
                    AccessibilityNodeInfo.ACTION_CLEAR_ACCESSIBILITY_FOCUS,
                    null,
                ),
            )
        }
    }

    @Test
    fun virtualIdsAreStableOnlyForTheCurrentSemanticIntersectionAndLiveMapsStayBounded() {
        withFixtureScrollView(KumiNativeRendererSample.longXhtmlFixture(repetitions = 64)) { scrollView ->
            val view = scrollView.textView
            val firstItems = view.nativeAccessibilityItems
            val firstIds = firstItems.associate { it.recordIndex to view.virtualIdFor(it) }
            assertEquals(firstItems.size, view.nativeAccessibilityState.virtualIds.size)

            scrollView.scrollTo(0, 1)
            val adjacentItems = view.nativeAccessibilityItems
            val adjacentIds = adjacentItems.associate { it.recordIndex to view.virtualIdFor(it) }
            val retainedRecordIndices = firstIds.keys intersect adjacentIds.keys
            assertTrue(retainedRecordIndices.isNotEmpty())
            assertTrue(retainedRecordIndices.all { firstIds[it] == adjacentIds[it] })
            assertEquals(adjacentItems.size, view.nativeAccessibilityState.virtualIds.size)

            val maximumScroll = (view.contentHeight - scrollView.height).coerceAtLeast(0)
            scrollView.scrollTo(0, maximumScroll)
            val distantItems = view.nativeAccessibilityItems
            val distantRecordIndices = distantItems.mapTo(mutableSetOf()) { it.recordIndex }
            val removedRecordIndex = firstIds.keys.first { it !in distantRecordIndices }
            val retiredId = requireNotNull(firstIds[removedRecordIndex])
            assertEquals(null, view.nativeAccessibilityVirtualId(removedRecordIndex))
            assertEquals(null, view.accessibilityNodeProvider.createAccessibilityNodeInfo(retiredId))
            assertEquals(distantItems.size, view.nativeAccessibilityState.virtualIds.size)

            scrollView.scrollTo(0, 0)
            val returnedItems = view.nativeAccessibilityItems
            val returnedId = view.virtualIdFor(returnedItems.first { it.recordIndex == removedRecordIndex })
            assertTrue(returnedId > retiredId)
            assertEquals(returnedItems.size, view.nativeAccessibilityState.virtualIds.size)
        }
    }

    @Test
    fun layoutReplacementRetiresOldClickIdAndOnlyCurrentActionCanClick() {
        withFixtureView("<html><body><p><a data-kumi-noteref=\"old-note\">*</a></p></body></html>") { view ->
            val sink = RecordingAccessibilityEventSink()
            view.accessibilityEventSink = sink
            val provider = requireNotNull(view.accessibilityNodeProvider)
            val oldItem = view.nativeAccessibilityItems.first {
                it.role == KumiNativeRendererSample.ACCESSIBILITY_ROLE_NOTE
            }
            val oldId = view.virtualIdFor(oldItem)
            val received = mutableListOf<NativeAction.Kind>()
            view.onAction = { action ->
                received += action.kind
                true
            }

            view.setXhtml("<html><body><p><a data-kumi-noteref=\"new-note\">*</a></p></body></html>")
            val newItem = view.nativeAccessibilityItems.first {
                it.role == KumiNativeRendererSample.ACCESSIBILITY_ROLE_NOTE
            }
            val newId = view.virtualIdFor(newItem)
            assertEquals(oldItem.recordIndex, newItem.recordIndex)
            assertTrue(newId > oldId)
            sink.events.clear()

            assertEquals(false, provider.performAction(oldId, AccessibilityNodeInfo.ACTION_CLICK, null))
            assertTrue(received.isEmpty())
            assertTrue(sink.events.isEmpty())
            assertTrue(provider.performAction(newId, AccessibilityNodeInfo.ACTION_CLICK, null))
            assertEquals(listOf(NativeAction.Kind.Note("new-note")), received)
            assertEquals(
                listOf(AccessibilityEventTuple(AccessibilityEvent.TYPE_VIEW_CLICKED, newId, 0)),
                sink.events,
            )
        }
    }

    @Test
    fun onlyValidLinkAndNoteNodesAdvertiseAndPerformClick() {
        val fixture = """
            <html><body>
            <p>plain text</p>
            <p><img src="plain.png" width="24" height="24" alt="plain image"/></p>
            <p><a href="https://example.com/link">link</a></p>
            <p><a data-kumi-noteref="note-9">*</a></p>
            </body></html>
        """.trimIndent()
        withFixtureView(fixture) { view ->
            val provider = requireNotNull(view.accessibilityNodeProvider)
            val items = view.nativeAccessibilityItems
            val received = mutableListOf<NativeAction.Kind>()
            view.onAction = { action -> received += action.kind; true }

            items.forEach { item ->
                val id = view.virtualIdFor(item)
                val node = requireNotNull(provider.createAccessibilityNodeInfo(id))
                val hasClick = node.actionList.any { it.id == AccessibilityNodeInfo.ACTION_CLICK }
                val interactive = item.role == KumiNativeRendererSample.ACCESSIBILITY_ROLE_LINK ||
                    item.role == KumiNativeRendererSample.ACCESSIBILITY_ROLE_NOTE
                assertEquals(interactive, node.isClickable)
                assertEquals(interactive, hasClick)
                if (!interactive) {
                    assertEquals(false, provider.performAction(id, AccessibilityNodeInfo.ACTION_CLICK, null))
                }
            }

            val link = items.first { it.role == KumiNativeRendererSample.ACCESSIBILITY_ROLE_LINK }
            val note = items.first { it.role == KumiNativeRendererSample.ACCESSIBILITY_ROLE_NOTE }
            assertTrue(provider.performAction(view.virtualIdFor(link), AccessibilityNodeInfo.ACTION_CLICK, null))
            assertTrue(provider.performAction(view.virtualIdFor(note), AccessibilityNodeInfo.ACTION_CLICK, null))
            assertEquals(
                listOf(
                    NativeAction.Kind.Link("https://example.com/link"),
                    NativeAction.Kind.Note("note-9"),
                ),
                received,
            )
        }
    }

    @Test
    fun accessibleClickEmitsOnlyAfterAcceptedCoherentCallback() {
        withFixtureView("<html><body><p><a href=\"https://example.com/link\">link</a></p></body></html>") { view ->
            val sink = RecordingAccessibilityEventSink()
            view.accessibilityEventSink = sink
            val provider = requireNotNull(view.accessibilityNodeProvider)
            val item = view.nativeAccessibilityItems.first {
                it.role == KumiNativeRendererSample.ACCESSIBILITY_ROLE_LINK
            }
            val id = view.virtualIdFor(item)

            assertEquals(false, provider.performAction(id, AccessibilityNodeInfo.ACTION_CLICK, null))
            view.onAction = { false }
            assertEquals(false, provider.performAction(id, AccessibilityNodeInfo.ACTION_CLICK, null))
            assertTrue(sink.events.isEmpty())

            val expectedState = view.nativeAccessibilityState
            view.onAction = { throw IllegalStateException("injected accessible action failure") }
            var failure: IllegalStateException? = null
            try {
                provider.performAction(id, AccessibilityNodeInfo.ACTION_CLICK, null)
            } catch (error: IllegalStateException) {
                failure = error
            }
            assertEquals("injected accessible action failure", failure?.message)
            assertEquals(expectedState, view.nativeAccessibilityState)
            assertTrue(sink.events.isEmpty())

            view.onAction = { true }
            assertTrue(provider.performAction(id, AccessibilityNodeInfo.ACTION_CLICK, null))
            assertEquals(
                listOf(AccessibilityEventTuple(AccessibilityEvent.TYPE_VIEW_CLICKED, id, 0)),
                sink.events,
            )
        }
    }

    @Test
    fun reentrantAccessibleClickDoesNotPublishEventForRetiredNode() {
        withFixtureView("<html><body><p><a href=\"https://example.com/old\">old</a></p></body></html>") { view ->
            val sink = RecordingAccessibilityEventSink()
            view.accessibilityEventSink = sink
            val provider = requireNotNull(view.accessibilityNodeProvider)
            val oldId = view.virtualIdFor(view.nativeAccessibilityItems.first {
                it.role == KumiNativeRendererSample.ACCESSIBILITY_ROLE_LINK
            })
            sink.events.clear()
            view.onAction = {
                view.setXhtml("<html><body><p><a href=\"https://example.com/new\">new</a></p></body></html>")
                true
            }

            assertEquals(false, provider.performAction(oldId, AccessibilityNodeInfo.ACTION_CLICK, null))
            assertTrue(sink.events.none { it.eventType == AccessibilityEvent.TYPE_VIEW_CLICKED })
            assertEquals(null, provider.createAccessibilityNodeInfo(oldId))
            val newItem = view.nativeAccessibilityItems.first {
                it.role == KumiNativeRendererSample.ACCESSIBILITY_ROLE_LINK
            }
            assertTrue(view.virtualIdFor(newItem) > oldId)
        }
    }

    @Test
    fun virtualIdExhaustionStopsOnlyTheVirtualTreeWithoutWrapping() {
        val context = ApplicationProvider.getApplicationContext<android.content.Context>()
        val view = KumiNativeTextView(
            context,
            CheckedULongCounter(),
            CheckedULongCounter(),
            PositiveVirtualIdAllocator(Int.MAX_VALUE),
        )
        layoutView(view, 360, 720)
        view.setPlainText("one")
        val firstItem = view.nativeAccessibilityItems.single()
        val lastId = view.virtualIdFor(firstItem)
        assertEquals(Int.MAX_VALUE, lastId)

        view.setXhtml("<html><body><p><a href=\"https://example.com/touch\">touch</a></p></body></html>")
        assertTrue(view.nativeAccessibilityItems.isEmpty())
        assertTrue(view.nativeAccessibilityState.virtualIds.isEmpty())
        assertEquals(null, view.accessibilityNodeProvider.createAccessibilityNodeInfo(lastId))

        var callbackCount = 0
        view.onAction = { callbackCount += 1; true }
        val actionItem = KumiNativeRendererSample.AccessibilityItem(
            0, 0, 0, 0, 0, KumiNativeRendererSample.ACCESSIBILITY_ROLE_LINK,
            0, 5, 0f, 0f, 20f, 20f, "touch",
        )
        view.actionQuery = { _, _, _, _, sourceGeneration, layoutGeneration ->
            NativeResolvedAction(
                nativeActionFor(actionItem, sourceGeneration, NativeAction.Kind.Link("https://example.com/touch")),
                layoutGeneration,
            )
        }
        assertTrue(view.dispatchActionAt(1f, 1f, NativeContentCoordinateMode.DocumentChild))
        assertEquals(1, callbackCount)
        assertTrue(view.nativeAccessibilityItems.isEmpty())
    }

    @Test
    fun discardedReentrantBuildDoesNotConsumeLastReservableVirtualId() {
        val context = ApplicationProvider.getApplicationContext<android.content.Context>()
        val view = KumiNativeTextView(
            context,
            CheckedULongCounter(),
            CheckedULongCounter(),
            PositiveVirtualIdAllocator(Int.MAX_VALUE - 1),
        )
        layoutView(view, 360, 720)
        view.setPlainText("layout owner")
        var recordIndex = 0
        view.accessibilityExtractor = KumiNativeTextView.AccessibilityExtractor { _, _, _, _, _, sink ->
            sink.recordSyntheticAccessibility(recordIndex, "record-$recordIndex")
            1
        }
        val firstItem = view.nativeAccessibilityItems.single()
        val firstId = view.virtualIdFor(firstItem)
        assertEquals(Int.MAX_VALUE - 1, firstId)
        val provider = requireNotNull(view.accessibilityNodeProvider)
        assertTrue(provider.performAction(firstId, AccessibilityNodeInfo.ACTION_ACCESSIBILITY_FOCUS, null))

        recordIndex = 1
        val sink = RecordingAccessibilityEventSink()
        view.accessibilityEventSink = sink
        var replaced = false
        sink.onEvent = { event ->
            if (!replaced && event.eventType == AccessibilityEvent.TYPE_VIEW_ACCESSIBILITY_FOCUS_CLEARED) {
                replaced = true
                view.relayoutForViewport(359, 720)
            }
        }
        view.onViewportChanged(0, 1, 360, 721)
        view.nativeAccessibilityItems
        sink.onEvent = null

        val retriedItem = view.nativeAccessibilityItems.single()
        assertEquals(1, retriedItem.recordIndex)
        assertEquals(Int.MAX_VALUE, view.virtualIdFor(retriedItem))
    }

    @Test
    fun focusEventsStopWhenEventSinkReplacesTheVirtualTree() {
        withFixtureView(KumiNativeRendererSample.sampleXhtmlFixture) { view ->
            val provider = requireNotNull(view.accessibilityNodeProvider)
            val items = view.nativeAccessibilityItems
            val firstId = view.virtualIdFor(items[0])
            val secondId = view.virtualIdFor(items[1])
            assertTrue(provider.performAction(firstId, AccessibilityNodeInfo.ACTION_ACCESSIBILITY_FOCUS, null))
            val sink = RecordingAccessibilityEventSink()
            view.accessibilityEventSink = sink
            sink.onEvent = { event ->
                if (event.eventType == AccessibilityEvent.TYPE_VIEW_ACCESSIBILITY_FOCUS_CLEARED) {
                    view.setXhtml(KumiNativeRendererSample.verticalXhtmlFixture)
                }
            }

            assertEquals(
                false,
                provider.performAction(secondId, AccessibilityNodeInfo.ACTION_ACCESSIBILITY_FOCUS, null),
            )
            assertEquals(
                listOf(AccessibilityEvent.TYPE_VIEW_ACCESSIBILITY_FOCUS_CLEARED),
                sink.events.map { it.eventType }.filter {
                    it == AccessibilityEvent.TYPE_VIEW_ACCESSIBILITY_FOCUS_CLEARED ||
                        it == AccessibilityEvent.TYPE_VIEW_ACCESSIBILITY_FOCUSED
                },
            )
            assertEquals(View.NO_ID, view.nativeAccessibilityState.focusedVirtualId)
            assertEquals(null, provider.createAccessibilityNodeInfo(secondId))
        }

        withFixtureView(KumiNativeRendererSample.sampleXhtmlFixture) { view ->
            val provider = requireNotNull(view.accessibilityNodeProvider)
            val id = view.virtualIdFor(view.nativeAccessibilityItems.first())
            val sink = RecordingAccessibilityEventSink()
            view.accessibilityEventSink = sink
            sink.onEvent = { event ->
                if (event.eventType == AccessibilityEvent.TYPE_VIEW_ACCESSIBILITY_FOCUSED) {
                    view.setXhtml(KumiNativeRendererSample.verticalXhtmlFixture)
                }
            }
            assertEquals(
                false,
                provider.performAction(id, AccessibilityNodeInfo.ACTION_ACCESSIBILITY_FOCUS, null),
            )
            assertEquals(View.NO_ID, view.nativeAccessibilityState.focusedVirtualId)
            assertEquals(null, provider.createAccessibilityNodeInfo(id))
        }
    }

    @Test
    fun hoverEventsStopWhenEventSinkReplacesTheVirtualTree() {
        withFixtureView(KumiNativeRendererSample.sampleXhtmlFixture) { view ->
            val provider = requireNotNull(view.accessibilityNodeProvider)
            val first = view.nativeAccessibilityItems[0]
            val firstBounds = Rect().also {
                requireNotNull(provider.createAccessibilityNodeInfo(view.virtualIdFor(first))).getBoundsInParent(it)
            }
            val sink = RecordingAccessibilityEventSink()
            view.accessibilityEventSink = sink
            dispatchHover(view, firstBounds.centerX().toFloat(), firstBounds.centerY().toFloat())
            sink.events.clear()
            sink.onEvent = { event ->
                if (event.eventType == AccessibilityEvent.TYPE_VIEW_HOVER_EXIT) {
                    view.setXhtml(KumiNativeRendererSample.verticalXhtmlFixture)
                }
            }

            assertEquals(
                false,
                dispatchHoverResult(
                    view,
                    MotionEvent.ACTION_HOVER_EXIT,
                    firstBounds.centerX().toFloat(),
                    firstBounds.centerY().toFloat(),
                ),
            )
            assertEquals(
                listOf(AccessibilityEvent.TYPE_VIEW_HOVER_EXIT),
                sink.events.map { it.eventType }.filter {
                    it == AccessibilityEvent.TYPE_VIEW_HOVER_EXIT ||
                        it == AccessibilityEvent.TYPE_VIEW_HOVER_ENTER
                },
            )
            assertEquals(View.NO_ID, view.nativeAccessibilityState.hoveredVirtualId)
        }

        withFixtureView(KumiNativeRendererSample.sampleXhtmlFixture) { view ->
            val provider = requireNotNull(view.accessibilityNodeProvider)
            val item = view.nativeAccessibilityItems.first()
            val bounds = Rect().also {
                requireNotNull(provider.createAccessibilityNodeInfo(view.virtualIdFor(item))).getBoundsInParent(it)
            }
            val sink = RecordingAccessibilityEventSink()
            view.accessibilityEventSink = sink
            sink.onEvent = { event ->
                if (event.eventType == AccessibilityEvent.TYPE_VIEW_HOVER_ENTER) {
                    view.setXhtml(KumiNativeRendererSample.verticalXhtmlFixture)
                }
            }
            assertEquals(
                false,
                dispatchHoverResult(
                    view,
                    MotionEvent.ACTION_HOVER_ENTER,
                    bounds.centerX().toFloat(),
                    bounds.centerY().toFloat(),
                ),
            )
            assertEquals(View.NO_ID, view.nativeAccessibilityState.hoveredVirtualId)
        }
    }

    @Test
    fun lazyRebuildDiscardsPublishWhenFocusCleanupRefocusesRetiringNode() {
        withFixtureScrollView(KumiNativeRendererSample.longXhtmlFixture(repetitions = 64)) { scrollView ->
            val view = scrollView.textView
            val provider = requireNotNull(view.accessibilityNodeProvider)
            val oldId = view.virtualIdFor(view.nativeAccessibilityItems.first())
            assertTrue(provider.performAction(oldId, AccessibilityNodeInfo.ACTION_ACCESSIBILITY_FOCUS, null))

            val sink = RecordingAccessibilityEventSink()
            view.accessibilityEventSink = sink
            var reentered = false
            sink.onEvent = { event ->
                if (!reentered && event.eventType == AccessibilityEvent.TYPE_VIEW_ACCESSIBILITY_FOCUS_CLEARED) {
                    reentered = true
                    assertTrue(
                        provider.performAction(
                            oldId,
                            AccessibilityNodeInfo.ACTION_ACCESSIBILITY_FOCUS,
                            null,
                        ),
                    )
                }
            }
            scrollView.scrollTo(0, (view.contentHeight - scrollView.height).coerceAtLeast(0))

            view.nativeAccessibilityItems
            assertTrue(reentered)
            assertEquals(oldId, view.nativeAccessibilityState.focusedVirtualId)
            assertTrue(oldId in view.nativeAccessibilityState.virtualIds)

            sink.onEvent = null
            view.nativeAccessibilityItems
            assertEquals(View.NO_ID, view.nativeAccessibilityState.focusedVirtualId)
            assertTrue(oldId !in view.nativeAccessibilityState.virtualIds)
            assertEquals(null, provider.createAccessibilityNodeInfo(oldId))
        }
    }

    @Test
    fun lazyRebuildDiscardsPublishWhenHoverCleanupRehoversRetiringNode() {
        withFixtureScrollView(KumiNativeRendererSample.longXhtmlFixture(repetitions = 64)) { scrollView ->
            val view = scrollView.textView
            val provider = requireNotNull(view.accessibilityNodeProvider)
            val item = view.nativeAccessibilityItems.first()
            val oldId = view.virtualIdFor(item)
            val bounds = Rect().also {
                requireNotNull(provider.createAccessibilityNodeInfo(oldId)).getBoundsInParent(it)
            }
            val sink = RecordingAccessibilityEventSink()
            view.accessibilityEventSink = sink
            dispatchHover(view, bounds.centerX().toFloat(), bounds.centerY().toFloat())
            assertEquals(oldId, view.nativeAccessibilityState.hoveredVirtualId)
            sink.events.clear()

            var reentered = false
            sink.onEvent = { event ->
                if (!reentered && event.eventType == AccessibilityEvent.TYPE_VIEW_HOVER_EXIT) {
                    reentered = true
                    assertTrue(
                        dispatchHoverResult(
                            view,
                            MotionEvent.ACTION_HOVER_ENTER,
                            bounds.centerX().toFloat(),
                            bounds.centerY().toFloat(),
                        ),
                    )
                }
            }
            scrollView.scrollTo(0, (view.contentHeight - scrollView.height).coerceAtLeast(0))

            view.nativeAccessibilityItems
            assertTrue(reentered)
            assertEquals(oldId, view.nativeAccessibilityState.hoveredVirtualId)
            assertTrue(oldId in view.nativeAccessibilityState.virtualIds)

            sink.onEvent = null
            view.nativeAccessibilityItems
            assertEquals(View.NO_ID, view.nativeAccessibilityState.hoveredVirtualId)
            assertTrue(oldId !in view.nativeAccessibilityState.virtualIds)
            assertEquals(null, provider.createAccessibilityNodeInfo(oldId))
        }
    }

    @Test
    fun disappearingNodeCleanupAttemptsBothEventsAndPublishesBeforeRethrow() {
        withFixtureScrollView(KumiNativeRendererSample.longXhtmlFixture(repetitions = 64)) { scrollView ->
            val view = scrollView.textView
            val sink = RecordingAccessibilityEventSink()
            view.accessibilityEventSink = sink
            focusAndHoverFirstItem(view)
            sink.events.clear()
            val oldId = view.nativeAccessibilityState.focusedVirtualId
            sink.onEvent = { event ->
                when (event.eventType) {
                    AccessibilityEvent.TYPE_VIEW_ACCESSIBILITY_FOCUS_CLEARED ->
                        throw IllegalStateException("focus rebuild cleanup failed")
                    AccessibilityEvent.TYPE_VIEW_HOVER_EXIT ->
                        throw IllegalArgumentException("hover rebuild cleanup failed")
                }
            }
            var failure: Throwable? = null
            try {
                view.setXhtml(KumiNativeRendererSample.verticalXhtmlFixture)
            } catch (error: Throwable) {
                failure = error
            }
            sink.onEvent = null

            assertEquals("focus rebuild cleanup failed", failure?.message)
            assertEquals(listOf("hover rebuild cleanup failed"), failure?.suppressed?.map { it.message })
            assertEquals(
                listOf(
                    AccessibilityEventTuple(AccessibilityEvent.TYPE_VIEW_ACCESSIBILITY_FOCUS_CLEARED, oldId, 0),
                    AccessibilityEventTuple(AccessibilityEvent.TYPE_VIEW_HOVER_EXIT, oldId, 0),
                    subtreeEvent(),
                ),
                sink.events,
            )
            assertEquals(View.NO_ID, view.nativeAccessibilityState.focusedVirtualId)
            assertEquals(View.NO_ID, view.nativeAccessibilityState.hoveredVirtualId)
            assertEquals(null, view.accessibilityNodeProvider.createAccessibilityNodeInfo(oldId))
        }
    }

    @Test
    fun providerDelegatesHostActionsAndPublishesTranslatedScreenBounds() {
        withFixtureScrollView(KumiNativeRendererSample.longXhtmlFixture(repetitions = 64)) { scrollView ->
            val view = scrollView.textView
            val provider = requireNotNull(view.accessibilityNodeProvider)
            var clickCount = 0
            view.setOnClickListener { clickCount += 1 }
            assertTrue(provider.performAction(View.NO_ID, AccessibilityNodeInfo.ACTION_CLICK, null))
            assertEquals(1, clickCount)

            scrollView.scrollTo(0, minOf(120, (view.contentHeight - scrollView.height).coerceAtLeast(0)))
            view.translationX = 11f
            view.translationY = 17f
            val item = view.nativeAccessibilityItems.first()
            val node = requireNotNull(provider.createAccessibilityNodeInfo(view.virtualIdFor(item)))
            val parentBounds = Rect()
            val screenBounds = Rect()
            node.getBoundsInParent(parentBounds)
            node.getBoundsInScreen(screenBounds)
            val location = IntArray(2)
            view.getLocationOnScreen(location)
            assertEquals(parentBounds.left + location[0] - view.scrollX, screenBounds.left)
            assertEquals(parentBounds.top + location[1] - view.scrollY, screenBounds.top)
            assertEquals(parentBounds.right + location[0] - view.scrollX, screenBounds.right)
            assertEquals(parentBounds.bottom + location[1] - view.scrollY, screenBounds.bottom)
        }
    }

    @Test
    fun wrappedAccessibilityRecordsShareOneActionWithoutNativeHitQueries() {
        val target = "https://example.com/wrapped"
        val label = "very long wrapped accessibility link ".repeat(12)
        withFixtureView("<html><body><p><a href=\"$target\">$label</a></p></body></html>") { view ->
            view.relayoutForViewport(120, 720)
            val beforeQueries = view.actionQueryInvocationCount
            val beforeActionCallbacks = view.nativeAccessibilityActionTableCallbackCount
            val links = view.nativeAccessibilityItems.filter {
                it.role == KumiNativeRendererSample.ACCESSIBILITY_ROLE_LINK
            }
            assertTrue("link fixture did not wrap: ${links.size}", links.size > 1)
            val actions = links.map { requireNotNull(view.nativeAccessibilityAction(it.recordIndex)) }
            assertTrue(actions.drop(1).all { it === actions.first() })
            assertEquals(NativeAction.Kind.Link(target), actions.first().kind)
            assertEquals(beforeQueries, view.actionQueryInvocationCount)
            assertEquals(1, view.nativeAccessibilityActionTableCallbackCount - beforeActionCallbacks)
        }
    }

    @Test
    fun verticalViewExposesTateChuYokoGeometry() {
        withFixtureView(KumiNativeRendererSample.verticalXhtmlFixture) { view ->
            val itemIndex = view.nativeAccessibilityItems.indexOfFirst { it.label == "12" }
            assertTrue("missing tate-chu-yoko accessibility item", itemIndex >= 0)
            val virtualId = view.virtualIdFor(view.nativeAccessibilityItems[itemIndex])
            val node = requireNotNull(
                view.accessibilityNodeProvider.createAccessibilityNodeInfo(virtualId),
            )
            val bounds = Rect()
            node.getBoundsInParent(bounds)

            assertEquals("12", node.text)
            assertTrue(bounds.width() > 0)
            assertTrue(bounds.height() > 0)
            assertTrue(view.nativeAccessibilityItems[itemIndex].sourceEnd >
                view.nativeAccessibilityItems[itemIndex].sourceStart)
        }
    }

    @Test
    fun everyAccessibilityEntryPointRebuildsBeforeReadingDirtyCache() {
        withFixtureScrollView(KumiNativeRendererSample.longXhtmlFixture(repetitions = 64)) { scrollView ->
            val view = scrollView.textView
            val sink = RecordingAccessibilityEventSink()
            view.accessibilityEventSink = sink
            val provider = requireNotNull(view.accessibilityNodeProvider)
            val maximumScroll = (view.contentHeight - scrollView.height).coerceAtLeast(0)
            assertTrue("fixture did not create enough scroll range", maximumScroll >= 6)

            val host = requireNotNull(provider.createAccessibilityNodeInfo(View.NO_ID))
            assertTrue(host.childCount > 0)
            assertEquals(1, view.nativeAccessibilityExtractionCount)
            val stableVirtualId = view.virtualIdFor(view.nativeAccessibilityItems.first())

            scrollView.scrollTo(0, 1)
            assertTrue(
                provider.performAction(
                    stableVirtualId,
                    AccessibilityNodeInfo.ACTION_ACCESSIBILITY_FOCUS,
                    null,
                ),
            )
            assertEquals(2, view.nativeAccessibilityExtractionCount)

            scrollView.scrollTo(0, 2)
            val focused = requireNotNull(provider.findFocus(AccessibilityNodeInfo.FOCUS_ACCESSIBILITY))
            assertTrue(focused.isAccessibilityFocused)
            assertEquals(3, view.nativeAccessibilityExtractionCount)
            assertEquals(null, provider.findFocus(AccessibilityNodeInfo.FOCUS_INPUT))
            assertEquals(3, view.nativeAccessibilityExtractionCount)

            scrollView.scrollTo(0, 3)
            assertTrue(requireNotNull(provider.createAccessibilityNodeInfo(View.NO_ID)).childCount > 0)
            assertEquals(4, view.nativeAccessibilityExtractionCount)

            scrollView.scrollTo(0, 4)
            assertTrue(provider.createAccessibilityNodeInfo(stableVirtualId) != null)
            assertEquals(5, view.nativeAccessibilityExtractionCount)

            scrollView.scrollTo(0, 5)
            assertTrue(view.nativeAccessibilityItems.isNotEmpty())
            assertEquals(6, view.nativeAccessibilityExtractionCount)

            val hoverNode = requireNotNull(provider.createAccessibilityNodeInfo(stableVirtualId))
            val hoverBounds = Rect()
            hoverNode.getBoundsInParent(hoverBounds)
            scrollView.scrollTo(0, 6)
            dispatchHover(view, hoverBounds.centerX().toFloat(), hoverBounds.centerY().toFloat())
            assertEquals(7, view.nativeAccessibilityExtractionCount)
        }
    }

    @Test
    fun hoverExitAsFirstPostScrollQueryRebuildsBeforeClearingHover() {
        withFixtureScrollView(KumiNativeRendererSample.longXhtmlFixture(repetitions = 64)) { scrollView ->
            val view = scrollView.textView
            val sink = RecordingAccessibilityEventSink()
            view.accessibilityEventSink = sink
            val provider = requireNotNull(view.accessibilityNodeProvider)
            val item = view.nativeAccessibilityItems.first()
            val virtualId = view.virtualIdFor(item)
            val node = requireNotNull(provider.createAccessibilityNodeInfo(virtualId))
            val bounds = Rect()
            node.getBoundsInParent(bounds)
            dispatchHover(
                view,
                MotionEvent.ACTION_HOVER_ENTER,
                bounds.centerX().toFloat(),
                bounds.centerY().toFloat(),
            )
            assertEquals(1, view.nativeAccessibilityExtractionCount)

            scrollView.scrollTo(0, 1)
            sink.events.clear()
            dispatchHover(view, MotionEvent.ACTION_HOVER_EXIT, 0f, 0f)

            assertEquals(2, view.nativeAccessibilityExtractionCount)
            assertEquals(
                listOf(AccessibilityEventTuple(AccessibilityEvent.TYPE_VIEW_HOVER_EXIT, virtualId, 0)),
                sink.events,
            )
        }
    }

    @Test
    fun scrollViewOwnsScrolledEventsWhileTextViewSendsOnlySubtreeChanges() {
        withFixtureScrollView(KumiNativeRendererSample.longXhtmlFixture(repetitions = 64)) { scrollView ->
            val view = scrollView.textView
            val sink = RecordingAccessibilityEventSink()
            view.accessibilityEventSink = sink
            view.nativeAccessibilityItems
            sink.events.clear()

            scrollView.scrollTo(0, 1)
            scrollView.scrollTo(0, 1)
            scrollView.scrollTo(0, 2)
            scrollView.scrollTo(0, 2)
            scrollView.scrollTo(0, 3)

            assertEquals(listOf(subtreeEvent(), subtreeEvent(), subtreeEvent()), sink.events)
            assertTrue(sink.events.none { it.eventType == AccessibilityEvent.TYPE_VIEW_SCROLLED })
        }
    }

    @Test
    fun frameworkDeliveredScrolledEventsAreForwardedOncePerDistinctPosition() {
        withFixtureScrollView(KumiNativeRendererSample.longXhtmlFixture(repetitions = 64)) { scrollView ->
            val acceptedEvents = mutableListOf<Triple<KumiNativeScrollView, Int, Int>>()
            scrollView.accessibilityEventDispatcher = KumiNativeScrollView.AccessibilityEventDispatcher {
                    source, event ->
                acceptedEvents.add(Triple(source, event.eventType, source.scrollY))
            }

            scrollView.scrollTo(0, 1)
            sendFrameworkScrolledEvent(scrollView)
            sendFrameworkScrolledEvent(scrollView)
            scrollView.scrollTo(0, 1)
            sendFrameworkScrolledEvent(scrollView)
            scrollView.scrollTo(0, 2)
            sendFrameworkScrolledEvent(scrollView)
            sendFrameworkScrolledEvent(scrollView)

            assertEquals(
                listOf(
                    Triple(scrollView, AccessibilityEvent.TYPE_VIEW_SCROLLED, 1),
                    Triple(scrollView, AccessibilityEvent.TYPE_VIEW_SCROLLED, 2),
                ),
                acceptedEvents,
            )
        }
    }

    @Test
    fun accessibilityFocusTransferClearsOldFocusBeforeFocusingNewNode() {
        withFixtureView(KumiNativeRendererSample.sampleXhtmlFixture) { view ->
            val sink = RecordingAccessibilityEventSink()
            view.accessibilityEventSink = sink
            val items = view.nativeAccessibilityItems
            val firstId = view.virtualIdFor(items[0])
            val secondId = view.virtualIdFor(items[1])
            val provider = requireNotNull(view.accessibilityNodeProvider)

            assertTrue(provider.performAction(firstId, AccessibilityNodeInfo.ACTION_ACCESSIBILITY_FOCUS, null))
            assertTrue(provider.performAction(secondId, AccessibilityNodeInfo.ACTION_ACCESSIBILITY_FOCUS, null))

            assertEquals(
                listOf(
                    AccessibilityEventTuple(AccessibilityEvent.TYPE_VIEW_ACCESSIBILITY_FOCUSED, firstId, 0),
                    AccessibilityEventTuple(AccessibilityEvent.TYPE_VIEW_ACCESSIBILITY_FOCUS_CLEARED, firstId, 0),
                    AccessibilityEventTuple(AccessibilityEvent.TYPE_VIEW_ACCESSIBILITY_FOCUSED, secondId, 0),
                ),
                sink.events,
            )
            assertTrue(
                requireNotNull(provider.findFocus(AccessibilityNodeInfo.FOCUS_ACCESSIBILITY))
                    .isAccessibilityFocused,
            )
            assertEquals(null, provider.findFocus(AccessibilityNodeInfo.FOCUS_INPUT))
        }
    }

    @Test
    fun reentrantProviderQueryDuringExtractionReturnsOldCompleteSnapshot() {
        withFixtureScrollView(KumiNativeRendererSample.longXhtmlFixture(repetitions = 64)) { scrollView ->
            val view = scrollView.textView
            val provider = requireNotNull(view.accessibilityNodeProvider)
            val oldItems = view.nativeAccessibilityItems
            val oldIds = oldItems.map { view.virtualIdFor(it) }
            val productionExtractor = view.accessibilityExtractor
            var reentrantState: KumiNativeTextView.AccessibilityStateSnapshot? = null
            var reentrantAccessorIds: List<Int>? = null
            var reentrantHostChildCount = -1
            view.accessibilityExtractor = KumiNativeTextView.AccessibilityExtractor {
                    layoutHandle, viewportX, viewportY, viewportWidth, viewportHeight, sink ->
                reentrantState = view.nativeAccessibilityState
                reentrantAccessorIds = view.nativeAccessibilityItems.map { view.virtualIdFor(it) }
                reentrantHostChildCount = requireNotNull(
                    provider.createAccessibilityNodeInfo(View.NO_ID),
                ).childCount
                productionExtractor.extract(
                    layoutHandle,
                    viewportX,
                    viewportY,
                    viewportWidth,
                    viewportHeight,
                    sink,
                )
            }

            val maximumScroll = (view.contentHeight - scrollView.height).coerceAtLeast(0)
            scrollView.scrollTo(0, maximumScroll)
            val nextItems = view.nativeAccessibilityItems
            val nextIds = nextItems.map { view.virtualIdFor(it) }

            assertEquals(oldIds, reentrantState?.virtualIds)
            assertEquals(oldIds, reentrantAccessorIds)
            assertEquals(oldIds.size, reentrantHostChildCount)
            assertTrue(reentrantState?.isDirty == true)
            assertTrue(reentrantState?.isBuilding == true)
            assertTrue(nextIds != oldIds)
            assertEquals(nextIds, view.nativeAccessibilityState.virtualIds)
            assertTrue(!view.nativeAccessibilityState.isDirty)
            assertTrue(!view.nativeAccessibilityState.isBuilding)
        }
    }

    @Test
    fun extractionFailureKeepsOldCacheDirtyAndRetriesOnNextQuery() {
        withFixtureScrollView(KumiNativeRendererSample.longXhtmlFixture(repetitions = 64)) { scrollView ->
            val view = scrollView.textView
            val oldItems = view.nativeAccessibilityItems
            val oldIds = oldItems.map { view.virtualIdFor(it) }
            val productionExtractor = view.accessibilityExtractor
            var attempts = 0
            view.accessibilityExtractor = KumiNativeTextView.AccessibilityExtractor {
                    layoutHandle, viewportX, viewportY, viewportWidth, viewportHeight, sink ->
                attempts += 1
                if (attempts == 1) {
                    throw IllegalStateException("injected accessibility extraction failure")
                }
                productionExtractor.extract(
                    layoutHandle,
                    viewportX,
                    viewportY,
                    viewportWidth,
                    viewportHeight,
                    sink,
                )
            }

            val maximumScroll = (view.contentHeight - scrollView.height).coerceAtLeast(0)
            scrollView.scrollTo(0, maximumScroll)
            var failure: IllegalStateException? = null
            try {
                view.nativeAccessibilityItems
            } catch (error: IllegalStateException) {
                failure = error
            }

            assertEquals("injected accessibility extraction failure", failure?.message)
            assertEquals(oldIds, view.nativeAccessibilityState.virtualIds)
            assertTrue(view.nativeAccessibilityState.isDirty)
            assertTrue(!view.nativeAccessibilityState.isBuilding)
            assertEquals(1, view.nativeAccessibilityExtractionCount)

            val retriedIds = view.nativeAccessibilityItems.map { view.virtualIdFor(it) }
            assertEquals(2, attempts)
            assertEquals(2, view.nativeAccessibilityExtractionCount)
            assertTrue(retriedIds != oldIds)
            assertEquals(retriedIds, view.nativeAccessibilityState.virtualIds)
            assertTrue(!view.nativeAccessibilityState.isDirty)
            assertTrue(!view.nativeAccessibilityState.isBuilding)
        }
    }

    @Test
    fun viewportChangeDuringExtractionDiscardsStaleBuildAndRetries() {
        withFixtureScrollView(KumiNativeRendererSample.longXhtmlFixture(repetitions = 64)) { scrollView ->
            val view = scrollView.textView
            val oldItems = view.nativeAccessibilityItems
            val productionExtractor = view.accessibilityExtractor
            val extractedViewportTops = mutableListOf<Float>()
            var attempts = 0
            view.accessibilityExtractor = KumiNativeTextView.AccessibilityExtractor {
                    layoutHandle, viewportX, viewportY, viewportWidth, viewportHeight, sink ->
                attempts += 1
                extractedViewportTops.add(viewportY)
                if (attempts == 1) {
                    scrollView.scrollTo(0, 2)
                }
                productionExtractor.extract(
                    layoutHandle,
                    viewportX,
                    viewportY,
                    viewportWidth,
                    viewportHeight,
                    sink,
                )
            }

            scrollView.scrollTo(0, 1)
            val staleQueryResult = view.nativeAccessibilityItems

            assertTrue(staleQueryResult === oldItems)
            assertEquals(1, extractedViewportTops.size)
            assertTrue(view.nativeAccessibilityState.isDirty)
            assertTrue(!view.nativeAccessibilityState.isBuilding)

            val currentItems = view.nativeAccessibilityItems
            assertEquals(2, extractedViewportTops.size)
            assertTrue(extractedViewportTops[1] > extractedViewportTops[0])
            assertTrue(currentItems !== oldItems)
            assertTrue(!view.nativeAccessibilityState.isDirty)
            assertTrue(!view.nativeAccessibilityState.isBuilding)
        }
    }

    @Test
    fun layoutReplacementDuringExtractionDoesNotPublishObsoleteBuild() {
        withFixtureScrollView(KumiNativeRendererSample.longXhtmlFixture(repetitions = 64)) { scrollView ->
            val view = scrollView.textView
            view.nativeAccessibilityItems
            val productionExtractor = view.accessibilityExtractor
            var attempts = 0
            view.accessibilityExtractor = KumiNativeTextView.AccessibilityExtractor {
                    layoutHandle, viewportX, viewportY, viewportWidth, viewportHeight, sink ->
                attempts += 1
                if (attempts == 1) {
                    view.relayoutForViewport(scrollView.width - 1, scrollView.height)
                    0
                } else {
                    productionExtractor.extract(
                        layoutHandle,
                        viewportX,
                        viewportY,
                        viewportWidth,
                        viewportHeight,
                        sink,
                    )
                }
            }

            scrollView.scrollTo(0, 1)
            val obsoleteQueryResult = view.nativeAccessibilityItems

            assertTrue(obsoleteQueryResult.isEmpty())
            assertTrue(view.nativeAccessibilityState.hasLayout)
            assertTrue(view.nativeAccessibilityState.isDirty)
            assertTrue(!view.nativeAccessibilityState.isBuilding)

            val currentItems = view.nativeAccessibilityItems
            assertEquals(2, attempts)
            assertTrue(currentItems.isNotEmpty())
            assertTrue(!view.nativeAccessibilityState.isDirty)
            assertTrue(!view.nativeAccessibilityState.isBuilding)
        }
    }

    @Test
    fun lazyRebuildClearsDisappearingFocusAndHoverUsingOldItems() {
        withFixtureScrollView(KumiNativeRendererSample.longXhtmlFixture(repetitions = 64)) { scrollView ->
            val view = scrollView.textView
            val sink = RecordingAccessibilityEventSink()
            view.accessibilityEventSink = sink
            val provider = requireNotNull(view.accessibilityNodeProvider)
            val firstItem = view.nativeAccessibilityItems.first()
            val firstId = view.virtualIdFor(firstItem)
            val oldIds = view.nativeAccessibilityItems.map { view.virtualIdFor(it) }
            val node = requireNotNull(provider.createAccessibilityNodeInfo(firstId))
            val bounds = Rect()
            node.getBoundsInParent(bounds)
            assertTrue(provider.performAction(firstId, AccessibilityNodeInfo.ACTION_ACCESSIBILITY_FOCUS, null))
            dispatchHover(view, bounds.centerX().toFloat(), bounds.centerY().toFloat())

            val maximumScroll = (view.contentHeight - scrollView.height).coerceAtLeast(0)
            scrollView.scrollTo(0, maximumScroll)
            sink.events.clear()
            val callbackObservations = mutableListOf<ReentrantEventObservation>()
            sink.onEvent = { event ->
                val state = view.nativeAccessibilityState
                callbackObservations.add(
                    ReentrantEventObservation(
                        event = event,
                        state = state,
                        accessorIds = view.nativeAccessibilityItems.map { view.virtualIdFor(it) },
                        providerChildCount = requireNotNull(
                            provider.createAccessibilityNodeInfo(View.NO_ID),
                        ).childCount,
                        hasFocusedNode = provider.findFocus(
                            AccessibilityNodeInfo.FOCUS_ACCESSIBILITY,
                        ) != null,
                        oldItemQueryable = provider.createAccessibilityNodeInfo(firstId) != null,
                        oldItemAccessibilityFocused = provider.createAccessibilityNodeInfo(firstId)
                            ?.isAccessibilityFocused == true,
                    ),
                )
            }
            val scrolledItems = view.nativeAccessibilityItems
            sink.onEvent = null
            val scrolledIds = scrolledItems.map { view.virtualIdFor(it) }

            assertTrue(scrolledItems.none { view.nativeAccessibilityVirtualId(it.recordIndex) == firstId })
            assertEquals(
                listOf(
                    AccessibilityEventTuple(AccessibilityEvent.TYPE_VIEW_ACCESSIBILITY_FOCUS_CLEARED, firstId, 0),
                    AccessibilityEventTuple(AccessibilityEvent.TYPE_VIEW_HOVER_EXIT, firstId, 0),
                ),
                sink.events,
            )
            assertEquals(2, callbackObservations.size)
            assertEquals(sink.events, callbackObservations.map { it.event })
            assertTrue(callbackObservations.all { it.state.virtualIds == oldIds })
            assertTrue(callbackObservations.all { it.accessorIds == oldIds })
            assertTrue(callbackObservations.all { it.providerChildCount == oldIds.size })
            assertTrue(callbackObservations.all { it.state.isDirty && it.state.isBuilding })
            assertTrue(callbackObservations.all { it.state.hasLayout })
            assertTrue(callbackObservations.all {
                it.state.focusedVirtualId == View.NO_ID && it.state.hoveredVirtualId == View.NO_ID
            })
            assertTrue(callbackObservations.none { it.hasFocusedNode })
            assertTrue(callbackObservations.all { it.oldItemQueryable })
            assertTrue(callbackObservations.none { it.oldItemAccessibilityFocused })
            assertTrue(scrolledIds != oldIds)
            assertEquals(scrolledIds, view.nativeAccessibilityState.virtualIds)
            assertTrue(!view.nativeAccessibilityState.isDirty)
            assertTrue(!view.nativeAccessibilityState.isBuilding)
        }
    }

    @Test
    fun sourceAndViewportLayoutReplacementCleanUpBeforeSubtreeEvent() {
        withFixtureScrollView(KumiNativeRendererSample.longXhtmlFixture(repetitions = 64)) { scrollView ->
            val view = scrollView.textView
            val sink = RecordingAccessibilityEventSink()
            view.accessibilityEventSink = sink

            focusAndHoverFirstItem(view)
            sink.events.clear()
            val oldId = view.virtualIdFor(view.nativeAccessibilityItems.first())
            val sourceObservations = mutableListOf<AccessibilityEventObservation>()
            sink.onEvent = { event ->
                sourceObservations.add(AccessibilityEventObservation(event, view.nativeAccessibilityState))
            }
            view.setXhtml(KumiNativeRendererSample.verticalXhtmlFixture)
            sink.onEvent = null
            assertCleanupEvents(oldId, sink.events)
            assertStrongCleanupStates(oldId, sourceObservations)

            focusAndHoverFirstItem(view)
            sink.events.clear()
            val relayoutOldId = view.virtualIdFor(view.nativeAccessibilityItems.first())
            val relayoutObservations = mutableListOf<AccessibilityEventObservation>()
            sink.onEvent = { event ->
                relayoutObservations.add(AccessibilityEventObservation(event, view.nativeAccessibilityState))
            }
            view.relayoutForViewport(scrollView.width - 1, scrollView.height)
            sink.onEvent = null
            assertCleanupEvents(relayoutOldId, sink.events)
            assertStrongCleanupStates(relayoutOldId, relayoutObservations)
        }
    }

    @Test
    fun cleanupEventFailuresStillCompleteSourceReplacementInSingleCall() {
        withFixtureView(KumiNativeRendererSample.sampleXhtmlFixture) { view ->
            val sink = RecordingAccessibilityEventSink()
            view.accessibilityEventSink = sink
            focusAndHoverFirstItem(view)
            val oldId = view.virtualIdFor(view.nativeAccessibilityItems.first())
            layoutView(view, view.width, view.height)
            drawView(view)
            assertTrue(!view.isLayoutRequested)
            assertTrue(!view.isDirty)
            sink.events.clear()
            sink.onEvent = { event ->
                when (event.eventType) {
                    AccessibilityEvent.TYPE_VIEW_ACCESSIBILITY_FOCUS_CLEARED ->
                        throw IllegalStateException("injected focus cleanup failure")
                    AccessibilityEvent.TYPE_VIEW_HOVER_EXIT ->
                        throw IllegalArgumentException("injected hover cleanup failure")
                    AccessibilityEvent.TYPE_WINDOW_CONTENT_CHANGED ->
                        throw UnsupportedOperationException("injected subtree event failure")
                }
            }

            var failure: Throwable? = null
            try {
                view.setXhtml(KumiNativeRendererSample.verticalXhtmlFixture)
            } catch (error: Throwable) {
                failure = error
            }
            sink.onEvent = null

            assertEquals("injected focus cleanup failure", failure?.message)
            assertEquals(
                listOf("injected hover cleanup failure", "injected subtree event failure"),
                failure?.suppressed?.map { it.message },
            )
            assertEquals(
                listOf(
                    AccessibilityEventTuple(AccessibilityEvent.TYPE_VIEW_ACCESSIBILITY_FOCUS_CLEARED, oldId, 0),
                    AccessibilityEventTuple(AccessibilityEvent.TYPE_VIEW_HOVER_EXIT, oldId, 0),
                    subtreeEvent(),
                ),
                sink.events,
            )
            val replacedState = view.nativeAccessibilityState
            assertTrue(replacedState.virtualIds.isEmpty())
            assertEquals(View.NO_ID, replacedState.focusedVirtualId)
            assertEquals(View.NO_ID, replacedState.hoveredVirtualId)
            assertTrue(replacedState.isDirty)
            assertTrue(!replacedState.isBuilding)
            assertTrue(replacedState.hasLayout)
            assertTrue(view.isLayoutRequested)
            assertTrue(view.isDirty)
            assertTrue(view.nativeAccessibilityItems.any { it.label.contains("縦書き本文") })
        }
    }

    @Test
    fun layoutAndSubtreeFailuresPreservePrimaryAndLeaveCoherentEmptyState() {
        withFixtureView(KumiNativeRendererSample.sampleXhtmlFixture) { view ->
            val sink = RecordingAccessibilityEventSink()
            view.accessibilityEventSink = sink
            layoutView(view, view.width, view.height)
            drawView(view)
            assertTrue(!view.isLayoutRequested)
            assertTrue(!view.isDirty)
            sink.events.clear()
            sink.onEvent = { event ->
                if (event.eventType == AccessibilityEvent.TYPE_WINDOW_CONTENT_CHANGED) {
                    throw IllegalStateException("injected subtree event failure")
                }
            }

            var failure: Throwable? = null
            try {
                view.setSource("replacement", Int.MAX_VALUE)
            } catch (error: Throwable) {
                failure = error
            }
            sink.onEvent = null

            assertEquals("unknown Kumi source format", failure?.message)
            assertEquals(
                listOf("injected subtree event failure"),
                failure?.suppressed?.map { it.message },
            )
            assertEquals(listOf(subtreeEvent()), sink.events)
            val clearedState = view.nativeAccessibilityState
            assertTrue(clearedState.virtualIds.isEmpty())
            assertEquals(View.NO_ID, clearedState.focusedVirtualId)
            assertEquals(View.NO_ID, clearedState.hoveredVirtualId)
            assertTrue(clearedState.isDirty)
            assertTrue(!clearedState.isBuilding)
            assertTrue(!clearedState.hasLayout)
            assertEquals(0, view.contentHeight)
            assertTrue(view.isLayoutRequested)
            assertTrue(view.isDirty)
        }
    }

    @Test
    fun subtreeEventsAreDeduplicatedAndDisabledSinkSuppressesAllEvents() {
        withFixtureScrollView(KumiNativeRendererSample.longXhtmlFixture(repetitions = 64)) { scrollView ->
            val view = scrollView.textView
            val sink = RecordingAccessibilityEventSink()
            view.accessibilityEventSink = sink
            view.nativeAccessibilityItems
            sink.events.clear()

            drawView(view)
            drawView(view)
            assertTrue(sink.events.isEmpty())
            scrollView.scrollTo(0, 1)
            drawView(view)
            scrollView.scrollTo(0, 1)
            assertEquals(listOf(subtreeEvent()), sink.events)
            scrollView.scrollTo(0, 2)
            assertEquals(listOf(subtreeEvent(), subtreeEvent()), sink.events)

            focusAndHoverFirstItem(view)
            sink.events.clear()
            sink.enabled = false
            val provider = requireNotNull(view.accessibilityNodeProvider)
            val secondId = view.virtualIdFor(view.nativeAccessibilityItems[1])
            provider.performAction(secondId, AccessibilityNodeInfo.ACTION_ACCESSIBILITY_FOCUS, null)
            view.setXhtml(KumiNativeRendererSample.verticalXhtmlFixture)
            view.relayoutForViewport(scrollView.width - 1, scrollView.height)
            scrollView.scrollTo(0, 3)
            drawView(view)
            dispatchHover(view, 1f, 1f)
            assertTrue(sink.events.isEmpty())
        }
    }

    @Test
    fun scrollingRefreshesVisibleAccessibilitySourceRanges() {
        withFixtureScrollView(KumiNativeRendererSample.longXhtmlFixture(64)) { scrollView ->
            val view = scrollView.textView
            drawView(view)
            val firstRanges = view.nativeAccessibilityItems.map { it.sourceStart to it.sourceEnd }
            val maximumScroll = (view.contentHeight - scrollView.height).coerceAtLeast(0)
            assertTrue("fixture did not create scrollable content", maximumScroll > 0)

            scrollView.scrollTo(0, minOf(maximumScroll, scrollView.height))
            drawView(view)
            val scrolledRanges = view.nativeAccessibilityItems.map { it.sourceStart to it.sourceEnd }

            assertTrue(firstRanges.isNotEmpty())
            assertTrue(scrolledRanges.isNotEmpty())
            assertNotEquals(firstRanges, scrolledRanges)
            assertTrue(scrolledRanges.minOf { it.first } > firstRanges.minOf { it.first })
        }
    }

    @Test
    fun verticalDemoCanReachLastColumnOnANarrowScreen() {
        val context = ApplicationProvider.getApplicationContext<android.content.Context>()
        val intent = Intent(context, KumiNativeDemoActivity::class.java).apply {
            putExtra(KumiNativeDemoActivity.VERTICAL_DEMO_EXTRA, true)
        }
        ActivityScenario.launch<KumiNativeDemoActivity>(intent).use { scenario ->
            scenario.onActivity { activity ->
                val reader = activity.surface
                layoutView(reader, 320, 960)
                assertTrue(reader.limit > 0)
                assertEquals(0f, reader.distance)
                drawView(reader)
                assertTrue(reader.createAccessibilityNodeInfo().text.contains("始発"))
                reader.seek(reader.limit)
                drawView(reader)
                assertTrue(reader.createAccessibilityNodeInfo().text.contains("同じだった"))
            }
        }
    }

    @Test
    fun verticalDemoDrawsPayloadsIntoViewPixels() {
        val context = ApplicationProvider.getApplicationContext<android.content.Context>()
        val intent = Intent(context, KumiNativeDemoActivity::class.java).apply {
            putExtra(KumiNativeDemoActivity.VERTICAL_DEMO_EXTRA, true)
        }

        ActivityScenario.launch<KumiNativeDemoActivity>(intent).use { scenario ->
            scenario.onActivity { activity ->
                val view = activity.surface
                val bitmap = Bitmap.createBitmap(view.width, view.height, Bitmap.Config.ARGB_8888)
                view.draw(Canvas(bitmap))
                val verticalLayoutBuildCount = view.ink.verticalLayoutBuildCount
                view.draw(Canvas(bitmap))
                var nonWhitePixels = 0
                for (y in 0 until minOf(view.height, 600) step 4) {
                    for (x in view.width / 2 until view.width step 4) {
                        val pixel = bitmap.getPixel(x, y)
                        if (
                            Color.alpha(pixel) > 0 &&
                            (Color.red(pixel) < 245 || Color.green(pixel) < 245 || Color.blue(pixel) < 245)
                        ) {
                            nonWhitePixels += 1
                        }
                    }
                }

                assertTrue("no vertical text callbacks", view.ink.lastFrameTextRunCount > 0)
                assertTrue("no vertical ruby callbacks", view.ink.lastFrameRubyCount > 0)
                assertTrue("no vertical atom callbacks", view.ink.lastFrameInlineAtomCount > 0)
                assertTrue("vertical layout cache was not populated", verticalLayoutBuildCount > 0)
                assertTrue(
                    "cached vertical runs were measured again",
                    view.ink.verticalLayoutBuildCount == verticalLayoutBuildCount,
                )
                assertTrue("vertical payloads produced no visible pixels", nonWhitePixels > 0)
            }
        }
    }

    @Test
    fun verticalMarksStayInUpperRightAcrossFonts() {
        InstrumentationRegistry.getInstrumentation().runOnMainSync {
            val view = KumiNativeTextView(ApplicationProvider.getApplicationContext())
            val marks = "、。，．"
            for (family in listOf("system", "serif", "sans-serif")) {
                val bitmap = Bitmap.createBitmap(64, marks.length * 64, Bitmap.Config.ARGB_8888)
                view.paintReader(Canvas(bitmap)) {
                    view.drawTextRun(0, 0, marks, family, 0f, 0f, 64f, bitmap.height.toFloat(),
                        0f, 64f, 400, 64f, 0x000000ff, 1)
                }
                // 小さな記号だけのずれが画面全体の差分に埋もれないよう、文字枠ごとに検査する。
                marks.forEachIndexed { row, mark ->
                    val ink = Rect()
                    var n = 0L
                    var sx = 0L
                    var sy = 0L
                    var sxy = 0L
                    for (y in 0 until 64) for (x in 0 until 64) {
                        if (Color.alpha(bitmap.getPixel(x, row * 64 + y)) > 64) {
                            ink.union(x, y, x + 1, y + 1)
                            n++
                            sx += x
                            sy += y
                            sxy += x * y
                        }
                    }
                    // 画面上で右下がりなら、黒い画素の x と y の共分散が正になる。
                    if (mark == '、') {
                        assertTrue("$family の読点が右下がりではない", n * sxy > sx * sy)
                    }
                    assertTrue("$family $mark の墨が右上にない $ink",
                        !ink.isEmpty && abs(ink.exactCenterX() - 48f) <= 3f &&
                            abs(ink.exactCenterY() - 16f) <= 3f)
                }
            }
        }
    }

    @Test
    fun verticalLongSoundMarkDrawsAsVerticalStroke() {
        val fixture =
            """<html><body style="writing-mode: vertical-rl"><p>ー</p></body></html>"""
        withFixtureView(fixture) { view ->
            val bitmap = Bitmap.createBitmap(view.width, view.height, Bitmap.Config.ARGB_8888)
            view.draw(Canvas(bitmap))
            var minimumX = bitmap.width
            var maximumX = -1
            var minimumY = bitmap.height
            var maximumY = -1
            for (y in 0 until bitmap.height) {
                for (x in 0 until bitmap.width) {
                    val pixel = bitmap.getPixel(x, y)
                    if (
                        Color.alpha(pixel) > 32 &&
                        (Color.red(pixel) < 245 ||
                            Color.green(pixel) < 245 ||
                            Color.blue(pixel) < 245)
                    ) {
                        minimumX = minOf(minimumX, x)
                        maximumX = maxOf(maximumX, x)
                        minimumY = minOf(minimumY, y)
                        maximumY = maxOf(maximumY, y)
                    }
                }
            }

            assertTrue("long sound mark produced no pixels", maximumX >= minimumX)
            val pixelWidth = maximumX - minimumX + 1
            val pixelHeight = maximumY - minimumY + 1
            assertTrue(
                "long sound mark is not vertical: ${pixelWidth}x${pixelHeight}",
                pixelHeight > pixelWidth,
            )
        }
    }

    private fun verticalLayout(text: String, height: Float): KumiVerticalRunLayout {
        val paint = android.graphics.Paint().apply { textSize = 10f }
        return KumiVerticalTextLayout.create(text, height, paint, paint)
    }

    @Test
    fun verticalTextLayoutKeepsCjkUprightAndRotatesLatin() {
        val layout = verticalLayout("縦A", 30f)

        assertTrue(layout.cells.size == 2)
        assertTrue(!layout.cells[0].rotateClockwise)
        assertTrue(layout.cells[1].rotateClockwise)
        val width = android.graphics.Paint().apply { textSize = 10f }.measureText("A")
        val split = 30f * 10f / (10f + width)
        assertEquals(split * 0.5f, layout.cells[0].centerY, 0.01f)
        assertEquals((split + 30f) * 0.5f, layout.cells[1].centerY, 0.01f)
    }

    @Test
    fun verticalFormsAreSharedAcrossAndroidApiLevels() {
        val layout = verticalLayout("漢😀か\u3099。、ー「」A", 90f)
        assertEquals(listOf(false, false, false, false, false, true, true, true, true),
            layout.cells.map { it.rotateClockwise })
        assertEquals("か\u3099", layout.cells[2].text)
    }

    @Test
    fun verticalTextLayoutFillsTheRunHeightDeterministically() {
        val layout = verticalLayout("本文。", 40f)

        assertTrue(abs(layout.cells.first().startY) < 0.01f)
        assertTrue(abs(layout.cells.last().endY - 40f) < 0.01f)
    }

    @Test
    fun verticalTextLayoutKeepsCombiningCharactersInOneCell() {
        val layout = verticalLayout("か\u3099A", 20f)

        assertTrue(layout.cells.size == 2)
        assertTrue(layout.cells.first().text == "か\u3099")
        assertTrue(!layout.cells.first().rotateClockwise)
        assertTrue(layout.cells.last().rotateClockwise)
    }

    @Test
    fun verticalXhtmlReachesEveryTextDrawKind() {
        val sink = KumiNativeRendererSample().recordVisibleVerticalXhtmlFixture()

        assertTrue("missing vertical text run in ${sink.events}", sink.hasVerticalTextRun)
        assertTrue("missing vertical ruby in ${sink.events}", sink.hasVerticalRuby)
        assertTrue("missing vertical inline atom in ${sink.events}", sink.hasVerticalInlineAtom)
        assertTrue(
            "vertical fixture long sound mark did not reach a draw callback: ${sink.events}",
            sink.events.any {
                it is KumiNativeRendererSample.DrawEvent.TextRun && it.text.contains("ページ")
            },
        )
    }

    @Test
    fun hostShaperKeepsLogicalAdvancesAcrossDisplayDensities() {
        val unitDensityAdvance = KumiNativeRendererSample.AndroidPaintHostShaper(1f)
            .shapeRun("本文", "system", 16f, 400, 24f, 0)
            .sum()
        val highDensityAdvance = KumiNativeRendererSample.AndroidPaintHostShaper(3f)
            .shapeRun("本文", "system", 16f, 400, 24f, 0)
            .sum()

        assertTrue(abs(unitDensityAdvance - highDensityAdvance) < 1f)
    }

    @Test
    fun visibleXhtmlFixtureSmoke() {
        val result = KumiNativeRendererUsageSmoke.runVisibleXhtmlFixtureSmoke()

        assertTrue(result.hasExpectedFixturePayloads)
        assertTrue(result.hasSingleVisibleDrawPass)
        assertTrue(result.hasHostShaperCallbacks)
        assertTrue(result.hasExpectedFixtureTexts)
        assertTrue(result.hasExpectedFixtureGeometry)
        assertTrue(result.hasExpectedFixtureStyles)
        assertTrue(result.hasExpectedFixtureSourceMapping)
        assertTrue(result.hasVisiblePayloadSourceMapping)
        assertTrue(result.layoutFreed)
        assertTrue(result.layoutPassCount == 1)
        assertTrue(result.drawVisibleCallCount == 1)
        assertTrue(result.hostShapeRunCount > 0)
        assertTrue(result.visiblePayloadSourceMatchCount > 0)
        assertTrue(result.visiblePayloadSourceMismatchCount == 0)
        assertTrue(result.textRunCount > 0)
        assertTrue(result.rubyCount > 0)
        assertTrue(result.inlineAtomCount > 0)
        assertTrue(result.imageCount > 0)
    }

    @Test
    fun scrollingXhtmlFixtureSmoke() {
        val result = KumiNativeRendererUsageSmoke.runScrollingXhtmlFixtureSmoke()

        assertTrue(result.hasExpectedFixturePayloads)
        assertTrue(result.hasExpectedFixtureTexts)
        assertTrue(result.hasExpectedFixtureGeometry)
        assertTrue(result.hasExpectedFixtureStyles)
        assertTrue(result.hasExpectedFixtureSourceMapping)
        assertTrue(result.hasScrollableContent)
        assertTrue(result.hasFullScrollRange)
        assertTrue(result.hasMultiFrameVisibleChunks)
        assertTrue(result.hasRetainedLayoutAcrossScrollFrames)
        assertTrue(result.hasHostShaperCallbacks)
        assertTrue(result.hasStableVisibleBuffer)
        assertTrue(result.hasScrolledVisibleChunkRange)
        assertTrue(result.hasScrolledDrawEventRange)
        assertTrue(result.hasVisibleChunkPayloadSlices)
        assertTrue(result.hasVisiblePayloadSourceMapping)
        assertTrue(result.hasMultiFrameVisiblePayloads)
        assertTrue(result.hasMultiFrameFixturePayloads)
        assertTrue(result.layoutFreed)
        assertTrue(result.layoutPassCount == 1)
        assertTrue(result.drawVisibleCallCount == result.frameCount)
        assertTrue(result.hostShapeRunCount > 0)
        assertTrue(result.frameCount > 0)
        assertTrue(result.visibleChunkCount > 0)
        assertTrue(result.visibleBufferResizeCount == 0)
        assertTrue(result.visibleChunkIndexSpan > 0)
        assertTrue(result.drawEventYSpan > result.viewportHeight)
        assertTrue(result.visiblePayloadSliceCount > 0)
        assertTrue(result.visiblePayloadSliceFrameCount > 1)
        assertTrue(result.visiblePayloadSourceMatchCount > 0)
        assertTrue(result.visiblePayloadSourceMismatchCount == 0)
        assertTrue(result.visibleChunkFrameCount > 1)
        assertTrue(result.visibleFrameCount > 1)
        assertTrue(result.textRunFrameCount > 1)
        assertTrue(result.rubyFrameCount > 1)
        assertTrue(result.inlineAtomFrameCount > 1)
        assertTrue(result.imageFrameCount > 1)
        assertTrue(result.contentHeight > result.viewportHeight)
        assertTrue(result.lastViewportY + result.viewportHeight <= result.contentHeight)
        assertTrue(result.textRunCount > 0)
        assertTrue(result.rubyCount > 0)
        assertTrue(result.inlineAtomCount > 0)
        assertTrue(result.imageCount > 0)
    }

    private fun withFixtureView(
        fixture: String,
        assertion: (KumiNativeTextView) -> Unit,
    ) {
        withFixtureScrollView(fixture) { scrollView -> assertion(scrollView.textView) }
    }

    private fun withFixtureScrollView(
        fixture: String,
        assertion: (KumiNativeScrollView) -> Unit,
    ) {
        val context = ApplicationProvider.getApplicationContext<android.content.Context>()
        val intent = Intent(context, KumiNativeDemoActivity::class.java).apply {
            putExtra(KumiNativeDemoActivity.GOLDEN_CAPTURE_EXTRA, true)
        }
        ActivityScenario.launch<KumiNativeDemoActivity>(intent).use { scenario ->
            scenario.onActivity { activity ->
                val displayMetrics = activity.resources.displayMetrics
                layoutView(
                    activity.scrollView,
                    displayMetrics.widthPixels,
                    displayMetrics.heightPixels,
                )
                val view = activity.scrollView.textView
                activity.scrollView.setXhtml(fixture)
                layoutView(
                    activity.scrollView,
                    displayMetrics.widthPixels,
                    displayMetrics.heightPixels,
                )
                drawView(view)
                assertion(activity.scrollView)
            }
        }
    }

    private fun focusAndHoverFirstItem(view: KumiNativeTextView) {
        val provider = requireNotNull(view.accessibilityNodeProvider)
        val item = view.nativeAccessibilityItems.first()
        val virtualId = view.virtualIdFor(item)
        val node = requireNotNull(provider.createAccessibilityNodeInfo(virtualId))
        val bounds = Rect()
        node.getBoundsInParent(bounds)
        assertTrue(provider.performAction(virtualId, AccessibilityNodeInfo.ACTION_ACCESSIBILITY_FOCUS, null))
        dispatchHover(view, bounds.centerX().toFloat(), bounds.centerY().toFloat())
    }

    private fun KumiNativeTextView.virtualIdFor(
        item: KumiNativeRendererSample.AccessibilityItem,
    ): Int = requireNotNull(nativeAccessibilityVirtualId(item.recordIndex)) {
        "missing virtual id for accessibility record ${item.recordIndex}"
    }

    private fun nativeActionFor(
        item: KumiNativeRendererSample.AccessibilityItem,
        sourceGeneration: ULong,
        kind: NativeAction.Kind,
    ) = NativeAction(
        sourceGeneration = sourceGeneration,
        documentVersion = 1uL,
        actionId = 1uL,
        sectionId = item.sectionId.toUInt(),
        sourceStart = item.sourceStart.toUInt(),
        sourceEnd = item.sourceEnd.toUInt(),
        kind = kind,
    )

    private fun dispatchHover(view: KumiNativeTextView, x: Float, y: Float) {
        dispatchHover(view, MotionEvent.ACTION_HOVER_ENTER, x, y)
    }

    private fun dispatchHover(view: KumiNativeTextView, action: Int, x: Float, y: Float) {
        dispatchHoverResult(view, action, x, y)
    }

    private fun dispatchHoverResult(
        view: KumiNativeTextView,
        action: Int,
        x: Float,
        y: Float,
    ): Boolean {
        val event = MotionEvent.obtain(0L, 0L, action, x, y, 0)
        return try {
            view.handleAccessibilityHoverEvent(event)
        } finally {
            event.recycle()
        }
    }

    private fun KumiNativeRendererSample.AccessibilitySink.recordSyntheticAccessibility(
        recordIndex: Int,
        label: String,
    ) {
        recordAccessibility(
            recordIndex,
            0,
            0,
            recordIndex,
            0,
            KumiNativeRendererSample.ACCESSIBILITY_ROLE_TEXT,
            recordIndex,
            recordIndex + 1,
            0f,
            0f,
            40f,
            40f,
            label,
            0L,
        )
    }

    private fun assertCleanupEvents(oldId: Int, events: List<AccessibilityEventTuple>) {
        assertEquals(
            listOf(
                AccessibilityEventTuple(AccessibilityEvent.TYPE_VIEW_ACCESSIBILITY_FOCUS_CLEARED, oldId, 0),
                AccessibilityEventTuple(AccessibilityEvent.TYPE_VIEW_HOVER_EXIT, oldId, 0),
                subtreeEvent(),
            ),
            events,
        )
    }

    private fun assertStrongCleanupStates(
        oldId: Int,
        observations: List<AccessibilityEventObservation>,
    ) {
        assertEquals(3, observations.size)
        assertEquals(
            listOf(
                AccessibilityEventTuple(AccessibilityEvent.TYPE_VIEW_ACCESSIBILITY_FOCUS_CLEARED, oldId, 0),
                AccessibilityEventTuple(AccessibilityEvent.TYPE_VIEW_HOVER_EXIT, oldId, 0),
                subtreeEvent(),
            ),
            observations.map { it.event },
        )
        assertTrue(observations.take(2).all { oldId in it.state.virtualIds })
        assertTrue(observations.take(2).none { it.state.hasLayout })
        assertTrue(observations.take(2).all { !it.state.isDirty && !it.state.isBuilding })
        assertTrue(observations.take(2).all {
            it.state.focusedVirtualId == oldId && it.state.hoveredVirtualId == oldId
        })
        val subtreeState = observations.last().state
        assertTrue(subtreeState.virtualIds.isEmpty())
        assertTrue(subtreeState.hasLayout)
        assertTrue(subtreeState.isDirty)
        assertTrue(!subtreeState.isBuilding)
        assertEquals(View.NO_ID, subtreeState.focusedVirtualId)
        assertEquals(View.NO_ID, subtreeState.hoveredVirtualId)
    }

    private fun subtreeEvent() = AccessibilityEventTuple(
        AccessibilityEvent.TYPE_WINDOW_CONTENT_CHANGED,
        View.NO_ID,
        AccessibilityEvent.CONTENT_CHANGE_TYPE_SUBTREE,
    )

    private fun drawView(view: View) {
        val bitmap = Bitmap.createBitmap(view.width, view.height, Bitmap.Config.ARGB_8888)
        view.draw(Canvas(bitmap))
    }

    private fun sendFrameworkScrolledEvent(scrollView: KumiNativeScrollView) {
        val event = AccessibilityEvent.obtain(AccessibilityEvent.TYPE_VIEW_SCROLLED)
        try {
            scrollView.sendAccessibilityEventUnchecked(event)
        } finally {
            event.recycle()
        }
    }

    private fun layoutView(view: View, width: Int, height: Int) {
        view.measure(
            View.MeasureSpec.makeMeasureSpec(width, View.MeasureSpec.EXACTLY),
            View.MeasureSpec.makeMeasureSpec(height, View.MeasureSpec.EXACTLY),
        )
        view.layout(0, 0, width, height)
    }

    private fun pointerEvent(
        downTime: Long,
        eventTime: Long,
        actionMasked: Int,
        actionIndex: Int,
        vararg points: Pair<Float, Float>,
    ): MotionEvent {
        val properties = Array(points.size) { index ->
            MotionEvent.PointerProperties().apply {
                id = index
                toolType = MotionEvent.TOOL_TYPE_FINGER
            }
        }
        val coordinates = Array(points.size) { index ->
            MotionEvent.PointerCoords().apply {
                x = points[index].first
                y = points[index].second
                pressure = 1f
                size = 1f
            }
        }
        val action = actionMasked or (actionIndex shl MotionEvent.ACTION_POINTER_INDEX_SHIFT)
        return MotionEvent.obtain(
            downTime,
            eventTime,
            action,
            points.size,
            properties,
            coordinates,
            0,
            0,
            1f,
            1f,
            0,
            0,
            0,
            0,
        )
    }

    private data class AccessibilityEventTuple(
        val eventType: Int,
        val virtualId: Int,
        val contentChangeTypes: Int,
    )

    private data class AccessibilityEventObservation(
        val event: AccessibilityEventTuple,
        val state: KumiNativeTextView.AccessibilityStateSnapshot,
    )

    private data class ReentrantEventObservation(
        val event: AccessibilityEventTuple,
        val state: KumiNativeTextView.AccessibilityStateSnapshot,
        val accessorIds: List<Int>,
        val providerChildCount: Int,
        val hasFocusedNode: Boolean,
        val oldItemQueryable: Boolean,
        val oldItemAccessibilityFocused: Boolean,
    )

    private class RecordingAccessibilityEventSink(
        var enabled: Boolean = true,
        var touchExplorationEnabled: Boolean = true,
    ) : KumiNativeTextView.AccessibilityEventSink {
        val events = mutableListOf<AccessibilityEventTuple>()
        var onEvent: ((AccessibilityEventTuple) -> Unit)? = null

        override val isEnabled: Boolean
            get() = enabled
        override val isTouchExplorationEnabled: Boolean
            get() = touchExplorationEnabled

        override fun send(
            eventType: Int,
            virtualId: Int,
            contentChangeTypes: Int,
            item: KumiNativeRendererSample.AccessibilityItem?,
        ) {
            val event = AccessibilityEventTuple(eventType, virtualId, contentChangeTypes)
            events.add(event)
            onEvent?.invoke(event)
        }
    }

    private class RecordingNativeAccessibilitySink : KumiNativeRendererSample.AccessibilitySink {
        val items = mutableListOf<KumiNativeRendererSample.AccessibilityItem>()
        var actionCallbackCount = 0

        override fun recordAccessibilityAction(
            documentVersionBits: Long,
            actionIdBits: Long,
            sectionIdBits: Int,
            sourceStartBits: Int,
            sourceEndBits: Int,
            actionKind: Int,
            payload: String,
        ) {
            actionCallbackCount += 1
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
                KumiNativeRendererSample.AccessibilityItem(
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

    private fun sourceRange(content: String, source: String): ExpectedSourceRange {
        val utf16Start = content.indexOf(source)
        check(utf16Start >= 0)
        val start = content.codePointCount(0, utf16Start)
        return ExpectedSourceRange(start, start + source.codePointCount(0, source.length))
    }

}

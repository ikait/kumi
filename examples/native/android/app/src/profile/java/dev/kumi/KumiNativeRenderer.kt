package dev.kumi

import android.graphics.Paint
import android.graphics.Typeface
import android.os.Build
import dev.kumi.sample.KumiNativeProfileRecorder
import dev.kumi.sample.KumiNativeProfileRecorderState
import dev.kumi.sample.kumiProfileHostShapeRun
import java.util.Locale

class KumiNativeRenderer {
    data class AccessibilityItem(
        val recordIndex: Int,
        val sectionId: Int,
        val chunkId: Int,
        val rangeIndex: Int,
        val rectIndex: Int,
        val role: Int,
        val sourceStart: Int,
        val sourceEnd: Int,
        val x: Float,
        val y: Float,
        val width: Float,
        val height: Float,
        val label: String,
        val actionId: ULong = 0uL,
    )

    interface AccessibilitySink {
        fun recordAccessibilityAction(
            documentVersionBits: Long,
            actionIdBits: Long,
            sectionIdBits: Int,
            sourceStartBits: Int,
            sourceEndBits: Int,
            actionKind: Int,
            payload: String,
        )

        fun recordAccessibility(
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
        )
    }

    internal fun interface ActionSink {
        fun recordAction(
            sourceGenerationBits: Long,
            documentVersionBits: Long,
            actionIdBits: Long,
            sectionIdBits: Int,
            sourceStartBits: Int,
            sourceEndBits: Int,
            actionKind: Int,
            payload: String,
            layoutGenerationBits: Long,
        )
    }

    interface HostShaper {
        fun shapeRun(
            text: String,
            fontFamily: String,
            fontSize: Float,
            fontWeight: Int,
            lineHeight: Float,
            writingMode: Int,
        ): FloatArray

        /**
         * palt（縦書きでは vpal）を指定した段落で、文字ごとに書体が前と後ろから除く空きを、
         * 文字の大きさに対する倍率で並べて返す。null なら詰めずに組む。
         */
        fun proportionalTrims(
            text: String,
            fontFamily: String,
            fontWeight: Int,
            writingMode: Int,
        ): FloatArray? = null
    }

    class AndroidPaintHostShaper(
        private val displayDensity: Float = 1f,
    ) : HostShaper {
        private val paint = Paint(Paint.ANTI_ALIAS_FLAG).apply { textLocale = Locale.JAPANESE }
        private val proportionalMetrics by lazy { KumiProportionalMetrics() }

        init {
            require(displayDensity > 0f)
        }

        override fun shapeRun(
            text: String,
            fontFamily: String,
            fontSize: Float,
            fontWeight: Int,
            lineHeight: Float,
            writingMode: Int,
        ): FloatArray = kumiProfileHostShapeRun {
            paint.textSize = fontSize * displayDensity
            paint.typeface = typeface(fontFamily, fontWeight)

            val utf16Advances = FloatArray(text.length)
            paint.getTextWidths(text, utf16Advances)

            val codepointCount = text.codePointCount(0, text.length)
            val advances = FloatArray(codepointCount)
            var utf16Index = 0
            var outputIndex = 0
            while (utf16Index < text.length) {
                val codepoint = text.codePointAt(utf16Index)
                val charCount = Character.charCount(codepoint)
                var advance = 0f
                for (offset in 0 until charCount) {
                    advance += utf16Advances[utf16Index + offset]
                }
                advances[outputIndex] = advance / displayDensity
                utf16Index += charCount
                outputIndex += 1
            }
            advances
        }

        override fun proportionalTrims(
            text: String,
            fontFamily: String,
            fontWeight: Int,
            writingMode: Int,
        ): FloatArray {
            paint.typeface = typeface(fontFamily, fontWeight)
            return proportionalMetrics.measure(text, paint, writingMode == 1)
        }

        private fun typeface(fontFamily: String, fontWeight: Int): Typeface {
            val family = fontFamily.takeUnless { it == "system" }
            return if (Build.VERSION.SDK_INT >= Build.VERSION_CODES.P) {
                Typeface.create(Typeface.create(family, Typeface.NORMAL), fontWeight, false)
            } else {
                val style = if (fontWeight >= 700) Typeface.BOLD else Typeface.NORMAL
                Typeface.create(family, style)
            }
        }
    }

    class CountingHostShaper(
        private val delegate: HostShaper,
    ) : HostShaper {
        var shapeRunCount: Int = 0
            private set

        override fun shapeRun(
            text: String,
            fontFamily: String,
            fontSize: Float,
            fontWeight: Int,
            lineHeight: Float,
            writingMode: Int,
        ): FloatArray {
            shapeRunCount += 1
            return delegate.shapeRun(text, fontFamily, fontSize, fontWeight, lineHeight, writingMode)
        }

        override fun proportionalTrims(
            text: String,
            fontFamily: String,
            fontWeight: Int,
            writingMode: Int,
        ): FloatArray? = delegate.proportionalTrims(text, fontFamily, fontWeight, writingMode)
    }

    interface DrawSink {
        fun drawTextRun(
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
        )

        fun drawRuby(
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
        )

        fun drawInlineAtom(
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
        )

        fun drawImage(
            sectionId: Int,
            chunkId: Int,
            assetId: Int,
            x: Float,
            y: Float,
            width: Float,
            height: Float,
            intrinsicWidth: Float,
            intrinsicHeight: Float,
        )
    }

    sealed class DrawEvent {
        data class TextRun(
            val sectionId: Int,
            val chunkId: Int,
            val text: String,
            val fontFamily: String,
            val x: Float,
            val y: Float,
            val width: Float,
            val height: Float,
            val baseline: Float,
            val fontSize: Float,
            val fontWeight: Int,
            val lineHeight: Float,
            val colorRgba: Int,
            val writingMode: Int,
        ) : DrawEvent()

        data class Ruby(
            val sectionId: Int,
            val chunkId: Int,
            val text: String,
            val fontFamily: String,
            val baseX: Float,
            val baseY: Float,
            val baseWidth: Float,
            val baseHeight: Float,
            val rubyX: Float,
            val rubyY: Float,
            val rubyWidth: Float,
            val rubyHeight: Float,
            val fontSize: Float,
            val fontWeight: Int,
            val lineHeight: Float,
            val colorRgba: Int,
            val writingMode: Int,
        ) : DrawEvent()

        data class InlineAtom(
            val sectionId: Int,
            val chunkId: Int,
            val kind: Int,
            val text: String,
            val fontFamily: String,
            val x: Float,
            val y: Float,
            val width: Float,
            val height: Float,
            val fontSize: Float,
            val fontWeight: Int,
            val lineHeight: Float,
            val colorRgba: Int,
            val writingMode: Int,
        ) : DrawEvent()

        data class Image(
            val sectionId: Int,
            val chunkId: Int,
            val assetId: Int,
            val x: Float,
            val y: Float,
            val width: Float,
            val height: Float,
            val intrinsicWidth: Float,
            val intrinsicHeight: Float,
        ) : DrawEvent()
    }

    class RecordingDrawSink : DrawSink {
        val events = mutableListOf<DrawEvent>()

        val textRunCount: Int
            get() = events.count { it is DrawEvent.TextRun }

        val rubyCount: Int
            get() = events.count { it is DrawEvent.Ruby }

        val inlineAtomCount: Int
            get() = events.count { it is DrawEvent.InlineAtom }

        val imageCount: Int
            get() = events.count { it is DrawEvent.Image }

        val hasExpectedFixtureTexts: Boolean
            get() =
                events.any { it is DrawEvent.TextRun && it.text.contains("本文") } &&
                    events.any { it is DrawEvent.Ruby && it.text.contains("かん") } &&
                    events.any { it is DrawEvent.InlineAtom && it.text.contains("12") }

        val hasPositiveTextRunGeometry: Boolean
            get() = events.any {
                it is DrawEvent.TextRun && it.width > 0f && it.height > 0f && it.fontSize > 0f && it.lineHeight > 0f
            }

        val hasPositiveRubyGeometry: Boolean
            get() = events.any {
                it is DrawEvent.Ruby && it.baseWidth > 0f && it.baseHeight > 0f &&
                    it.rubyWidth > 0f && it.rubyHeight > 0f && it.fontSize > 0f && it.lineHeight > 0f
            }

        val hasPositiveInlineAtomGeometry: Boolean
            get() = events.any {
                it is DrawEvent.InlineAtom && it.width > 0f && it.height > 0f && it.fontSize > 0f && it.lineHeight > 0f
            }

        val hasPositiveImageGeometry: Boolean
            get() = events.any {
                it is DrawEvent.Image && it.width > 0f && it.height > 0f &&
                    it.intrinsicWidth > 0f && it.intrinsicHeight > 0f
            }

        val hasExpectedFixtureGeometry: Boolean
            get() = hasPositiveTextRunGeometry && hasPositiveRubyGeometry &&
                hasPositiveInlineAtomGeometry && hasPositiveImageGeometry

        val hasStyledTextRun: Boolean
            get() = events.any {
                it is DrawEvent.TextRun && it.fontFamily.isNotEmpty() && it.fontWeight > 0 && it.colorRgba != 0
            }

        val hasStyledRuby: Boolean
            get() = events.any {
                it is DrawEvent.Ruby && it.fontFamily.isNotEmpty() && it.fontWeight > 0 && it.colorRgba != 0
            }

        val hasStyledInlineAtom: Boolean
            get() = events.any {
                it is DrawEvent.InlineAtom && it.fontFamily.isNotEmpty() && it.fontWeight > 0 && it.colorRgba != 0
            }

        val hasExpectedFixtureStyles: Boolean
            get() = hasStyledTextRun && hasStyledRuby && hasStyledInlineAtom

        val hasVerticalTextRun: Boolean
            get() = events.any { event ->
                event is DrawEvent.TextRun && event.writingMode == WRITING_MODE_VERTICAL_RL
            }

        val hasVerticalRuby: Boolean
            get() = events.any { event ->
                event is DrawEvent.Ruby && event.writingMode == WRITING_MODE_VERTICAL_RL
            }

        val hasVerticalInlineAtom: Boolean
            get() = events.any { event ->
                event is DrawEvent.InlineAtom && event.writingMode == WRITING_MODE_VERTICAL_RL
            }

        val hasMappedTextRun: Boolean
            get() = events.any { it is DrawEvent.TextRun && it.sectionId == 0 && it.chunkId == 0 }

        val hasMappedRuby: Boolean
            get() = events.any { it is DrawEvent.Ruby && it.sectionId == 0 && it.chunkId == 0 }

        val hasMappedInlineAtom: Boolean
            get() = events.any { it is DrawEvent.InlineAtom && it.sectionId == 0 && it.chunkId == 0 }

        val hasMappedImage: Boolean
            get() = events.any { it is DrawEvent.Image && it.sectionId == 0 && it.chunkId == 0 }

        val hasExpectedFixtureSourceMapping: Boolean
            get() = hasMappedTextRun && hasMappedRuby && hasMappedInlineAtom && hasMappedImage

        val drawEventYSpan: Float
            get() {
                if (events.isEmpty()) {
                    return 0f
                }
                var minY = Float.POSITIVE_INFINITY
                var maxY = Float.NEGATIVE_INFINITY
                for (event in events) {
                    val y = drawEventY(event)
                    minY = minOf(minY, y)
                    maxY = maxOf(maxY, y)
                }
                return maxY - minY
            }

        fun reset() {
            events.clear()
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
            events.add(
                DrawEvent.TextRun(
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
                ),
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
            events.add(
                DrawEvent.Ruby(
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
                ),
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
            events.add(
                DrawEvent.InlineAtom(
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
                ),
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
            events.add(
                DrawEvent.Image(
                    sectionId,
                    chunkId,
                    assetId,
                    x,
                    y,
                    width,
                    height,
                    intrinsicWidth,
                    intrinsicHeight,
                ),
            )
        }

        private fun drawEventY(event: DrawEvent): Float =
            when (event) {
                is DrawEvent.TextRun -> event.y
                is DrawEvent.Ruby -> minOf(event.baseY, event.rubyY)
                is DrawEvent.InlineAtom -> event.y
                is DrawEvent.Image -> event.y
            }
    }

    data class FixtureSmokeResult(
        val layoutPassCount: Int,
        val drawVisibleCallCount: Int,
        val hostShapeRunCount: Int,
        val textRunCount: Int,
        val rubyCount: Int,
        val inlineAtomCount: Int,
        val imageCount: Int,
        val visiblePayloadSourceMatchCount: Int,
        val visiblePayloadSourceMismatchCount: Int,
        val layoutFreed: Boolean,
        val hasExpectedFixtureTexts: Boolean,
        val hasExpectedFixtureGeometry: Boolean,
        val hasExpectedFixtureStyles: Boolean,
        val hasExpectedFixtureSourceMapping: Boolean,
    ) {
        val hasVisiblePayloadSourceMapping: Boolean
            get() = visiblePayloadSourceMatchCount > 0 && visiblePayloadSourceMismatchCount == 0

        val hasSingleVisibleDrawPass: Boolean
            get() = layoutPassCount == 1 && drawVisibleCallCount == 1

        val hasHostShaperCallbacks: Boolean
            get() = hostShapeRunCount > 0

        val hasExpectedFixturePayloads: Boolean
            get() = hasSingleVisibleDrawPass &&
                hasHostShaperCallbacks &&
                textRunCount > 0 && rubyCount > 0 && inlineAtomCount > 0 && imageCount > 0 &&
                hasVisiblePayloadSourceMapping &&
                layoutFreed && hasExpectedFixtureTexts && hasExpectedFixtureGeometry &&
                hasExpectedFixtureStyles && hasExpectedFixtureSourceMapping
    }

    data class ScrollSmokeResult(
        val frameCount: Int,
        val layoutPassCount: Int,
        val drawVisibleCallCount: Int,
        val hostShapeRunCount: Int,
        val visibleFrameCount: Int,
        val visibleChunkFrameCount: Int,
        val textRunFrameCount: Int,
        val rubyFrameCount: Int,
        val inlineAtomFrameCount: Int,
        val imageFrameCount: Int,
        val visibleChunkCount: Int,
        val visibleBufferResizeCount: Int,
        val visibleChunkIndexSpan: Int,
        val drawEventYSpan: Float,
        val visiblePayloadSliceFrameCount: Int,
        val visiblePayloadSliceCount: Int,
        val visiblePayloadSourceMatchCount: Int,
        val visiblePayloadSourceMismatchCount: Int,
        val contentHeight: Float,
        val viewportHeight: Float,
        val lastViewportY: Float,
        val textRunCount: Int,
        val rubyCount: Int,
        val inlineAtomCount: Int,
        val imageCount: Int,
        val layoutFreed: Boolean,
        val hasExpectedFixtureTexts: Boolean,
        val hasExpectedFixtureGeometry: Boolean,
        val hasExpectedFixtureStyles: Boolean,
        val hasExpectedFixtureSourceMapping: Boolean,
    ) {
        val hasMultiFrameVisiblePayloads: Boolean
            get() = visibleFrameCount >= frameCount.coerceAtMost(2)

        val hasMultiFrameVisibleChunks: Boolean
            get() = visibleChunkFrameCount >= frameCount.coerceAtMost(2)

        val hasStableVisibleBuffer: Boolean
            get() = visibleBufferResizeCount == 0

        val hasScrolledVisibleChunkRange: Boolean
            get() = visibleChunkIndexSpan > 0

        val hasScrolledDrawEventRange: Boolean
            get() = drawEventYSpan > viewportHeight

        val hasVisibleChunkPayloadSlices: Boolean
            get() = visiblePayloadSliceCount > 0 && visiblePayloadSliceFrameCount >= frameCount.coerceAtMost(2)

        val hasVisiblePayloadSourceMapping: Boolean
            get() = visiblePayloadSourceMatchCount > 0 && visiblePayloadSourceMismatchCount == 0

        val hasRetainedLayoutAcrossScrollFrames: Boolean
            get() = layoutPassCount == 1 && drawVisibleCallCount == frameCount

        val hasHostShaperCallbacks: Boolean
            get() = hostShapeRunCount > 0

        val hasMultiFrameFixturePayloads: Boolean
            get() {
                val minimumFrames = frameCount.coerceAtMost(2)
                return textRunFrameCount >= minimumFrames &&
                    rubyFrameCount >= minimumFrames &&
                    inlineAtomFrameCount >= minimumFrames &&
                    imageFrameCount >= minimumFrames
            }

        val hasScrollableContent: Boolean
            get() = contentHeight > viewportHeight

        val hasFullScrollRange: Boolean
            get() = lastViewportY + viewportHeight <= contentHeight

        val hasExpectedFixturePayloads: Boolean
            get() = frameCount > 0 && visibleChunkCount > 0 &&
                hasRetainedLayoutAcrossScrollFrames &&
                hasHostShaperCallbacks &&
                textRunCount > 0 && rubyCount > 0 && inlineAtomCount > 0 && imageCount > 0 &&
                hasMultiFrameVisibleChunks && hasStableVisibleBuffer &&
                hasScrolledVisibleChunkRange && hasScrolledDrawEventRange &&
                hasVisibleChunkPayloadSlices &&
                hasVisiblePayloadSourceMapping &&
                hasMultiFrameVisiblePayloads && hasMultiFrameFixturePayloads &&
                hasScrollableContent && hasFullScrollRange &&
                layoutFreed && hasExpectedFixtureTexts && hasExpectedFixtureGeometry &&
                hasExpectedFixtureStyles && hasExpectedFixtureSourceMapping
    }

    fun layoutPlainText(
        contentUtf8: ByteArray,
        viewportWidth: Float,
        viewportHeight: Float,
    ): Long {
        validateAbiVersion()
        return layoutSource(
            contentUtf8 = contentUtf8,
            sourceFormat = SOURCE_FORMAT_PLAIN_TEXT,
            viewportWidth = viewportWidth,
            viewportHeight = viewportHeight,
            shaper = AndroidPaintHostShaper(),
        )
    }

    fun layoutXhtml(
        contentUtf8: ByteArray,
        viewportWidth: Float,
        viewportHeight: Float,
    ): Long {
        validateAbiVersion()
        return layoutSource(
            contentUtf8 = contentUtf8,
            sourceFormat = SOURCE_FORMAT_XHTML,
            viewportWidth = viewportWidth,
            viewportHeight = viewportHeight,
            shaper = AndroidPaintHostShaper(),
        )
    }

    fun layoutPlainText(
        contentUtf8: ByteArray,
        viewportWidth: Float,
        viewportHeight: Float,
        shaper: HostShaper,
    ): Long {
        validateAbiVersion()
        return layoutSource(
            contentUtf8 = contentUtf8,
            sourceFormat = SOURCE_FORMAT_PLAIN_TEXT,
            viewportWidth = viewportWidth,
            viewportHeight = viewportHeight,
            shaper = shaper,
        )
    }

    fun layoutXhtml(
        contentUtf8: ByteArray,
        viewportWidth: Float,
        viewportHeight: Float,
        shaper: HostShaper,
    ): Long {
        validateAbiVersion()
        return layoutSource(
            contentUtf8 = contentUtf8,
            sourceFormat = SOURCE_FORMAT_XHTML,
            viewportWidth = viewportWidth,
            viewportHeight = viewportHeight,
            shaper = shaper,
        )
    }

    fun validateAbiVersion() {
        val actual = abiVersion()
        check(actual == EXPECTED_ABI_VERSION) {
            "kumi_ffi ABI mismatch: expected $EXPECTED_ABI_VERSION, got $actual"
        }
    }

    fun smokeVisibleXhtmlFixture(
        viewportWidth: Float = 360f,
        viewportHeight: Float = 720f,
        shaper: HostShaper = AndroidPaintHostShaper(),
    ): FixtureSmokeResult {
        val countingShaper = CountingHostShaper(shaper)
        val layoutHandle = layoutXhtml(
            contentUtf8 = sampleXhtmlFixture.toByteArray(Charsets.UTF_8),
            viewportWidth = viewportWidth,
            viewportHeight = viewportHeight,
            shaper = countingShaper,
        )
        val sink = RecordingDrawSink()
        var layoutFreed = false
        try {
            drawVisible(
                layoutHandle = layoutHandle,
                viewportX = 0f,
                viewportY = 0f,
                viewportWidth = viewportWidth,
                viewportHeight = viewportHeight,
                sink = sink,
            )
            val visiblePayloadSourceMatchCount = lastVisiblePayloadSourceMatchCount(layoutHandle)
            val visiblePayloadSourceMismatchCount = lastVisiblePayloadSourceMismatchCount(layoutHandle)
            freeLayout(layoutHandle)
            layoutFreed = true
            return FixtureSmokeResult(
                layoutPassCount = 1,
                drawVisibleCallCount = 1,
                hostShapeRunCount = countingShaper.shapeRunCount,
                textRunCount = sink.textRunCount,
                rubyCount = sink.rubyCount,
                inlineAtomCount = sink.inlineAtomCount,
                imageCount = sink.imageCount,
                visiblePayloadSourceMatchCount = visiblePayloadSourceMatchCount,
                visiblePayloadSourceMismatchCount = visiblePayloadSourceMismatchCount,
                layoutFreed = layoutFreed,
                hasExpectedFixtureTexts = sink.hasExpectedFixtureTexts,
                hasExpectedFixtureGeometry = sink.hasExpectedFixtureGeometry,
                hasExpectedFixtureStyles = sink.hasExpectedFixtureStyles,
                hasExpectedFixtureSourceMapping = sink.hasExpectedFixtureSourceMapping,
            )
        } finally {
            if (!layoutFreed) {
                freeLayout(layoutHandle)
            }
        }
    }

    fun recordVisibleXhtmlFixture(
        viewportWidth: Float = 360f,
        viewportHeight: Float = 720f,
        shaper: HostShaper = AndroidPaintHostShaper(),
    ): RecordingDrawSink {
        val layoutHandle = layoutXhtml(
            contentUtf8 = sampleXhtmlFixture.toByteArray(Charsets.UTF_8),
            viewportWidth = viewportWidth,
            viewportHeight = viewportHeight,
            shaper = shaper,
        )
        val sink = RecordingDrawSink()
        try {
            drawVisible(
                layoutHandle = layoutHandle,
                viewportX = 0f,
                viewportY = 0f,
                viewportWidth = viewportWidth,
                viewportHeight = viewportHeight,
                sink = sink,
            )
            return sink
        } finally {
            freeLayout(layoutHandle)
        }
    }

    fun recordVisibleVerticalXhtmlFixture(
        viewportWidth: Float = 360f,
        viewportHeight: Float = 720f,
        shaper: HostShaper = AndroidPaintHostShaper(),
    ): RecordingDrawSink {
        val layoutHandle = layoutXhtml(
            contentUtf8 = verticalXhtmlFixture.toByteArray(Charsets.UTF_8),
            viewportWidth = viewportWidth,
            viewportHeight = viewportHeight,
            shaper = shaper,
        )
        val sink = RecordingDrawSink()
        try {
            drawVisible(
                layoutHandle = layoutHandle,
                viewportX = 0f,
                viewportY = 0f,
                viewportWidth = viewportWidth,
                viewportHeight = viewportHeight,
                sink = sink,
            )
            return sink
        } finally {
            freeLayout(layoutHandle)
        }
    }

    fun smokeScrollingXhtmlFixture(
        repetitions: Int = 32,
        frameCount: Int = 8,
        viewportWidth: Float = 360f,
        viewportHeight: Float = 720f,
        viewportStep: Float = 540f,
        shaper: HostShaper = AndroidPaintHostShaper(),
    ): ScrollSmokeResult {
        val frames = frameCount.coerceAtLeast(1)
        val countingShaper = CountingHostShaper(shaper)
        val layoutHandle = layoutXhtml(
            contentUtf8 = longXhtmlFixture(repetitions).toByteArray(Charsets.UTF_8),
            viewportWidth = viewportWidth,
            viewportHeight = viewportHeight,
            shaper = countingShaper,
        )
        val sink = RecordingDrawSink()
        var visibleFrameCount = 0
        var visibleChunkFrameCount = 0
        var visibleChunkCount = 0
        var textRunFrameCount = 0
        var rubyFrameCount = 0
        var inlineAtomFrameCount = 0
        var imageFrameCount = 0
        var visiblePayloadSliceFrameCount = 0
        var visiblePayloadSliceCount = 0
        var visiblePayloadSourceMatchCount = 0
        var visiblePayloadSourceMismatchCount = 0
        var minVisibleChunkIndex: Int? = null
        var maxVisibleChunkIndex: Int? = null
        val visibleBufferResizeCountBeforeScroll = visibleBufferResizeCount(layoutHandle)
        val measuredContentHeight = contentHeight(layoutHandle)
        val maximumViewportY = (measuredContentHeight - viewportHeight).coerceAtLeast(0f)
        val requestedLastViewportY = (frames - 1) * viewportStep
        val lastViewportY = minOf(requestedLastViewportY, maximumViewportY)
        var layoutFreed = false
        try {
            repeat(frames) { frame ->
                val eventCountBeforeFrame = sink.events.size
                val textRunCountBeforeFrame = sink.textRunCount
                val rubyCountBeforeFrame = sink.rubyCount
                val inlineAtomCountBeforeFrame = sink.inlineAtomCount
                val imageCountBeforeFrame = sink.imageCount
                val viewportY = if (frames == 1) {
                    0f
                } else {
                    lastViewportY * frame / (frames - 1)
                }
                val frameVisibleChunkCount = drawVisible(
                    layoutHandle = layoutHandle,
                    viewportX = 0f,
                    viewportY = viewportY,
                    viewportWidth = viewportWidth,
                    viewportHeight = viewportHeight,
                    sink = sink,
                )
                visibleChunkCount += frameVisibleChunkCount
                if (frameVisibleChunkCount > 0) {
                    visibleChunkFrameCount += 1
                    val frameStartChunkIndex = lastVisibleChunkStartIndex(layoutHandle)
                    val frameEndChunkIndex = lastVisibleChunkEndIndex(layoutHandle)
                    minVisibleChunkIndex = minOf(minVisibleChunkIndex ?: frameStartChunkIndex, frameStartChunkIndex)
                    maxVisibleChunkIndex = maxOf(maxVisibleChunkIndex ?: frameEndChunkIndex, frameEndChunkIndex)
                }
                val frameVisiblePayloadSliceCount = lastVisiblePayloadSliceCount(layoutHandle)
                visiblePayloadSliceCount += frameVisiblePayloadSliceCount
                if (frameVisiblePayloadSliceCount > 0) {
                    visiblePayloadSliceFrameCount += 1
                }
                visiblePayloadSourceMatchCount += lastVisiblePayloadSourceMatchCount(layoutHandle)
                visiblePayloadSourceMismatchCount += lastVisiblePayloadSourceMismatchCount(layoutHandle)
                if (sink.events.size > eventCountBeforeFrame) {
                    visibleFrameCount += 1
                }
                if (sink.textRunCount > textRunCountBeforeFrame) {
                    textRunFrameCount += 1
                }
                if (sink.rubyCount > rubyCountBeforeFrame) {
                    rubyFrameCount += 1
                }
                if (sink.inlineAtomCount > inlineAtomCountBeforeFrame) {
                    inlineAtomFrameCount += 1
                }
                if (sink.imageCount > imageCountBeforeFrame) {
                    imageFrameCount += 1
                }
            }
            val measuredVisibleBufferResizeCount =
                visibleBufferResizeCount(layoutHandle) - visibleBufferResizeCountBeforeScroll
            freeLayout(layoutHandle)
            layoutFreed = true
            return ScrollSmokeResult(
                frameCount = frames,
                layoutPassCount = 1,
                drawVisibleCallCount = frames,
                hostShapeRunCount = countingShaper.shapeRunCount,
                visibleFrameCount = visibleFrameCount,
                visibleChunkFrameCount = visibleChunkFrameCount,
                textRunFrameCount = textRunFrameCount,
                rubyFrameCount = rubyFrameCount,
                inlineAtomFrameCount = inlineAtomFrameCount,
                imageFrameCount = imageFrameCount,
                visibleChunkCount = visibleChunkCount,
                visibleBufferResizeCount = measuredVisibleBufferResizeCount,
                visibleChunkIndexSpan = (maxVisibleChunkIndex ?: 0) - (minVisibleChunkIndex ?: 0),
                drawEventYSpan = sink.drawEventYSpan,
                visiblePayloadSliceFrameCount = visiblePayloadSliceFrameCount,
                visiblePayloadSliceCount = visiblePayloadSliceCount,
                visiblePayloadSourceMatchCount = visiblePayloadSourceMatchCount,
                visiblePayloadSourceMismatchCount = visiblePayloadSourceMismatchCount,
                contentHeight = measuredContentHeight,
                viewportHeight = viewportHeight,
                lastViewportY = lastViewportY,
                textRunCount = sink.textRunCount,
                rubyCount = sink.rubyCount,
                inlineAtomCount = sink.inlineAtomCount,
                imageCount = sink.imageCount,
                layoutFreed = layoutFreed,
                hasExpectedFixtureTexts = sink.hasExpectedFixtureTexts,
                hasExpectedFixtureGeometry = sink.hasExpectedFixtureGeometry,
                hasExpectedFixtureStyles = sink.hasExpectedFixtureStyles,
                hasExpectedFixtureSourceMapping = sink.hasExpectedFixtureSourceMapping,
            )
        } finally {
            if (!layoutFreed) {
                freeLayout(layoutHandle)
            }
        }
    }

    external fun layoutSource(
        contentUtf8: ByteArray,
        sourceFormat: Int,
        viewportWidth: Float,
        viewportHeight: Float,
        shaper: HostShaper,
    ): Long

    fun drawVisible(
        layoutHandle: Long,
        viewportX: Float,
        viewportY: Float,
        viewportWidth: Float,
        viewportHeight: Float,
        sink: DrawSink,
    ): Int {
        val recorder = KumiNativeProfileRecorder.current
        val measurementOriginNs = if (recorder?.state == KumiNativeProfileRecorderState.MEASURING) {
            recorder.measurementStartNs
        } else {
            System.nanoTime()
        }
        return drawVisibleProfiled(
            layoutHandle,
            viewportX,
            viewportY,
            viewportWidth,
            viewportHeight,
            sink,
            measurementOriginNs,
            recorder?.takeIf { it.state == KumiNativeProfileRecorderState.MEASURING },
        )
    }

    private external fun drawVisibleProfiled(
        layoutHandle: Long,
        viewportX: Float,
        viewportY: Float,
        viewportWidth: Float,
        viewportHeight: Float,
        sink: DrawSink,
        measurementOriginNs: Long,
        recorder: KumiNativeProfileRecorder?,
    ): Int

    var accessibilityVisibleCallCount: Int = 0
        private set

    fun accessibilityVisible(
        layoutHandle: Long,
        viewportX: Float,
        viewportY: Float,
        viewportWidth: Float,
        viewportHeight: Float,
        sink: AccessibilitySink,
    ): Int {
        accessibilityVisibleCallCount += 1
        return accessibilityVisibleNative(
            layoutHandle,
            viewportX,
            viewportY,
            viewportWidth,
            viewportHeight,
            sink,
        )
    }

    private external fun accessibilityVisibleNative(
        layoutHandle: Long,
        viewportX: Float,
        viewportY: Float,
        viewportWidth: Float,
        viewportHeight: Float,
        sink: AccessibilitySink,
    ): Int

    internal fun actionAt(
        layoutHandle: Long,
        documentX: Float,
        documentY: Float,
        viewportX: Float,
        viewportY: Float,
        viewportWidth: Float,
        viewportHeight: Float,
        sourceGeneration: ULong,
        layoutGeneration: ULong,
    ): NativeResolvedAction? {
        var resolved: NativeResolvedAction? = null
        val found = actionAtNative(
            layoutHandle,
            documentX,
            documentY,
            viewportX,
            viewportY,
            viewportWidth,
            viewportHeight,
            sourceGeneration.toLong(),
            layoutGeneration.toLong(),
        ) { sourceBits, documentBits, actionBits, sectionBits, startBits, endBits, kind, payload,
            layoutBits ->
            resolved = NativeResolvedAction(
                nativeActionFromJni(
                    sourceBits,
                    documentBits,
                    actionBits,
                    sectionBits,
                    startBits,
                    endBits,
                    kind,
                    payload,
                ),
                layoutBits.toULong(),
            )
        }
        check(!found || resolved != null) { "native action query returned no value" }
        return if (found) resolved else null
    }

    private external fun actionAtNative(
        layoutHandle: Long,
        documentX: Float,
        documentY: Float,
        viewportX: Float,
        viewportY: Float,
        viewportWidth: Float,
        viewportHeight: Float,
        sourceGenerationBits: Long,
        layoutGenerationBits: Long,
        sink: ActionSink,
    ): Boolean

    @JvmSynthetic
    internal fun debugRoundTripU64(bits: Long): Long = debugRoundTripU64Native(bits)

    @JvmSynthetic
    internal fun debugSelectActionCandidate(
        areas: FloatArray,
        actionKinds: IntArray,
        compatible: IntArray,
    ): Int = debugSelectActionCandidateNative(areas, actionKinds, compatible)

    @JvmName("debugRoundTripU64")
    private external fun debugRoundTripU64Native(bits: Long): Long

    @JvmName("debugSelectActionCandidate")
    private external fun debugSelectActionCandidateNative(
        areas: FloatArray,
        actionKinds: IntArray,
        compatible: IntArray,
    ): Int

    external fun contentHeight(layoutHandle: Long): Float

    external fun readingAnchor(
        layoutHandle: Long, left: Float, top: Float, right: Float, bottom: Float,
        offset: Int, coordinates: FloatArray?,
    ): Int

    external fun leftOverflow(layoutHandle: Long): Float

    external fun visibleBufferResizeCount(layoutHandle: Long): Int

    external fun lastVisibleChunkStartIndex(layoutHandle: Long): Int

    external fun lastVisibleChunkEndIndex(layoutHandle: Long): Int

    external fun lastVisiblePayloadSliceCount(layoutHandle: Long): Int

    external fun lastVisiblePayloadSourceMatchCount(layoutHandle: Long): Int

    external fun lastVisiblePayloadSourceMismatchCount(layoutHandle: Long): Int

    external fun freeLayout(layoutHandle: Long)

    external fun abiVersion(): Int

    companion object {
        const val EXPECTED_ABI_VERSION = 12
        const val SOURCE_FORMAT_PLAIN_TEXT = 0
        const val SOURCE_FORMAT_MARKDOWN = 1
        const val SOURCE_FORMAT_XHTML = 2
        const val ACCESSIBILITY_ROLE_TEXT = 1
        const val ACCESSIBILITY_ROLE_LINK = 2
        const val ACCESSIBILITY_ROLE_IMAGE = 3
        const val ACCESSIBILITY_ROLE_NOTE = 4
        const val ACTION_NONE = 0
        private const val WRITING_MODE_VERTICAL_RL = 1
        const val sampleXhtmlFixture =
            """<html><body><p>本文<ruby>漢<rt>かん</rt></ruby><span data-kumi-tcy="true">12</span><a data-kumi-noteref="note-1">※</a><img src="inline.png" width="24" height="24" alt="挿絵"/></p></body></html>"""
        const val sampleXhtmlParagraph =
            """<p>本文<ruby>漢<rt>かん</rt></ruby><span data-kumi-tcy="true">12</span><a data-kumi-noteref="note-1">※</a><img src="inline.png" width="24" height="24" alt="挿絵"/></p>"""
        const val verticalXhtmlFixture =
            """<html><body style="writing-mode: vertical-rl"><p>縦書き本文A。<ruby>漢<rt>かん</rt></ruby><span data-kumi-tcy="true">12</span>日本語組版のページを読む。</p></body></html>"""

        init {
            System.loadLibrary("kumi_native_bridge_sample")
        }

        fun longXhtmlFixture(repetitions: Int = 64): String {
            val body = buildString {
                repeat(repetitions.coerceAtLeast(1)) {
                    append(sampleXhtmlParagraph)
                }
            }
            return "<html><body>$body</body></html>"
        }
    }
}

package dev.pine.sample

object PineNativeRendererUsageSmoke {
    class MissingExpectedFixturePayloads(
        val result: PineNativeRendererSample.FixtureSmokeResult,
    ) : IllegalStateException(
        "native fixture smoke did not record every expected payload kind: $result",
    )

    class MissingExpectedScrollingFixturePayloads(
        val result: PineNativeRendererSample.ScrollSmokeResult,
    ) : IllegalStateException(
        "native scrolling fixture smoke did not record every expected payload kind: $result",
    )

    fun runVisibleXhtmlFixtureSmoke(
        renderer: PineNativeRendererSample = PineNativeRendererSample(),
        viewportWidth: Float = 360f,
        viewportHeight: Float = 720f,
        shaper: PineNativeRendererSample.HostShaper =
            PineNativeRendererSample.AndroidPaintHostShaper(),
    ): PineNativeRendererSample.FixtureSmokeResult {
        val result = renderer.smokeVisibleXhtmlFixture(
            viewportWidth = viewportWidth,
            viewportHeight = viewportHeight,
            shaper = shaper,
        )
        if (!result.hasExpectedFixturePayloads || !result.hasSingleVisibleDrawPass ||
            !result.hasHostShaperCallbacks || !result.layoutFreed ||
            !result.hasExpectedFixtureTexts || !result.hasExpectedFixtureGeometry ||
            !result.hasExpectedFixtureStyles || !result.hasExpectedFixtureSourceMapping ||
            !result.hasVisiblePayloadSourceMapping
        ) {
            throw MissingExpectedFixturePayloads(result)
        }
        return result
    }

    fun runScrollingXhtmlFixtureSmoke(
        renderer: PineNativeRendererSample = PineNativeRendererSample(),
        repetitions: Int = 32,
        frameCount: Int = 8,
        viewportWidth: Float = 360f,
        viewportHeight: Float = 720f,
        viewportStep: Float = 540f,
        shaper: PineNativeRendererSample.HostShaper =
            PineNativeRendererSample.AndroidPaintHostShaper(),
    ): PineNativeRendererSample.ScrollSmokeResult {
        val result = renderer.smokeScrollingXhtmlFixture(
            repetitions = repetitions,
            frameCount = frameCount,
            viewportWidth = viewportWidth,
            viewportHeight = viewportHeight,
            viewportStep = viewportStep,
            shaper = shaper,
        )
        if (!result.hasExpectedFixturePayloads || !result.layoutFreed ||
            !result.hasExpectedFixtureTexts || !result.hasExpectedFixtureGeometry ||
            !result.hasExpectedFixtureStyles || !result.hasExpectedFixtureSourceMapping ||
            !result.hasScrollableContent ||
            !result.hasFullScrollRange || !result.hasMultiFrameVisibleChunks ||
            !result.hasRetainedLayoutAcrossScrollFrames ||
            !result.hasHostShaperCallbacks ||
            !result.hasStableVisibleBuffer ||
            !result.hasScrolledVisibleChunkRange ||
            !result.hasScrolledDrawEventRange ||
            !result.hasVisibleChunkPayloadSlices ||
            !result.hasVisiblePayloadSourceMapping ||
            !result.hasMultiFrameVisiblePayloads ||
            !result.hasMultiFrameFixturePayloads
        ) {
            throw MissingExpectedScrollingFixturePayloads(result)
        }
        return result
    }
}

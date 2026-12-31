package dev.kumi.sample

object KumiNativeRendererUsageSmoke {
    class MissingExpectedFixturePayloads(
        val result: KumiNativeRendererSample.FixtureSmokeResult,
    ) : IllegalStateException(
        "native fixture smoke did not record every expected payload kind: $result",
    )

    class MissingExpectedScrollingFixturePayloads(
        val result: KumiNativeRendererSample.ScrollSmokeResult,
    ) : IllegalStateException(
        "native scrolling fixture smoke did not record every expected payload kind: $result",
    )

    fun runVisibleXhtmlFixtureSmoke(
        renderer: KumiNativeRendererSample = KumiNativeRendererSample(),
        viewportWidth: Float = 360f,
        viewportHeight: Float = 720f,
        shaper: KumiNativeRendererSample.HostShaper =
            KumiNativeRendererSample.AndroidPaintHostShaper(),
    ): KumiNativeRendererSample.FixtureSmokeResult {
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
        renderer: KumiNativeRendererSample = KumiNativeRendererSample(),
        repetitions: Int = 32,
        frameCount: Int = 8,
        viewportWidth: Float = 360f,
        viewportHeight: Float = 720f,
        viewportStep: Float = 540f,
        shaper: KumiNativeRendererSample.HostShaper =
            KumiNativeRendererSample.AndroidPaintHostShaper(),
    ): KumiNativeRendererSample.ScrollSmokeResult {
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

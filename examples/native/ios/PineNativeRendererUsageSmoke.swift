import Foundation

public enum PineNativeRendererUsageSmokeError: Error {
    case missingExpectedFixturePayloads(PineNativeFixtureSmokeResult)
    case missingExpectedScrollingFixturePayloads(PineNativeScrollSmokeResult)
}

public func runVisibleXhtmlFixtureSmoke(
    viewportWidth: Float = 360,
    viewportHeight: Float = 720
) throws -> PineNativeFixtureSmokeResult {
    let renderer = PineNativeRendererSample()
    let result = try renderer.smokeVisibleXhtmlFixture(
        viewportWidth: viewportWidth,
        viewportHeight: viewportHeight
    )
    guard result.hasExpectedFixturePayloads,
          result.hasSingleVisibleDrawPass,
          result.hasHostShaperCallbacks,
          result.layoutFreed,
          result.hasExpectedFixtureTexts,
          result.hasExpectedFixtureGeometry,
          result.hasExpectedFixtureStyles,
          result.hasExpectedFixtureSourceMapping,
          result.hasVisiblePayloadSourceMapping else {
        throw PineNativeRendererUsageSmokeError.missingExpectedFixturePayloads(result)
    }
    return result
}

public func runScrollingXhtmlFixtureSmoke(
    repetitions: Int = 32,
    frameCount: Int = 8,
    viewportWidth: Float = 360,
    viewportHeight: Float = 720,
    viewportStep: Float = 540
) throws -> PineNativeScrollSmokeResult {
    let renderer = PineNativeRendererSample()
    let result = try renderer.smokeScrollingXhtmlFixture(
        repetitions: repetitions,
        frameCount: frameCount,
        viewportWidth: viewportWidth,
        viewportHeight: viewportHeight,
        viewportStep: viewportStep
    )
    guard result.hasExpectedFixturePayloads,
          result.hasScrollableContent,
          result.hasFullScrollRange,
          result.hasMultiFrameVisibleChunks,
          result.hasRetainedLayoutAcrossScrollFrames,
          result.hasHostShaperCallbacks,
          result.hasStableVisibleBuffer,
          result.hasScrolledVisibleChunkRange,
          result.hasScrolledDrawEventRange,
          result.hasVisibleChunkPayloadSlices,
          result.hasVisiblePayloadSourceMapping,
          result.hasMultiFrameVisiblePayloads,
          result.hasMultiFrameFixturePayloads,
          result.layoutFreed,
          result.hasExpectedFixtureTexts,
          result.hasExpectedFixtureGeometry,
          result.hasExpectedFixtureStyles,
          result.hasExpectedFixtureSourceMapping else {
        throw PineNativeRendererUsageSmokeError.missingExpectedScrollingFixturePayloads(result)
    }
    return result
}

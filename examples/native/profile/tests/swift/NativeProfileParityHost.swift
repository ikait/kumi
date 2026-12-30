import Foundation

private let revision = "cbe0f21d7d52d6295d3de7fe67823317e8a6c750"
private let fixtureSHA = "f195f468e11d59d06d2714374cfd4dacc8323d7e585c77f5a60015f69b1352d4"
private let measurementNotes = [
    "callback intervals are not panel presentation timestamps",
    "probe overhead is not subtracted",
]

private func platform() -> PineNativeProfilePlatform {
    var value = PineNativeProfilePlatform()
    value.name = .ios
    value.osVersion = "26.5"
    value.deviceModel = "iPhone"
    value.isSimulatorOrEmulator = false
    return value
}

private func build() -> PineNativeProfileBuild {
    var value = PineNativeProfileBuild()
    value.gitRevision = revision
    value.gitTreeState = "clean"
    value.appVersion = "1.0"
    value.buildConfiguration = "Profile"
    value.ffiAbiVersion = 12
    value.profileHarnessVersion = 1
    return value
}

private func fixture() -> PineNativeProfileFixture {
    var value = PineNativeProfileFixture()
    value.name = "long-xhtml-horizontal"
    value.repetitions = 64
    value.utf8Sha256 = fixtureSHA
    return value
}

private func configuration() throws -> PineNativeProfileConfiguration {
    try PineNativeProfileConfiguration.validated(
        profile: .scroll,
        warmupDurationNs: 2_000_000_000,
        measureDurationNs: 10_000_000_000,
        scrollSpeedLogicalPxPerSecond: 600,
        accessibilityCadenceNs: 250_000_000
    )
}

private func failedLayout() throws -> PineNativeProfileResult {
    var result = PineNativeProfileResult()
    result.runId = "22222222-2222-4222-8222-222222222222"
    result.status = .failed
    result.error = PineNativeProfileError(stage: .layout, message: "native layout failed")
    result.platform = platform()
    result.profile = .scroll
    result.fixture = fixture()
    result.build = build()
    result.configuration = try configuration()
    result.measurementNotes = measurementNotes
    return result
}

private func passingScroll() throws -> PineNativeProfileResult {
    var result = PineNativeProfileResult()
    result.runId = "11111111-1111-4111-8111-111111111111"
    result.status = .passed
    result.error = nil
    result.platform = platform()
    result.profile = .scroll
    result.fixture = fixture()
    result.build = build()
    result.configuration = try configuration()
    result.environment.thermalState = "nominal"
    result.environment.lowPowerMode = false
    result.environment.powerSource = "unknown"

    result.display.maximumRefreshRateHz = 120
    result.display.observedEffectiveRefreshRateHz = 120
    result.display.requestedFrameRateRangeHz.min = 80
    result.display.requestedFrameRateRangeHz.max = 120
    result.display.requestedFrameRateRangeHz.preferred = 120
    result.display.cadenceSource = "target_timestamp"
    result.display.nominalPeriodNs = 8_333_333
    result.display.callbackStartOffsetNs = [0, 8_333_000]
    result.display.callbackIntervalNs = [8_333_000]
    result.display.scheduledPeriodNs = [8_333_333, 8_333_333]
    result.display.displayModeChangeCount = 0
    result.display.sampleOverflowCount = 0
    result.display.summaryMs = try PineNativeProfileStatistics.summaryMilliseconds([8_333_000] as [UInt64])
    result.display.estimatedMissedPeriods = 0

    result.scroll.viewportWidthLogicalPx = 390
    result.scroll.viewportHeightLogicalPx = 844
    result.scroll.contentHeightLogicalPx = 5_000
    result.scroll.startOffsetLogicalPx = 0
    result.scroll.endOffsetLogicalPx = 1_200
    result.scroll.absoluteDistanceLogicalPx = 1_200
    result.scroll.drawStartOffsetNs = [1_000, 2_500_001_000, 5_000_001_000, 7_500_001_000]
    result.scroll.drawDurationNs = [2_000_000, 2_000_000, 2_000_000, 2_000_000]
    result.scroll.drawSampleOverflowCount = 0
    result.scroll.drawSummaryMs = try PineNativeProfileStatistics.summaryMilliseconds(result.scroll.drawDurationNs)
    result.scroll.visibleLookupStartOffsetNs = [1_100]
    result.scroll.visibleLookupDurationNs = [20_000]
    result.scroll.visibleLookupSampleOverflowCount = 0
    result.scroll.visibleLookupSummaryMs = try PineNativeProfileStatistics.summaryMilliseconds(
        result.scroll.visibleLookupDurationNs
    )
    result.scroll.drawCountByQuarter = [1, 1, 1, 1]

    result.accessibility.queryPairCount = 0
    result.accessibility.sampleOverflowCount = 0
    result.accessibility.extractionAttemptDelta = 0
    result.footprint.metric = "phys_footprint"
    result.footprint.beforeWarmupBytes = 100_000_000
    result.footprint.afterMeasurementBytes = 101_000_000
    result.footprint.deltaBytes = 1_000_000
    result.counters.coreRelayoutAttemptDelta = 0
    result.counters.hostShaperInvocationDelta = 0
    result.counters.visibleBufferResizeDelta = 0
    result.counters.verticalLayoutBuildDelta = 0
    result.counters.imageDrawCount = 1
    result.invariants.noCoreRelayoutDuringMeasurement = true
    result.invariants.noHostShapingDuringMeasurement = true
    result.invariants.noAccessibilityExtractionInScrollProfile = true
    result.invariants.noVisibleBufferGrowthAfterWarmup = true
    result.invariants.displayAndDrawSamplesPresent = true
    result.invariants.drawPresentInEveryQuarter = true
    result.invariants.drawToCallbackRatioAtLeastHalf = true
    result.invariants.scrollDistancePositive = true
    result.baselineEligibility.physicalDevice = true
    result.baselineEligibility.lowPowerModeDisabled = true
    result.baselineEligibility.cleanGitTree = true
    result.baselineEligibility.displayModeStable = true
    result.baselineEligibility.requestedOrScheduledCadenceAtLeast115Hz = true
    result.baselineEligibility.eligibleFor120HzBaseline = true
    result.measurementNotes = measurementNotes
    return result
}

@main
private enum NativeProfileParityHost {
    static func main() throws {
        guard CommandLine.arguments.count == 2 else {
            throw PineNativeProfileContractError.invalidConfiguration(
                "usage: NativeProfileParityHost OUTPUT_DIR"
            )
        }
        let output = URL(fileURLWithPath: CommandLine.arguments[1], isDirectory: true)
        for (name, result) in [
            ("passing-scroll", try passingScroll()),
            ("failed-layout", try failedLayout()),
        ] {
            _ = try PineNativeProfileResultWriter.write(
                result,
                to: output.appendingPathComponent("swift-\(name).json"),
                markerRelativePath: "swift-\(name).json"
            )
        }
    }
}

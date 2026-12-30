import Foundation

public enum PineNativeProfileContractError: Error, Equatable, CustomStringConvertible {
    case invalidConfiguration(String)
    case invalidSamples(String)
    case invalidResult(String)
    case nonFiniteValue(String)

    public var description: String {
        switch self {
        case let .invalidConfiguration(message),
             let .invalidSamples(message),
             let .invalidResult(message),
             let .nonFiniteValue(message):
            return message
        }
    }
}

@propertyWrapper
public struct PineNativeProfileNullable<Value: Codable & Equatable>: Codable, Equatable {
    public var wrappedValue: Value?

    public init(wrappedValue: Value?) {
        self.wrappedValue = wrappedValue
    }

    public init(from decoder: Decoder) throws {
        let container = try decoder.singleValueContainer()
        wrappedValue = container.decodeNil() ? nil : try container.decode(Value.self)
    }

    public func encode(to encoder: Encoder) throws {
        var container = encoder.singleValueContainer()
        if let wrappedValue {
            try container.encode(wrappedValue)
        } else {
            try container.encodeNil()
        }
    }
}

public enum PineNativeProfileStatus: String, Codable, CaseIterable {
    case passed
    case failed
}

public enum PineNativeProfilePlatformName: String, Codable, CaseIterable {
    case ios
    case android
}

public enum PineNativeProfileKind: String, Codable, CaseIterable {
    case scroll
    case accessibility
}

public enum PineNativeProfileFailureStage: String, Codable, CaseIterable {
    case launchConfiguration = "launch_configuration"
    case layout
    case sampleOverflow = "sample_overflow"
    case draw
    case accessibilityQuery = "accessibility_query"
    case lifecycleInterrupted = "lifecycle_interrupted"
    case workloadIntegrity = "workload_integrity"
    case jsonEncode = "json_encode"
    case outputWrite = "output_write"

    public var minimumData: PineNativeProfileFailureMinimumData {
        let parsed: PineNativeProfileFailureMinimumData = [
            .platform, .build, .profile, .fixture, .configuration,
        ]
        switch self {
        case .launchConfiguration:
            return [.platform, .build]
        case .layout:
            return parsed
        case .sampleOverflow:
            return parsed.union([.geometry, .partialSamples, .overflowCount])
        case .draw, .accessibilityQuery:
            return parsed.union([.geometry, .partialSamples, .counters])
        case .lifecycleInterrupted:
            return [.observedData]
        case .workloadIntegrity:
            return [.completeSamples, .summaries, .counters, .invariants]
        case .jsonEncode:
            return [.completeResult]
        case .outputWrite:
            return [.encodedResult]
        }
    }
}

public struct PineNativeProfileFailureMinimumData: OptionSet, Equatable {
    public let rawValue: UInt32

    public init(rawValue: UInt32) {
        self.rawValue = rawValue
    }

    public static let platform = Self(rawValue: 1 << 0)
    public static let build = Self(rawValue: 1 << 1)
    public static let profile = Self(rawValue: 1 << 2)
    public static let fixture = Self(rawValue: 1 << 3)
    public static let configuration = Self(rawValue: 1 << 4)
    public static let geometry = Self(rawValue: 1 << 5)
    public static let partialSamples = Self(rawValue: 1 << 6)
    public static let overflowCount = Self(rawValue: 1 << 7)
    public static let counters = Self(rawValue: 1 << 8)
    public static let observedData = Self(rawValue: 1 << 9)
    public static let completeSamples = Self(rawValue: 1 << 10)
    public static let summaries = Self(rawValue: 1 << 11)
    public static let invariants = Self(rawValue: 1 << 12)
    public static let completeResult = Self(rawValue: 1 << 13)
    public static let encodedResult = Self(rawValue: 1 << 14)
}

public enum PineNativeProfileMissedEstimateUnavailableReason: String, Codable {
    case cadenceMismatch = "cadence_mismatch"
    case modeChanged = "mode_changed"
}

public struct PineNativeProfileSummaryMs: Codable, Equatable {
    public var p50: Double
    public var p95: Double
    public var p99: Double
    public var max: Double

    public init(p50: Double, p95: Double, p99: Double, max: Double) {
        self.p50 = p50
        self.p95 = p95
        self.p99 = p99
        self.max = max
    }
}

public struct PineNativeProfileCadenceEstimate: Equatable {
    public var nominalPeriodNs: UInt64?
    public var observedEffectiveRefreshRateHz: Double?
    public var estimatedMissedPeriods: UInt64?
    public var unavailableReason: PineNativeProfileMissedEstimateUnavailableReason?
}

public enum PineNativeProfileStatistics {
    public static func summaryMilliseconds(_ samples: [UInt64]) throws -> PineNativeProfileSummaryMs? {
        guard !samples.isEmpty else { return nil }
        let sorted = samples.sorted()
        return PineNativeProfileSummaryMs(
            p50: Double(nearestRank(sorted, percentile: 50)) / 1_000_000,
            p95: Double(nearestRank(sorted, percentile: 95)) / 1_000_000,
            p99: Double(nearestRank(sorted, percentile: 99)) / 1_000_000,
            max: Double(sorted[sorted.count - 1]) / 1_000_000
        )
    }

    public static func summaryMilliseconds(_ samples: [Double]) throws -> PineNativeProfileSummaryMs? {
        guard samples.allSatisfy(\.isFinite) else {
            throw PineNativeProfileContractError.nonFiniteValue("summary sample must be finite")
        }
        guard !samples.isEmpty else { return nil }
        let sorted = samples.sorted()
        return PineNativeProfileSummaryMs(
            p50: nearestRank(sorted, percentile: 50),
            p95: nearestRank(sorted, percentile: 95),
            p99: nearestRank(sorted, percentile: 99),
            max: sorted[sorted.count - 1]
        )
    }

    public static func missedPeriods(intervalNs: UInt64, expectedPeriodNs: UInt64) throws -> UInt64 {
        guard expectedPeriodNs > 0 else {
            throw PineNativeProfileContractError.invalidSamples("expected period must be positive")
        }
        let quotient = intervalNs / expectedPeriodNs
        let remainder = intervalNs % expectedPeriodNs
        let halfRoundedUp = expectedPeriodNs / 2 + expectedPeriodNs % 2
        let roundedPeriods = quotient + (remainder >= halfRoundedUp ? 1 : 0)
        return roundedPeriods > 0 ? roundedPeriods - 1 : 0
    }

    public static func iosCadence(
        callbackIntervalNs: [UInt64],
        scheduledPeriodNs: [UInt64]
    ) throws -> PineNativeProfileCadenceEstimate {
        guard callbackIntervalNs.count == max(0, scheduledPeriodNs.count - 1) else {
            throw PineNativeProfileContractError.invalidSamples(
                "iOS requires one scheduled period per callback and one fewer interval"
            )
        }
        guard scheduledPeriodNs.allSatisfy({ $0 > 0 }) else {
            throw PineNativeProfileContractError.invalidSamples("scheduled periods must be positive")
        }
        guard !scheduledPeriodNs.isEmpty else {
            return PineNativeProfileCadenceEstimate(
                nominalPeriodNs: nil,
                observedEffectiveRefreshRateHz: nil,
                estimatedMissedPeriods: nil,
                unavailableReason: nil
            )
        }
        let nominal = nearestRank(scheduledPeriodNs.sorted(), percentile: 50)
        guard scheduledPeriodNs.count > 1 else {
            return PineNativeProfileCadenceEstimate(
                nominalPeriodNs: nominal,
                observedEffectiveRefreshRateHz: nil,
                estimatedMissedPeriods: nil,
                unavailableReason: nil
            )
        }
        var missed: UInt64 = 0
        for index in callbackIntervalNs.indices {
            let value = try missedPeriods(
                intervalNs: callbackIntervalNs[index],
                expectedPeriodNs: scheduledPeriodNs[index]
            )
            let addition = missed.addingReportingOverflow(value)
            guard !addition.overflow else {
                throw PineNativeProfileContractError.invalidSamples("missed-period sum overflowed")
            }
            missed = addition.partialValue
        }
        return PineNativeProfileCadenceEstimate(
            nominalPeriodNs: nominal,
            observedEffectiveRefreshRateHz: rate(for: nearestRank(callbackIntervalNs.sorted(), percentile: 50)),
            estimatedMissedPeriods: missed,
            unavailableReason: nil
        )
    }

    public static func androidCadence(
        warmupCallbackIntervalNs: [UInt64],
        measurementCallbackIntervalNs: [UInt64],
        displayModeId: [UInt64],
        displayModeRefreshRateHz: [Double],
        activeDisplayModeRefreshRateHz: Double
    ) throws -> PineNativeProfileCadenceEstimate {
        guard displayModeId.count == displayModeRefreshRateHz.count,
              displayModeId.count == measurementCallbackIntervalNs.count + 1 else {
            throw PineNativeProfileContractError.invalidSamples("Android display observations have invalid cardinality")
        }
        guard activeDisplayModeRefreshRateHz.isFinite, activeDisplayModeRefreshRateHz > 0,
              displayModeRefreshRateHz.allSatisfy({ $0.isFinite && $0 > 0 }),
              warmupCallbackIntervalNs.allSatisfy({ $0 > 0 }) else {
            throw PineNativeProfileContractError.invalidSamples("Android cadence inputs must be finite and positive")
        }
        let warmupMedian = warmupCallbackIntervalNs.isEmpty
            ? nil
            : nearestRank(warmupCallbackIntervalNs.sorted(), percentile: 50)
        let observedRate = warmupMedian.flatMap(rate(for:))
        let modeChanged = Set(displayModeId).count > 1
            || Set(displayModeRefreshRateHz).count > 1
            || displayModeRefreshRateHz.first.map { $0 != activeDisplayModeRefreshRateHz } == true
        if modeChanged {
            return PineNativeProfileCadenceEstimate(
                nominalPeriodNs: nil,
                observedEffectiveRefreshRateHz: observedRate,
                estimatedMissedPeriods: nil,
                unavailableReason: .modeChanged
            )
        }
        let modePeriod = try roundedPeriodNanoseconds(
            refreshRateHz: activeDisplayModeRefreshRateHz
        )
        guard let warmupMedian else {
            return PineNativeProfileCadenceEstimate(
                nominalPeriodNs: modePeriod,
                observedEffectiveRefreshRateHz: nil,
                estimatedMissedPeriods: nil,
                unavailableReason: .cadenceMismatch
            )
        }
        let difference = warmupMedian > modePeriod ? warmupMedian - modePeriod : modePeriod - warmupMedian
        let scaledDifference = difference.multipliedReportingOverflow(by: 10)
        guard !scaledDifference.overflow, scaledDifference.partialValue <= modePeriod else {
            return PineNativeProfileCadenceEstimate(
                nominalPeriodNs: modePeriod,
                observedEffectiveRefreshRateHz: observedRate,
                estimatedMissedPeriods: nil,
                unavailableReason: .cadenceMismatch
            )
        }
        var missed: UInt64 = 0
        for interval in measurementCallbackIntervalNs {
            let addition = missed.addingReportingOverflow(
                try missedPeriods(intervalNs: interval, expectedPeriodNs: modePeriod)
            )
            guard !addition.overflow else {
                throw PineNativeProfileContractError.invalidSamples("missed-period sum overflowed")
            }
            missed = addition.partialValue
        }
        return PineNativeProfileCadenceEstimate(
            nominalPeriodNs: modePeriod,
            observedEffectiveRefreshRateHz: observedRate,
            estimatedMissedPeriods: missed,
            unavailableReason: nil
        )
    }

    private static func nearestRank<T>(_ sorted: [T], percentile: Int) -> T {
        precondition(!sorted.isEmpty)
        let rank = (percentile * sorted.count + 99) / 100
        return sorted[max(rank, 1) - 1]
    }

    private static func rate(for periodNs: UInt64) -> Double? {
        periodNs == 0 ? nil : 1_000_000_000 / Double(periodNs)
    }

    static func roundedPeriodNanoseconds(refreshRateHz: Double) throws -> UInt64 {
        let period = (1_000_000_000 / refreshRateHz).rounded()
        guard period.isFinite, period >= 1, let exact = UInt64(exactly: period) else {
            throw PineNativeProfileContractError.invalidSamples(
                "Android display-mode period is out of range"
            )
        }
        return exact
    }
}

public struct PineNativeProfileError: Codable, Equatable {
    public var stage: PineNativeProfileFailureStage
    public var message: String

    public init(stage: PineNativeProfileFailureStage, message: String) {
        self.stage = stage
        self.message = message
    }
}

public struct PineNativeProfilePlatform: Codable, Equatable {
    public var name: PineNativeProfilePlatformName = .ios
    public var osVersion = ""
    public var deviceModel = ""
    public var isSimulatorOrEmulator = false
    public init() {}
}

public struct PineNativeProfileFixture: Codable, Equatable {
    @PineNativeProfileNullable public var name: String? = nil
    @PineNativeProfileNullable public var repetitions: UInt64? = nil
    @PineNativeProfileNullable public var utf8Sha256: String? = nil
    public init() {}
}

public struct PineNativeProfileBuild: Codable, Equatable {
    public var gitRevision = ""
    public var gitTreeState = ""
    public var appVersion = ""
    public var buildConfiguration = ""
    public var ffiAbiVersion: UInt64 = 0
    public var profileHarnessVersion: UInt64 = 1
    public init() {}
}

public struct PineNativeProfileConfiguration: Codable, Equatable {
    @PineNativeProfileNullable public var warmupDurationNs: UInt64? = nil
    @PineNativeProfileNullable public var measureDurationNs: UInt64? = nil
    @PineNativeProfileNullable public var scrollSpeedLogicalPxPerSecond: Double? = nil
    @PineNativeProfileNullable public var accessibilityCadenceNs: UInt64? = nil
    @PineNativeProfileNullable public var sampleCapacity: UInt64? = nil
    public init() {}

    public static func validated(
        profile: PineNativeProfileKind,
        warmupDurationNs: UInt64,
        measureDurationNs: UInt64,
        scrollSpeedLogicalPxPerSecond: Double,
        accessibilityCadenceNs: UInt64
    ) throws -> Self {
        guard warmupDurationNs > 0, measureDurationNs > 0,
              scrollSpeedLogicalPxPerSecond.isFinite,
              scrollSpeedLogicalPxPerSecond > 0,
              accessibilityCadenceNs > 0 else {
            throw PineNativeProfileContractError.invalidConfiguration(
                "durations, speed, and cadence must be finite and positive"
            )
        }
        let total = warmupDurationNs.addingReportingOverflow(measureDurationNs)
        guard !total.overflow else {
            throw PineNativeProfileContractError.invalidConfiguration("total duration overflowed")
        }
        let capacity = try sampleCapacity(totalDurationNs: total.partialValue)
        guard total.partialValue <= 30_000_000_000 else {
            throw PineNativeProfileContractError.invalidConfiguration("total duration exceeds 30 seconds")
        }
        guard capacity <= 8_192 else {
            throw PineNativeProfileContractError.invalidConfiguration("sample capacity exceeds 8192")
        }
        if profile == .accessibility {
            let required = accessibilityCadenceNs.multipliedReportingOverflow(by: 8)
            guard !required.overflow, measureDurationNs >= required.partialValue else {
                throw PineNativeProfileContractError.invalidConfiguration(
                    "accessibility measurement must cover at least eight cadences"
                )
            }
        }
        var configuration = Self()
        configuration.warmupDurationNs = warmupDurationNs
        configuration.measureDurationNs = measureDurationNs
        configuration.scrollSpeedLogicalPxPerSecond = scrollSpeedLogicalPxPerSecond
        configuration.accessibilityCadenceNs = accessibilityCadenceNs
        configuration.sampleCapacity = capacity
        return configuration
    }

    public static func sampleCapacity(totalDurationNs: UInt64) throws -> UInt64 {
        let seconds = totalDurationNs / 1_000_000_000
        let remainder = totalDurationNs % 1_000_000_000
        let wholeSamples = seconds.multipliedReportingOverflow(by: 240)
        let fractionalProduct = remainder.multipliedReportingOverflow(by: 240)
        guard !wholeSamples.overflow, !fractionalProduct.overflow else {
            throw PineNativeProfileContractError.invalidConfiguration("sample capacity overflowed")
        }
        let fractionalSamples = fractionalProduct.partialValue / 1_000_000_000
            + (fractionalProduct.partialValue % 1_000_000_000 == 0 ? 0 : 1)
        let capacity = wholeSamples.partialValue
            .addingReportingOverflow(fractionalSamples)
        guard !capacity.overflow else {
            throw PineNativeProfileContractError.invalidConfiguration("sample capacity overflowed")
        }
        let withSlack = capacity.partialValue.addingReportingOverflow(64)
        guard !withSlack.overflow else {
            throw PineNativeProfileContractError.invalidConfiguration("sample capacity overflowed")
        }
        return withSlack.partialValue
    }
}

public struct PineNativeProfileEnvironment: Codable, Equatable {
    @PineNativeProfileNullable public var thermalState: String? = nil
    @PineNativeProfileNullable public var lowPowerMode: Bool? = nil
    @PineNativeProfileNullable public var powerSource: String? = nil
    public init() {}
}

public struct PineNativeProfileFrameRateRange: Codable, Equatable {
    @PineNativeProfileNullable public var min: Double? = nil
    @PineNativeProfileNullable public var max: Double? = nil
    @PineNativeProfileNullable public var preferred: Double? = nil
    public init() {}
}

public struct PineNativeProfileDisplay: Codable, Equatable {
    @PineNativeProfileNullable public var maximumRefreshRateHz: Double? = nil
    @PineNativeProfileNullable public var activeDisplayModeRefreshRateHz: Double? = nil
    @PineNativeProfileNullable public var observedEffectiveRefreshRateHz: Double? = nil
    public var requestedFrameRateRangeHz = PineNativeProfileFrameRateRange()
    @PineNativeProfileNullable public var cadenceSource: String? = nil
    @PineNativeProfileNullable public var nominalPeriodNs: UInt64? = nil
    public var callbackStartOffsetNs: [UInt64] = []
    public var callbackIntervalNs: [UInt64] = []
    public var scheduledPeriodNs: [UInt64] = []
    public var displayModeId: [UInt64] = []
    public var displayModeRefreshRateHz: [Double] = []
    @PineNativeProfileNullable public var displayModeChangeCount: UInt64? = nil
    @PineNativeProfileNullable public var sampleOverflowCount: UInt64? = nil
    @PineNativeProfileNullable public var summaryMs: PineNativeProfileSummaryMs? = nil
    @PineNativeProfileNullable public var estimatedMissedPeriods: UInt64? = nil
    @PineNativeProfileNullable public var missedEstimateUnavailableReason: PineNativeProfileMissedEstimateUnavailableReason? = nil
    public init() {}
}

public struct PineNativeProfileScroll: Codable, Equatable {
    @PineNativeProfileNullable public var viewportWidthLogicalPx: Double? = nil
    @PineNativeProfileNullable public var viewportHeightLogicalPx: Double? = nil
    @PineNativeProfileNullable public var contentHeightLogicalPx: Double? = nil
    @PineNativeProfileNullable public var startOffsetLogicalPx: Double? = nil
    @PineNativeProfileNullable public var endOffsetLogicalPx: Double? = nil
    @PineNativeProfileNullable public var absoluteDistanceLogicalPx: Double? = nil
    public var drawStartOffsetNs: [UInt64] = []
    public var drawDurationNs: [UInt64] = []
    @PineNativeProfileNullable public var drawSampleOverflowCount: UInt64? = nil
    @PineNativeProfileNullable public var drawSummaryMs: PineNativeProfileSummaryMs? = nil
    public var visibleLookupStartOffsetNs: [UInt64] = []
    public var visibleLookupDurationNs: [UInt64] = []
    @PineNativeProfileNullable public var visibleLookupSampleOverflowCount: UInt64? = nil
    @PineNativeProfileNullable public var visibleLookupSummaryMs: PineNativeProfileSummaryMs? = nil
    public var drawCountByQuarter: [UInt64] = []
    public init() {}
}

public struct PineNativeProfileAccessibility: Codable, Equatable {
    @PineNativeProfileNullable public var queryPairCount: UInt64? = nil
    public var queryPairStartOffsetNs: [UInt64] = []
    public var firstQueryDurationNs: [UInt64] = []
    public var cachedQueryDurationNs: [UInt64] = []
    public var itemCount: [UInt64] = []
    public var firstQueryExtractionDelta: [UInt64] = []
    public var cachedQueryExtractionDelta: [UInt64] = []
    @PineNativeProfileNullable public var sampleOverflowCount: UInt64? = nil
    @PineNativeProfileNullable public var firstQuerySummaryMs: PineNativeProfileSummaryMs? = nil
    @PineNativeProfileNullable public var cachedQuerySummaryMs: PineNativeProfileSummaryMs? = nil
    @PineNativeProfileNullable public var extractionAttemptDelta: UInt64? = nil
    public init() {}
}

public struct PineNativeProfileFootprint: Codable, Equatable {
    public var metric = "unavailable"
    @PineNativeProfileNullable public var beforeWarmupBytes: UInt64? = nil
    @PineNativeProfileNullable public var afterMeasurementBytes: UInt64? = nil
    @PineNativeProfileNullable public var deltaBytes: Int64? = nil
    public init() {}
}

public struct PineNativeProfileCounters: Codable, Equatable {
    @PineNativeProfileNullable public var coreRelayoutAttemptDelta: UInt64? = nil
    @PineNativeProfileNullable public var hostShaperInvocationDelta: UInt64? = nil
    @PineNativeProfileNullable public var visibleBufferResizeDelta: UInt64? = nil
    @PineNativeProfileNullable public var verticalLayoutBuildDelta: UInt64? = nil
    @PineNativeProfileNullable public var imageDrawCount: UInt64? = nil
    public init() {}
}

public struct PineNativeProfileInvariants: Codable, Equatable {
    @PineNativeProfileNullable public var noCoreRelayoutDuringMeasurement: Bool? = nil
    @PineNativeProfileNullable public var noHostShapingDuringMeasurement: Bool? = nil
    @PineNativeProfileNullable public var noAccessibilityExtractionInScrollProfile: Bool? = nil
    @PineNativeProfileNullable public var noVisibleBufferGrowthAfterWarmup: Bool? = nil
    @PineNativeProfileNullable public var displayAndDrawSamplesPresent: Bool? = nil
    @PineNativeProfileNullable public var drawPresentInEveryQuarter: Bool? = nil
    @PineNativeProfileNullable public var drawToCallbackRatioAtLeastHalf: Bool? = nil
    @PineNativeProfileNullable public var scrollDistancePositive: Bool? = nil
    @PineNativeProfileNullable public var accessibilityPairsPresentInEveryQuarter: Bool? = nil
    @PineNativeProfileNullable public var firstQueriesExtractOneNonEmptyTree: Bool? = nil
    @PineNativeProfileNullable public var cachedQueriesReuseExtraction: Bool? = nil
    public init() {}
}

public struct PineNativeProfileBaselineEligibility: Codable, Equatable {
    @PineNativeProfileNullable public var physicalDevice: Bool? = nil
    @PineNativeProfileNullable public var lowPowerModeDisabled: Bool? = nil
    @PineNativeProfileNullable public var cleanGitTree: Bool? = nil
    @PineNativeProfileNullable public var displayModeStable: Bool? = nil
    @PineNativeProfileNullable public var requestedOrScheduledCadenceAtLeast115Hz: Bool? = nil
    @PineNativeProfileNullable public var eligibleFor120HzBaseline: Bool? = nil
    public init() {}
}

public struct PineNativeProfileResult: Codable, Equatable {
    public var schemaVersion: UInt64 = 1
    public var runId = ""
    public var status: PineNativeProfileStatus = .failed
    @PineNativeProfileNullable public var error: PineNativeProfileError? = nil
    public var platform = PineNativeProfilePlatform()
    @PineNativeProfileNullable public var profile: PineNativeProfileKind? = nil
    public var fixture = PineNativeProfileFixture()
    public var build = PineNativeProfileBuild()
    public var configuration = PineNativeProfileConfiguration()
    public var environment = PineNativeProfileEnvironment()
    public var display = PineNativeProfileDisplay()
    public var scroll = PineNativeProfileScroll()
    public var accessibility = PineNativeProfileAccessibility()
    public var footprint = PineNativeProfileFootprint()
    public var counters = PineNativeProfileCounters()
    public var invariants = PineNativeProfileInvariants()
    public var baselineEligibility = PineNativeProfileBaselineEligibility()
    public var measurementNotes: [String] = []
    public init() {}

    public func computedInvariants() throws -> PineNativeProfileInvariants {
        var result = PineNativeProfileInvariants()
        result.noCoreRelayoutDuringMeasurement = counters.coreRelayoutAttemptDelta.map { $0 == 0 }
        result.noHostShapingDuringMeasurement = counters.hostShaperInvocationDelta.map { $0 == 0 }
        result.noVisibleBufferGrowthAfterWarmup = counters.visibleBufferResizeDelta.map { $0 == 0 }
        if display.sampleOverflowCount != nil, scroll.drawSampleOverflowCount != nil {
            result.displayAndDrawSamplesPresent = !display.callbackStartOffsetNs.isEmpty
                && !scroll.drawDurationNs.isEmpty
            result.drawToCallbackRatioAtLeastHalf = !display.callbackStartOffsetNs.isEmpty
                && scroll.drawDurationNs.count * 2 >= display.callbackStartOffsetNs.count
        }
        if let measureDurationNs = configuration.measureDurationNs {
            let quarters = try PineNativeProfileQuarterCounter.counts(
                startOffsetNs: scroll.drawStartOffsetNs,
                measureDurationNs: measureDurationNs
            )
            result.drawPresentInEveryQuarter = PineNativeProfileQuarterCounter.coversEveryQuarter(quarters)
        }
        result.scrollDistancePositive = scroll.absoluteDistanceLogicalPx.map { $0 > 0 }
        switch profile {
        case .scroll:
            result.noAccessibilityExtractionInScrollProfile = accessibility.extractionAttemptDelta.map { $0 == 0 }
        case .accessibility:
            if let measureDurationNs = configuration.measureDurationNs {
                let quarters = try PineNativeProfileQuarterCounter.counts(
                    startOffsetNs: accessibility.queryPairStartOffsetNs,
                    measureDurationNs: measureDurationNs
                )
                result.accessibilityPairsPresentInEveryQuarter = PineNativeProfileQuarterCounter.coversEveryQuarter(quarters)
            }
            result.firstQueriesExtractOneNonEmptyTree = !accessibility.itemCount.isEmpty
                && zip(accessibility.itemCount, accessibility.firstQueryExtractionDelta)
                    .allSatisfy { $0 > 0 && $1 == 1 }
            result.cachedQueriesReuseExtraction = !accessibility.cachedQueryExtractionDelta.isEmpty
                && accessibility.cachedQueryExtractionDelta.allSatisfy { $0 == 0 }
        case nil:
            break
        }
        return result
    }

    public func validateForEncoding() throws {
        var values: [(String, Double?)] = [
            ("configuration.scrollSpeedLogicalPxPerSecond", configuration.scrollSpeedLogicalPxPerSecond),
            ("display.maximumRefreshRateHz", display.maximumRefreshRateHz),
            ("display.activeDisplayModeRefreshRateHz", display.activeDisplayModeRefreshRateHz),
            ("display.observedEffectiveRefreshRateHz", display.observedEffectiveRefreshRateHz),
            ("display.requestedFrameRateRangeHz.min", display.requestedFrameRateRangeHz.min),
            ("display.requestedFrameRateRangeHz.max", display.requestedFrameRateRangeHz.max),
            ("display.requestedFrameRateRangeHz.preferred", display.requestedFrameRateRangeHz.preferred),
            ("scroll.viewportWidthLogicalPx", scroll.viewportWidthLogicalPx),
            ("scroll.viewportHeightLogicalPx", scroll.viewportHeightLogicalPx),
            ("scroll.contentHeightLogicalPx", scroll.contentHeightLogicalPx),
            ("scroll.startOffsetLogicalPx", scroll.startOffsetLogicalPx),
            ("scroll.endOffsetLogicalPx", scroll.endOffsetLogicalPx),
            ("scroll.absoluteDistanceLogicalPx", scroll.absoluteDistanceLogicalPx),
        ]
        values.append(contentsOf: display.displayModeRefreshRateHz.enumerated().map {
            ("display.displayModeRefreshRateHz[\($0.offset)]", Optional($0.element))
        })
        for (name, value) in values {
            if let value, !value.isFinite || value < 0 {
                throw PineNativeProfileContractError.nonFiniteValue(
                    "\(name) must be finite and nonnegative"
                )
            }
        }
        for (name, summary) in [
            ("display.summaryMs", display.summaryMs),
            ("scroll.drawSummaryMs", scroll.drawSummaryMs),
            ("scroll.visibleLookupSummaryMs", scroll.visibleLookupSummaryMs),
            ("accessibility.firstQuerySummaryMs", accessibility.firstQuerySummaryMs),
            ("accessibility.cachedQuerySummaryMs", accessibility.cachedQuerySummaryMs),
        ] {
            if let summary,
               ![summary.p50, summary.p95, summary.p99, summary.max]
                   .allSatisfy({ $0.isFinite && $0 >= 0 }) {
                throw PineNativeProfileContractError.nonFiniteValue(
                    "\(name) must be finite and nonnegative"
                )
            }
        }
    }

    public func validateSemantics() throws {
        guard schemaVersion == 1 else {
            throw PineNativeProfileContractError.invalidResult("schemaVersion must be 1")
        }
        guard !runId.isEmpty else {
            throw PineNativeProfileContractError.invalidResult("runId must not be empty")
        }
        try validatePlatformAndBuildMetadata()
        try validatePlatformSpecificDisplay()
        try validateFootprint()
        try validateArrayBounds()
        guard display.callbackIntervalNs.count == max(0, display.callbackStartOffsetNs.count - 1) else {
            throw PineNativeProfileContractError.invalidResult("display callback cardinality is invalid")
        }
        if platform.name == .ios {
            guard display.scheduledPeriodNs.count == display.callbackStartOffsetNs.count,
                  display.displayModeId.isEmpty,
                  display.displayModeRefreshRateHz.isEmpty else {
                throw PineNativeProfileContractError.invalidResult("iOS display cardinality is invalid")
            }
        } else {
            guard display.scheduledPeriodNs.isEmpty,
                  display.displayModeId.count == display.callbackStartOffsetNs.count,
                  display.displayModeRefreshRateHz.count == display.callbackStartOffsetNs.count else {
                throw PineNativeProfileContractError.invalidResult("Android display cardinality is invalid")
            }
        }
        try validateDerivedCadence()
        guard scroll.drawStartOffsetNs.count == scroll.drawDurationNs.count,
              scroll.visibleLookupStartOffsetNs.count == scroll.visibleLookupDurationNs.count else {
            throw PineNativeProfileContractError.invalidResult("paired scroll samples are not atomic")
        }
        guard let queryCount = Int(exactly: accessibility.queryPairCount ?? 0) else {
            throw PineNativeProfileContractError.invalidResult("queryPairCount exceeds host integer range")
        }
        let queryArrays = [
            accessibility.queryPairStartOffsetNs.count,
            accessibility.firstQueryDurationNs.count,
            accessibility.cachedQueryDurationNs.count,
            accessibility.itemCount.count,
            accessibility.firstQueryExtractionDelta.count,
            accessibility.cachedQueryExtractionDelta.count,
        ]
        guard queryArrays.allSatisfy({ $0 == queryCount }) else {
            throw PineNativeProfileContractError.invalidResult("accessibility query pair is not atomic")
        }
        try validateSummary(display.callbackIntervalNs, overflow: display.sampleOverflowCount, summary: display.summaryMs)
        try validateSummary(scroll.drawDurationNs, overflow: scroll.drawSampleOverflowCount, summary: scroll.drawSummaryMs)
        try validateSummary(
            scroll.visibleLookupDurationNs,
            overflow: scroll.visibleLookupSampleOverflowCount,
            summary: scroll.visibleLookupSummaryMs
        )
        try validateSummary(
            accessibility.firstQueryDurationNs,
            overflow: accessibility.sampleOverflowCount,
            summary: accessibility.firstQuerySummaryMs
        )
        try validateSummary(
            accessibility.cachedQueryDurationNs,
            overflow: accessibility.sampleOverflowCount,
            summary: accessibility.cachedQuerySummaryMs
        )
        if !scroll.drawCountByQuarter.isEmpty || !scroll.drawStartOffsetNs.isEmpty {
            guard let measureDurationNs = configuration.measureDurationNs else {
                throw PineNativeProfileContractError.invalidResult(
                    "draw samples require a measurement duration"
                )
            }
            let counts = try PineNativeProfileQuarterCounter.counts(
                startOffsetNs: scroll.drawStartOffsetNs,
                measureDurationNs: measureDurationNs
            )
            guard counts == scroll.drawCountByQuarter else {
                throw PineNativeProfileContractError.invalidResult("drawCountByQuarter does not match samples")
            }
        }
        if profile == nil {
            guard allInvariantValues().allSatisfy({ $0 == nil }) else {
                throw PineNativeProfileContractError.invalidResult(
                    "unparsed profile requires null invariants"
                )
            }
        } else if profile == .scroll {
            guard invariants.accessibilityPairsPresentInEveryQuarter == nil,
                  invariants.firstQueriesExtractOneNonEmptyTree == nil,
                  invariants.cachedQueriesReuseExtraction == nil else {
                throw PineNativeProfileContractError.invalidResult("scroll query invariants must be null")
            }
        } else if profile == .accessibility {
            guard invariants.noAccessibilityExtractionInScrollProfile == nil else {
                throw PineNativeProfileContractError.invalidResult("accessibility scroll invariant must be null")
            }
        }
        try validateReportedInvariants()
        try validateBaselineEligibility()
        let overflowCounts = [
            display.sampleOverflowCount,
            scroll.drawSampleOverflowCount,
            scroll.visibleLookupSampleOverflowCount,
            accessibility.sampleOverflowCount,
        ]
        let hasPositiveOverflow = overflowCounts.contains { ($0 ?? 0) > 0 }
        if hasPositiveOverflow, error?.stage != .sampleOverflow {
            throw PineNativeProfileContractError.invalidResult(
                "positive sample overflow requires sample_overflow stage"
            )
        }
        if status == .passed {
            guard error == nil else {
                throw PineNativeProfileContractError.invalidResult("passed result must not have an error")
            }
            try validateParsedInputs()
            try validateCompleteResult(stage: "passed result")
            let computed = try computedInvariants()
            guard invariants == computed,
                  applicableInvariantPairs().allSatisfy({ $0.1 == true }) else {
                throw PineNativeProfileContractError.invalidResult("reported invariants do not match samples")
            }
        } else {
            guard let error, !error.message.isEmpty else {
                throw PineNativeProfileContractError.invalidResult("failed result requires an error")
            }
            if error.stage != .launchConfiguration {
                try validateParsedInputs()
            }
            switch error.stage {
            case .launchConfiguration, .layout, .lifecycleInterrupted:
                break
            case .sampleOverflow:
                // Warm-up cadence belongs to display samples but is not exported as measurement data.
                let hasOwnedSamples = hasRawSamples() || (display.sampleOverflowCount ?? 0) > 0
                guard hasPositiveOverflow, hasCompleteGeometry(), hasOwnedSamples else {
                    throw PineNativeProfileContractError.invalidResult(
                        "sample_overflow requires geometry, owned samples, and owning overflow"
                    )
                }
            case .draw, .accessibilityQuery:
                guard hasCompleteGeometry(), hasRawSamples(), hasCompleteCounters(),
                      accessibility.extractionAttemptDelta != nil else {
                    throw PineNativeProfileContractError.invalidResult(
                        "draw and accessibility_query require geometry, samples, and counters"
                    )
                }
            case .workloadIntegrity:
                try validateCompleteResult(stage: "workload_integrity")
                let computed = try computedInvariants()
                guard invariants == computed else {
                    throw PineNativeProfileContractError.invalidResult(
                        "workload_integrity invariants do not match samples"
                    )
                }
                let falseNames = Set(applicableInvariantPairs().compactMap { name, value in
                    value == false ? name : nil
                })
                let mentionedNames = invariantNamesInMessage(error.message)
                guard !falseNames.isEmpty, mentionedNames == falseNames else {
                    throw PineNativeProfileContractError.invalidResult(
                        "workload_integrity message must list exactly the false invariants"
                    )
                }
            case .jsonEncode, .outputWrite:
                try validateCompleteResult(stage: error.stage.rawValue)
            }
        }
        try validateForEncoding()
    }

    private func validatePlatformAndBuildMetadata() throws {
        guard isCanonicalRunId(runId),
              !platform.osVersion.isEmpty,
              !platform.deviceModel.isEmpty,
              isLowercaseHex(build.gitRevision, count: 40),
              build.gitTreeState == "clean" || build.gitTreeState == "dirty",
              !build.appVersion.isEmpty,
              !build.buildConfiguration.isEmpty,
              build.ffiAbiVersion == 12,
              build.profileHarnessVersion == 1 else {
            throw PineNativeProfileContractError.invalidResult(
                "platform and build metadata must be available"
            )
        }
        if let name = fixture.name, name != "long-xhtml-horizontal" {
            throw PineNativeProfileContractError.invalidResult("fixture name is not canonical")
        }
        if let repetitions = fixture.repetitions, repetitions != 64 {
            throw PineNativeProfileContractError.invalidResult("fixture repetitions must be 64")
        }
        if let digest = fixture.utf8Sha256,
           digest != "f195f468e11d59d06d2714374cfd4dacc8323d7e585c77f5a60015f69b1352d4" {
            throw PineNativeProfileContractError.invalidResult("fixture digest is not canonical")
        }
        if let thermalState = environment.thermalState,
           !["nominal", "fair", "serious", "critical", "unknown"].contains(thermalState) {
            throw PineNativeProfileContractError.invalidResult("thermal state is invalid")
        }
        if let powerSource = environment.powerSource,
           !["battery", "external", "unknown"].contains(powerSource) {
            throw PineNativeProfileContractError.invalidResult("power source is invalid")
        }
    }

    private func validatePlatformSpecificDisplay() throws {
        if platform.name == .ios {
            guard display.activeDisplayModeRefreshRateHz == nil else {
                throw PineNativeProfileContractError.invalidResult(
                    "iOS activeDisplayModeRefreshRateHz must be null"
                )
            }
            if let source = display.cadenceSource, source != "target_timestamp" {
                throw PineNativeProfileContractError.invalidResult(
                    "iOS cadenceSource must be target_timestamp"
                )
            }
            guard display.missedEstimateUnavailableReason == nil else {
                throw PineNativeProfileContractError.invalidResult(
                    "iOS missed-estimate reason must be null"
                )
            }
        } else if let source = display.cadenceSource, source != "display_mode" {
            throw PineNativeProfileContractError.invalidResult(
                "Android cadenceSource must be display_mode"
            )
        }
    }

    private func validateFootprint() throws {
        let values = (
            footprint.beforeWarmupBytes,
            footprint.afterMeasurementBytes,
            footprint.deltaBytes
        )
        if footprint.metric == "unavailable" {
            guard values.0 == nil, values.1 == nil, values.2 == nil else {
                throw PineNativeProfileContractError.invalidResult(
                    "unavailable footprint requires null values"
                )
            }
            return
        }
        let expectedMetric = platform.name == .ios ? "phys_footprint" : "pss"
        guard footprint.metric == expectedMetric,
              let before = values.0,
              let after = values.1,
              let delta = values.2,
              exactSignedDifference(after, before) == delta else {
            throw PineNativeProfileContractError.invalidResult(
                "available footprint metric and values are inconsistent"
            )
        }
    }

    private func validateArrayBounds() throws {
        let displayCounts: [Int] = [
            display.callbackStartOffsetNs.count,
            display.callbackIntervalNs.count,
            display.scheduledPeriodNs.count,
            display.displayModeId.count,
            display.displayModeRefreshRateHz.count,
        ]
        let scrollCounts: [Int] = [
            scroll.drawStartOffsetNs.count,
            scroll.drawDurationNs.count,
            scroll.visibleLookupStartOffsetNs.count,
            scroll.visibleLookupDurationNs.count,
            scroll.drawCountByQuarter.count,
        ]
        let accessibilityCounts: [Int] = [
            accessibility.queryPairStartOffsetNs.count,
            accessibility.firstQueryDurationNs.count,
            accessibility.cachedQueryDurationNs.count,
            accessibility.itemCount.count,
            accessibility.firstQueryExtractionDelta.count,
            accessibility.cachedQueryExtractionDelta.count,
        ]
        let resultCounts = [measurementNotes.count]
        guard (displayCounts + scrollCounts + accessibilityCounts + resultCounts)
            .allSatisfy({ $0 <= 8_192 }) else {
            throw PineNativeProfileContractError.invalidResult(
                "schema arrays cannot exceed 8192 entries"
            )
        }
    }

    private func validateReportedInvariants() throws {
        try validateReportedBoolean(
            invariants.noCoreRelayoutDuringMeasurement,
            expected: counters.coreRelayoutAttemptDelta.map { $0 == 0 },
            name: "noCoreRelayoutDuringMeasurement"
        )
        try validateReportedBoolean(
            invariants.noHostShapingDuringMeasurement,
            expected: counters.hostShaperInvocationDelta.map { $0 == 0 },
            name: "noHostShapingDuringMeasurement"
        )
        try validateReportedBoolean(
            invariants.noVisibleBufferGrowthAfterWarmup,
            expected: counters.visibleBufferResizeDelta.map { $0 == 0 },
            name: "noVisibleBufferGrowthAfterWarmup"
        )
        let callbackCount = display.callbackStartOffsetNs.count
        let drawCount = scroll.drawDurationNs.count
        try validateReportedBoolean(
            invariants.displayAndDrawSamplesPresent,
            expected: callbackCount > 0 && drawCount > 0,
            name: "displayAndDrawSamplesPresent"
        )
        let drawQuarterCoverage: Bool?
        if let measureDurationNs = configuration.measureDurationNs {
            let counts = try PineNativeProfileQuarterCounter.counts(
                startOffsetNs: scroll.drawStartOffsetNs,
                measureDurationNs: measureDurationNs
            )
            drawQuarterCoverage = PineNativeProfileQuarterCounter.coversEveryQuarter(counts)
        } else {
            drawQuarterCoverage = nil
        }
        try validateReportedBoolean(
            invariants.drawPresentInEveryQuarter,
            expected: drawQuarterCoverage,
            name: "drawPresentInEveryQuarter"
        )
        try validateReportedBoolean(
            invariants.drawToCallbackRatioAtLeastHalf,
            expected: callbackCount > 0 && drawCount * 2 >= callbackCount,
            name: "drawToCallbackRatioAtLeastHalf"
        )
        try validateReportedBoolean(
            invariants.scrollDistancePositive,
            expected: scroll.absoluteDistanceLogicalPx.map { $0 > 0 },
            name: "scrollDistancePositive"
        )
        if profile == .scroll {
            try validateReportedBoolean(
                invariants.noAccessibilityExtractionInScrollProfile,
                expected: accessibility.extractionAttemptDelta.map { $0 == 0 },
                name: "noAccessibilityExtractionInScrollProfile"
            )
        } else if profile == .accessibility {
            try validateReportedBoolean(
                invariants.accessibilityPairsPresentInEveryQuarter,
                expected: accessibilityPairsCoverEveryQuarter(),
                name: "accessibilityPairsPresentInEveryQuarter"
            )
            let firstQueriesAreValid = !accessibility.itemCount.isEmpty
                && zip(accessibility.itemCount, accessibility.firstQueryExtractionDelta)
                    .allSatisfy { $0 > 0 && $1 == 1 }
            try validateReportedBoolean(
                invariants.firstQueriesExtractOneNonEmptyTree,
                expected: firstQueriesAreValid,
                name: "firstQueriesExtractOneNonEmptyTree"
            )
            try validateReportedBoolean(
                invariants.cachedQueriesReuseExtraction,
                expected: !accessibility.cachedQueryExtractionDelta.isEmpty
                    && accessibility.cachedQueryExtractionDelta.allSatisfy { $0 == 0 },
                name: "cachedQueriesReuseExtraction"
            )
        }
    }

    private func validateBaselineEligibility() throws {
        let displayModeStable = derivedDisplayModeStable()
        let expected: [(String, Bool?, Bool?)] = [
            ("physicalDevice", baselineEligibility.physicalDevice, !platform.isSimulatorOrEmulator),
            (
                "lowPowerModeDisabled",
                baselineEligibility.lowPowerModeDisabled,
                environment.lowPowerMode.map { !$0 }
            ),
            ("cleanGitTree", baselineEligibility.cleanGitTree, build.gitTreeState == "clean"),
            ("displayModeStable", baselineEligibility.displayModeStable, displayModeStable),
            (
                "requestedOrScheduledCadenceAtLeast115Hz",
                baselineEligibility.requestedOrScheduledCadenceAtLeast115Hz,
                derivedCadenceEligibility(displayModeStable: displayModeStable)
            ),
        ]
        for (name, reported, derived) in expected {
            try validateReportedBoolean(reported, expected: derived, name: name)
        }
        let reportedInputs = [
            baselineEligibility.physicalDevice,
            baselineEligibility.lowPowerModeDisabled,
            baselineEligibility.cleanGitTree,
            baselineEligibility.displayModeStable,
            baselineEligibility.requestedOrScheduledCadenceAtLeast115Hz,
        ]
        let conjunction = reportedInputs.contains(where: { $0 == nil })
            ? nil
            : reportedInputs.allSatisfy { $0 == true }
        guard baselineEligibility.eligibleFor120HzBaseline == conjunction else {
            throw PineNativeProfileContractError.invalidResult(
                "eligibleFor120HzBaseline must equal the eligibility conjunction"
            )
        }
    }

    private func validateReportedBoolean(
        _ reported: Bool?,
        expected: Bool?,
        name: String
    ) throws {
        if let reported, reported != expected {
            throw PineNativeProfileContractError.invalidResult(
                "\(name) contradicts raw result data"
            )
        }
    }

    private func allInvariantValues() -> [Bool?] {
        [
            invariants.noCoreRelayoutDuringMeasurement,
            invariants.noHostShapingDuringMeasurement,
            invariants.noAccessibilityExtractionInScrollProfile,
            invariants.noVisibleBufferGrowthAfterWarmup,
            invariants.displayAndDrawSamplesPresent,
            invariants.drawPresentInEveryQuarter,
            invariants.drawToCallbackRatioAtLeastHalf,
            invariants.scrollDistancePositive,
            invariants.accessibilityPairsPresentInEveryQuarter,
            invariants.firstQueriesExtractOneNonEmptyTree,
            invariants.cachedQueriesReuseExtraction,
        ]
    }

    private func accessibilityPairsCoverEveryQuarter() -> Bool? {
        guard let measureDurationNs = configuration.measureDurationNs,
              measureDurationNs > 0 else {
            return nil
        }
        var covered = Set<Int>()
        for start in accessibility.queryPairStartOffsetNs where start < measureDurationNs {
            let product = start.multipliedFullWidth(by: 4)
            covered.insert(Int(measureDurationNs.dividingFullWidth(product).quotient))
        }
        return covered == Set(0...3)
    }

    private func derivedDisplayModeStable() -> Bool? {
        guard let changeCount = display.displayModeChangeCount else { return nil }
        if platform.name == .ios {
            return changeCount == 0
        }
        guard let activeRate = display.activeDisplayModeRefreshRateHz else { return nil }
        guard let firstId = display.displayModeId.first,
              let firstRate = display.displayModeRefreshRateHz.first else {
            return false
        }
        return changeCount == 0
            && display.displayModeId.allSatisfy { $0 == firstId }
            && display.displayModeRefreshRateHz.allSatisfy { $0 == firstRate }
            && firstRate == activeRate
    }

    private func derivedCadenceEligibility(displayModeStable: Bool?) -> Bool? {
        guard display.cadenceSource != nil else { return nil }
        if platform.name == .ios {
            guard !display.scheduledPeriodNs.isEmpty else { return false }
            let fastPeriods = display.scheduledPeriodNs.filter {
                $0 > 0 && $0 <= 1_000_000_000 / 115
            }.count
            return fastPeriods * 100 >= display.scheduledPeriodNs.count * 95
        }
        guard let activeRate = display.activeDisplayModeRefreshRateHz,
              let displayModeStable else {
            return nil
        }
        let preferred = display.requestedFrameRateRangeHz.preferred
        return displayModeStable
            && activeRate >= 115
            && (preferred == nil || preferred! >= 115)
    }

    private func exactSignedDifference(_ left: UInt64, _ right: UInt64) -> Int64? {
        if left >= right {
            let difference = left - right
            return difference <= UInt64(Int64.max) ? Int64(difference) : nil
        }
        let difference = right - left
        let minimumMagnitude = UInt64(Int64.max) + 1
        if difference == minimumMagnitude {
            return Int64.min
        }
        return difference <= UInt64(Int64.max) ? -Int64(difference) : nil
    }

    private func isLowercaseHex(_ value: String, count: Int) -> Bool {
        value.utf8.count == count && value.utf8.allSatisfy {
            (48...57).contains($0) || (97...102).contains($0)
        }
    }

    private func isCanonicalRunId(_ value: String) -> Bool {
        let bytes = Array(value.utf8)
        guard bytes.count == 36,
              [8, 13, 18, 23].allSatisfy({ bytes[$0] == 45 }),
              (49...53).contains(bytes[14]),
              [56, 57, 97, 98].contains(bytes[19]) else {
            return false
        }
        for (index, byte) in bytes.enumerated() where ![8, 13, 18, 23].contains(index) {
            guard (48...57).contains(byte) || (97...102).contains(byte) else { return false }
        }
        return true
    }

    private func validateParsedInputs() throws {
        guard let profile,
              fixture.name != nil,
              fixture.repetitions != nil,
              fixture.utf8Sha256 != nil,
              let warmupDurationNs = configuration.warmupDurationNs,
              let measureDurationNs = configuration.measureDurationNs,
              let speed = configuration.scrollSpeedLogicalPxPerSecond,
              let cadenceNs = configuration.accessibilityCadenceNs,
              let reportedCapacity = configuration.sampleCapacity else {
            throw PineNativeProfileContractError.invalidResult(
                "failure stage requires profile, fixture, and configuration"
            )
        }
        let validated = try PineNativeProfileConfiguration.validated(
            profile: profile,
            warmupDurationNs: warmupDurationNs,
            measureDurationNs: measureDurationNs,
            scrollSpeedLogicalPxPerSecond: speed,
            accessibilityCadenceNs: cadenceNs
        )
        guard validated.sampleCapacity == reportedCapacity else {
            throw PineNativeProfileContractError.invalidResult(
                "sampleCapacity does not match the configured durations"
            )
        }
    }

    private func validateCompleteResult(stage: String) throws {
        guard hasCompleteGeometry(),
              scroll.drawCountByQuarter.count == 4,
              environment.thermalState != nil,
              environment.lowPowerMode != nil,
              environment.powerSource != nil,
              hasCompleteCounters(),
              accessibility.queryPairCount != nil,
              accessibility.extractionAttemptDelta != nil,
              [
                  display.sampleOverflowCount,
                  scroll.drawSampleOverflowCount,
                  scroll.visibleLookupSampleOverflowCount,
                  accessibility.sampleOverflowCount,
              ].allSatisfy({ $0 == 0 }),
              applicableInvariantPairs().allSatisfy({ $0.1 != nil }),
              baselineEligibility.physicalDevice != nil,
              baselineEligibility.lowPowerModeDisabled != nil,
              baselineEligibility.cleanGitTree != nil,
              baselineEligibility.displayModeStable != nil,
              baselineEligibility.requestedOrScheduledCadenceAtLeast115Hz != nil,
              baselineEligibility.eligibleFor120HzBaseline != nil,
              display.maximumRefreshRateHz != nil,
              display.observedEffectiveRefreshRateHz != nil,
              display.cadenceSource != nil,
              display.displayModeChangeCount != nil,
              display.sampleOverflowCount != nil else {
            throw PineNativeProfileContractError.invalidResult("\(stage) requires a complete result")
        }
        if platform.name == .ios {
            guard display.cadenceSource == "target_timestamp",
                  display.callbackStartOffsetNs.isEmpty || display.nominalPeriodNs != nil,
                  display.estimatedMissedPeriods != nil,
                  display.missedEstimateUnavailableReason == nil else {
                throw PineNativeProfileContractError.invalidResult(
                    "\(stage) requires complete iOS cadence metadata"
                )
            }
        } else {
            guard display.cadenceSource == "display_mode",
                  display.activeDisplayModeRefreshRateHz != nil else {
                throw PineNativeProfileContractError.invalidResult(
                    "\(stage) requires complete Android cadence metadata"
                )
            }
            if !display.callbackStartOffsetNs.isEmpty,
               display.displayModeChangeCount == 0,
               display.nominalPeriodNs == nil {
                throw PineNativeProfileContractError.invalidResult(
                    "\(stage) requires Android nominal cadence"
                )
            }
            if let changeCount = display.displayModeChangeCount, changeCount > 0 {
                guard display.estimatedMissedPeriods == nil,
                      display.missedEstimateUnavailableReason == .modeChanged else {
                    throw PineNativeProfileContractError.invalidResult(
                        "\(stage) requires mode_changed for an Android mode change"
                    )
                }
            } else {
                let available = display.estimatedMissedPeriods != nil
                    && display.missedEstimateUnavailableReason == nil
                let mismatch = display.estimatedMissedPeriods == nil
                    && display.missedEstimateUnavailableReason == .cadenceMismatch
                guard available || mismatch else {
                    throw PineNativeProfileContractError.invalidResult(
                        "\(stage) requires an Android estimate or cadence_mismatch"
                    )
                }
            }
        }
    }

    private func hasCompleteGeometry() -> Bool {
        scroll.viewportWidthLogicalPx != nil
            && scroll.viewportHeightLogicalPx != nil
            && scroll.contentHeightLogicalPx != nil
            && scroll.startOffsetLogicalPx != nil
            && scroll.endOffsetLogicalPx != nil
            && scroll.absoluteDistanceLogicalPx != nil
    }

    private func hasRawSamples() -> Bool {
        !display.callbackStartOffsetNs.isEmpty
            || !display.callbackIntervalNs.isEmpty
            || !display.scheduledPeriodNs.isEmpty
            || !display.displayModeId.isEmpty
            || !scroll.drawStartOffsetNs.isEmpty
            || !scroll.visibleLookupStartOffsetNs.isEmpty
            || !accessibility.queryPairStartOffsetNs.isEmpty
    }

    private func hasCompleteCounters() -> Bool {
        counters.coreRelayoutAttemptDelta != nil
            && counters.hostShaperInvocationDelta != nil
            && counters.visibleBufferResizeDelta != nil
            && counters.verticalLayoutBuildDelta != nil
            && counters.imageDrawCount != nil
    }

    private func applicableInvariantPairs() -> [(String, Bool?)] {
        var pairs: [(String, Bool?)] = [
            ("noCoreRelayoutDuringMeasurement", invariants.noCoreRelayoutDuringMeasurement),
            ("noHostShapingDuringMeasurement", invariants.noHostShapingDuringMeasurement),
            ("noVisibleBufferGrowthAfterWarmup", invariants.noVisibleBufferGrowthAfterWarmup),
            ("displayAndDrawSamplesPresent", invariants.displayAndDrawSamplesPresent),
            ("drawPresentInEveryQuarter", invariants.drawPresentInEveryQuarter),
            ("drawToCallbackRatioAtLeastHalf", invariants.drawToCallbackRatioAtLeastHalf),
            ("scrollDistancePositive", invariants.scrollDistancePositive),
        ]
        if profile == .scroll {
            pairs.append((
                "noAccessibilityExtractionInScrollProfile",
                invariants.noAccessibilityExtractionInScrollProfile
            ))
        } else if profile == .accessibility {
            pairs.append(contentsOf: [
                ("accessibilityPairsPresentInEveryQuarter", invariants.accessibilityPairsPresentInEveryQuarter),
                ("firstQueriesExtractOneNonEmptyTree", invariants.firstQueriesExtractOneNonEmptyTree),
                ("cachedQueriesReuseExtraction", invariants.cachedQueriesReuseExtraction),
            ])
        }
        return pairs
    }

    private func invariantNamesInMessage(_ message: String) -> Set<String> {
        let allNames = Set(applicableInvariantPairs().map(\.0))
        let words = message.split { !$0.isLetter && !$0.isNumber }.map(String.init)
        return Set(words).intersection(allNames)
    }

    private func validateSummary(
        _ samples: [UInt64],
        overflow: UInt64?,
        summary: PineNativeProfileSummaryMs?
    ) throws {
        let shouldExist = !samples.isEmpty && overflow == 0
        guard (summary != nil) == shouldExist else {
            throw PineNativeProfileContractError.invalidResult("summary nullability does not match samples")
        }
        if shouldExist {
            let expected = try PineNativeProfileStatistics.summaryMilliseconds(samples)
            guard summary == expected else {
                throw PineNativeProfileContractError.invalidResult(
                    "summary does not match nearest-rank raw samples"
                )
            }
        }
    }

    private func validateDerivedCadence() throws {
        let expected: PineNativeProfileCadenceEstimate
        if platform.name == .ios {
            expected = try PineNativeProfileStatistics.iosCadence(
                callbackIntervalNs: display.callbackIntervalNs,
                scheduledPeriodNs: display.scheduledPeriodNs
            )
        } else {
            guard !display.callbackStartOffsetNs.isEmpty else {
                guard display.nominalPeriodNs == nil,
                      display.estimatedMissedPeriods == nil,
                      display.missedEstimateUnavailableReason == nil else {
                    throw PineNativeProfileContractError.invalidResult(
                        "empty Android cadence samples require unavailable derived metrics"
                    )
                }
                return
            }
            guard let activeRate = display.activeDisplayModeRefreshRateHz else {
                throw PineNativeProfileContractError.invalidResult(
                    "Android cadence samples require an active display rate"
                )
            }
            let warmupIntervals: [UInt64]
            if let observedRate = display.observedEffectiveRefreshRateHz {
                warmupIntervals = [try PineNativeProfileStatistics.roundedPeriodNanoseconds(
                    refreshRateHz: observedRate
                )]
            } else {
                warmupIntervals = []
            }
            expected = try PineNativeProfileStatistics.androidCadence(
                warmupCallbackIntervalNs: warmupIntervals,
                measurementCallbackIntervalNs: display.callbackIntervalNs,
                displayModeId: display.displayModeId,
                displayModeRefreshRateHz: display.displayModeRefreshRateHz,
                activeDisplayModeRefreshRateHz: activeRate
            )
        }
        guard display.nominalPeriodNs == expected.nominalPeriodNs,
              display.estimatedMissedPeriods == expected.estimatedMissedPeriods,
              display.missedEstimateUnavailableReason == expected.unavailableReason else {
            throw PineNativeProfileContractError.invalidResult(
                "reported cadence metrics do not match raw observations"
            )
        }
    }
}

public enum PineNativeProfileJSON {
    public static func encode(_ result: PineNativeProfileResult) throws -> Data {
        try result.validateForEncoding()
        let encoder = JSONEncoder()
        encoder.outputFormatting = [.sortedKeys]
        return try encoder.encode(result)
    }
}

public enum PineNativeProfileQuarterCounter {
    public static func counts(
        startOffsetNs: [UInt64],
        measureDurationNs: UInt64
    ) throws -> [UInt64] {
        guard measureDurationNs > 0 else {
            throw PineNativeProfileContractError.invalidConfiguration("measurement duration must be positive")
        }
        var counts = [UInt64](repeating: 0, count: 4)
        for start in startOffsetNs {
            guard start < measureDurationNs else {
                throw PineNativeProfileContractError.invalidSamples(
                    "sample timestamp must be inside the measurement interval"
                )
            }
            let product = start.multipliedFullWidth(by: 4)
            let quarter = Int(measureDurationNs.dividingFullWidth(product).quotient)
            counts[quarter] += 1
        }
        return counts
    }

    public static func coversEveryQuarter(_ counts: [UInt64]) -> Bool {
        counts.count == 4 && counts.allSatisfy { $0 > 0 }
    }
}

public enum PineNativeProfileExtractionOutcome: Equatable {
    case success
    case failure(String)
}

public struct PineNativeProfileExtractionEvent: Equatable {
    public var generation: UInt64
    public var outcome: PineNativeProfileExtractionOutcome

    public init(generation: UInt64, outcome: PineNativeProfileExtractionOutcome) {
        self.generation = generation
        self.outcome = outcome
    }
}

public final class PineNativeProfileExtractionOutcomeStore {
    private var event: PineNativeProfileExtractionEvent?

    public init() {}

    @discardableResult
    public func record(generation: UInt64, outcome: PineNativeProfileExtractionOutcome) -> Bool {
        guard event == nil else { return false }
        event = PineNativeProfileExtractionEvent(generation: generation, outcome: outcome)
        return true
    }

    public func clear() {
        event = nil
    }

    public func consume(
        expectedGeneration: UInt64,
        newerThan priorGeneration: UInt64
    ) -> PineNativeProfileExtractionEvent? {
        guard let event else { return nil }
        self.event = nil
        guard
              event.generation == expectedGeneration,
              event.generation > priorGeneration else {
            return nil
        }
        return event
    }
}

import Foundation

public final class PineNativeProfileUInt64Buffer {
    private var storage: [UInt64]
    public private(set) var count = 0

    public var capacity: Int { storage.count }
    public var allocatedCount: Int { storage.count }
    public var canAppend: Bool { count < storage.count }

    public init(capacity: Int) throws {
        try PineNativeProfileBufferCapacities.validate(capacity)
        storage = [UInt64](repeating: 0, count: capacity)
    }

    @discardableResult
    public func append(_ value: UInt64) -> Bool {
        guard canAppend else { return false }
        appendUnchecked(value)
        return true
    }

    fileprivate func appendUnchecked(_ value: UInt64) {
        precondition(canAppend)
        storage[count] = value
        count += 1
    }

    public func values() -> [UInt64] {
        Array(storage.prefix(count))
    }
}

public final class PineNativeProfileDoubleBuffer {
    private var storage: [Double]
    public private(set) var count = 0

    public var capacity: Int { storage.count }
    public var allocatedCount: Int { storage.count }
    public var canAppend: Bool { count < storage.count }

    public init(capacity: Int) throws {
        try PineNativeProfileBufferCapacities.validate(capacity)
        storage = [Double](repeating: 0, count: capacity)
    }

    @discardableResult
    public func append(_ value: Double) -> Bool {
        guard canAppend else { return false }
        appendUnchecked(value)
        return true
    }

    fileprivate func appendUnchecked(_ value: Double) {
        precondition(canAppend)
        storage[count] = value
        count += 1
    }

    public func values() -> [Double] {
        Array(storage.prefix(count))
    }
}

public struct PineNativeProfileBufferCapacities: Equatable {
    public enum AccessibilityField: CaseIterable {
        case start
        case firstDuration
        case cachedDuration
        case itemCount
        case firstExtractionDelta
        case cachedExtractionDelta
    }

    public var callbackStart: Int
    public var callbackInterval: Int
    public var scheduledPeriod: Int
    public var displayModeId: Int
    public var displayModeRefreshRate: Int
    public var drawStart: Int
    public var drawDuration: Int
    public var lookupStart: Int
    public var lookupDuration: Int
    public var accessibilityStart: Int
    public var accessibilityFirstDuration: Int
    public var accessibilityCachedDuration: Int
    public var accessibilityItemCount: Int
    public var accessibilityFirstExtractionDelta: Int
    public var accessibilityCachedExtractionDelta: Int

    public init(all capacity: Int) throws {
        try Self.validate(capacity)
        callbackStart = capacity
        callbackInterval = capacity
        scheduledPeriod = capacity
        displayModeId = capacity
        displayModeRefreshRate = capacity
        drawStart = capacity
        drawDuration = capacity
        lookupStart = capacity
        lookupDuration = capacity
        accessibilityStart = capacity
        accessibilityFirstDuration = capacity
        accessibilityCachedDuration = capacity
        accessibilityItemCount = capacity
        accessibilityFirstExtractionDelta = capacity
        accessibilityCachedExtractionDelta = capacity
    }

    public mutating func setAccessibilityCapacity(
        _ capacity: Int,
        for field: AccessibilityField
    ) {
        switch field {
        case .start:
            accessibilityStart = capacity
        case .firstDuration:
            accessibilityFirstDuration = capacity
        case .cachedDuration:
            accessibilityCachedDuration = capacity
        case .itemCount:
            accessibilityItemCount = capacity
        case .firstExtractionDelta:
            accessibilityFirstExtractionDelta = capacity
        case .cachedExtractionDelta:
            accessibilityCachedExtractionDelta = capacity
        }
    }

    public func validate() throws {
        for capacity in [
            callbackStart,
            callbackInterval,
            scheduledPeriod,
            displayModeId,
            displayModeRefreshRate,
            drawStart,
            drawDuration,
            lookupStart,
            lookupDuration,
            accessibilityStart,
            accessibilityFirstDuration,
            accessibilityCachedDuration,
            accessibilityItemCount,
            accessibilityFirstExtractionDelta,
            accessibilityCachedExtractionDelta,
        ] {
            try Self.validate(capacity)
        }
    }

    fileprivate static func validate(_ capacity: Int) throws {
        guard (1...8_192).contains(capacity) else {
            throw PineNativeProfileContractError.invalidConfiguration(
                "primitive sample capacity must be between 1 and 8192"
            )
        }
    }
}

public enum PineNativeProfileRecorderState: Equatable {
    case waitingForLayout
    case warmingUp
    case measuring
    case writing
    case terminal
}

public final class PineNativeProfileAccessibilityReservation {
    private enum State {
        case pending
        case consumed
        case cancelled
    }

    private weak var recorder: PineNativeProfileRecorder?
    private var state: State = .pending

    fileprivate init(recorder: PineNativeProfileRecorder) {
        self.recorder = recorder
    }

    @discardableResult
    public func commit(
        startOffsetNs: UInt64,
        firstDurationNs: UInt64,
        cachedDurationNs: UInt64,
        itemCount: UInt64,
        firstExtractionDelta: UInt64,
        cachedExtractionDelta: UInt64
    ) -> Bool {
        guard state == .pending, let recorder else { return false }
        return recorder.consume(
            self,
            startOffsetNs: startOffsetNs,
            firstDurationNs: firstDurationNs,
            cachedDurationNs: cachedDurationNs,
            itemCount: itemCount,
            firstExtractionDelta: firstExtractionDelta,
            cachedExtractionDelta: cachedExtractionDelta
        )
    }

    @discardableResult
    public func cancel() -> Bool {
        guard state == .pending, let recorder else { return false }
        return recorder.cancel(self)
    }

    fileprivate func markConsumed() {
        state = .consumed
        recorder = nil
    }

    fileprivate func markCancelled() {
        state = .cancelled
        recorder = nil
    }
}

public final class PineNativeProfileRecorder {
    public private(set) var state: PineNativeProfileRecorderState = .waitingForLayout
    public private(set) var terminalError: PineNativeProfileError?
    public private(set) var displaySampleOverflowCount: UInt64 = 0
    public private(set) var drawSampleOverflowCount: UInt64 = 0
    public private(set) var visibleLookupSampleOverflowCount: UInt64 = 0
    public private(set) var accessibilitySampleOverflowCount: UInt64 = 0

    private let measureDurationNs: UInt64
    private let callbackStarts: PineNativeProfileUInt64Buffer
    private let callbackIntervals: PineNativeProfileUInt64Buffer
    private let warmupCallbackIntervals: PineNativeProfileUInt64Buffer
    private let scheduledPeriods: PineNativeProfileUInt64Buffer
    private let modeIds: PineNativeProfileUInt64Buffer
    private let modeRates: PineNativeProfileDoubleBuffer
    private let drawStarts: PineNativeProfileUInt64Buffer
    private let drawDurations: PineNativeProfileUInt64Buffer
    private let lookupStarts: PineNativeProfileUInt64Buffer
    private let lookupDurations: PineNativeProfileUInt64Buffer
    private let accessibilityStarts: PineNativeProfileUInt64Buffer
    private let firstQueryDurations: PineNativeProfileUInt64Buffer
    private let cachedQueryDurations: PineNativeProfileUInt64Buffer
    private let accessibilityItemCounts: PineNativeProfileUInt64Buffer
    private let firstExtractionDeltas: PineNativeProfileUInt64Buffer
    private let cachedExtractionDeltas: PineNativeProfileUInt64Buffer
    private weak var activeAccessibilityReservation: PineNativeProfileAccessibilityReservation?

    public init(
        capacities: PineNativeProfileBufferCapacities,
        measureDurationNs: UInt64
    ) throws {
        try capacities.validate()
        self.measureDurationNs = measureDurationNs
        callbackStarts = try PineNativeProfileUInt64Buffer(capacity: capacities.callbackStart)
        callbackIntervals = try PineNativeProfileUInt64Buffer(capacity: capacities.callbackInterval)
        warmupCallbackIntervals = try PineNativeProfileUInt64Buffer(capacity: capacities.callbackInterval)
        scheduledPeriods = try PineNativeProfileUInt64Buffer(capacity: capacities.scheduledPeriod)
        modeIds = try PineNativeProfileUInt64Buffer(capacity: capacities.displayModeId)
        modeRates = try PineNativeProfileDoubleBuffer(capacity: capacities.displayModeRefreshRate)
        drawStarts = try PineNativeProfileUInt64Buffer(capacity: capacities.drawStart)
        drawDurations = try PineNativeProfileUInt64Buffer(capacity: capacities.drawDuration)
        lookupStarts = try PineNativeProfileUInt64Buffer(capacity: capacities.lookupStart)
        lookupDurations = try PineNativeProfileUInt64Buffer(capacity: capacities.lookupDuration)
        accessibilityStarts = try PineNativeProfileUInt64Buffer(capacity: capacities.accessibilityStart)
        firstQueryDurations = try PineNativeProfileUInt64Buffer(
            capacity: capacities.accessibilityFirstDuration
        )
        cachedQueryDurations = try PineNativeProfileUInt64Buffer(
            capacity: capacities.accessibilityCachedDuration
        )
        accessibilityItemCounts = try PineNativeProfileUInt64Buffer(
            capacity: capacities.accessibilityItemCount
        )
        firstExtractionDeltas = try PineNativeProfileUInt64Buffer(
            capacity: capacities.accessibilityFirstExtractionDelta
        )
        cachedExtractionDeltas = try PineNativeProfileUInt64Buffer(
            capacity: capacities.accessibilityCachedExtractionDelta
        )
    }

    public convenience init(capacity: Int, measureDurationNs: UInt64) throws {
        let capacities = try PineNativeProfileBufferCapacities(all: capacity)
        try self.init(
            capacities: capacities,
            measureDurationNs: measureDurationNs
        )
    }

    public convenience init(
        configuration: PineNativeProfileConfiguration,
        profile: PineNativeProfileKind
    ) throws {
        guard let warmupDurationNs = configuration.warmupDurationNs,
              let measureDurationNs = configuration.measureDurationNs,
              let scrollSpeed = configuration.scrollSpeedLogicalPxPerSecond,
              let accessibilityCadenceNs = configuration.accessibilityCadenceNs,
              let rawCapacity = configuration.sampleCapacity else {
            throw PineNativeProfileContractError.invalidConfiguration(
                "recorder configuration must include every parsed field"
            )
        }
        let validated = try PineNativeProfileConfiguration.validated(
            profile: profile,
            warmupDurationNs: warmupDurationNs,
            measureDurationNs: measureDurationNs,
            scrollSpeedLogicalPxPerSecond: scrollSpeed,
            accessibilityCadenceNs: accessibilityCadenceNs
        )
        guard validated == configuration, let capacity = Int(exactly: rawCapacity) else {
            throw PineNativeProfileContractError.invalidConfiguration(
                "recorder configuration does not match validated values"
            )
        }
        try self.init(capacity: capacity, measureDurationNs: measureDurationNs)
    }

    @discardableResult
    public func transitionToWarmingUp() -> Bool {
        guard state == .waitingForLayout else { return false }
        state = .warmingUp
        return true
    }

    @discardableResult
    public func transitionToMeasuring() -> Bool {
        guard state == .warmingUp else { return false }
        state = .measuring
        return true
    }

    @discardableResult
    public func transitionToWriting() -> Bool {
        guard state == .measuring, activeAccessibilityReservation == nil else { return false }
        state = .writing
        return true
    }

    @discardableResult
    public func terminate(_ error: PineNativeProfileError) -> Bool {
        guard state != .terminal else { return false }
        activeAccessibilityReservation?.markCancelled()
        activeAccessibilityReservation = nil
        state = .terminal
        terminalError = error
        return true
    }

    @discardableResult
    public func finish() -> Bool {
        guard state == .writing else { return false }
        state = .terminal
        return true
    }

    @discardableResult
    public func appendIOSCallback(startOffsetNs: UInt64, scheduledPeriodNs: UInt64) -> Bool {
        guard canRecord(startOffsetNs: startOffsetNs) else { return false }
        guard callbackStarts.canAppend, scheduledPeriods.canAppend else {
            return overflow(.display)
        }
        callbackStarts.appendUnchecked(startOffsetNs)
        scheduledPeriods.appendUnchecked(scheduledPeriodNs)
        return true
    }

    @discardableResult
    public func appendAndroidCallback(
        startOffsetNs: UInt64,
        modeId: UInt64,
        refreshRateHz: Double
    ) -> Bool {
        guard canRecord(startOffsetNs: startOffsetNs), refreshRateHz.isFinite else { return false }
        guard callbackStarts.canAppend, modeIds.canAppend, modeRates.canAppend else {
            return overflow(.display)
        }
        callbackStarts.appendUnchecked(startOffsetNs)
        modeIds.appendUnchecked(modeId)
        modeRates.appendUnchecked(refreshRateHz)
        return true
    }

    @discardableResult
    public func appendCallbackInterval(_ intervalNs: UInt64) -> Bool {
        guard state == .measuring else { return false }
        guard callbackIntervals.append(intervalNs) else {
            return overflow(.display)
        }
        return true
    }

    @discardableResult
    public func appendWarmupCallbackInterval(_ intervalNs: UInt64) -> Bool {
        guard state == .warmingUp else { return false }
        guard warmupCallbackIntervals.append(intervalNs) else {
            return overflow(.display)
        }
        return true
    }

    @discardableResult
    public func appendDraw(startOffsetNs: UInt64, durationNs: UInt64) -> Bool {
        guard canRecord(startOffsetNs: startOffsetNs) else { return false }
        guard drawStarts.canAppend, drawDurations.canAppend else {
            return overflow(.draw)
        }
        drawStarts.appendUnchecked(startOffsetNs)
        drawDurations.appendUnchecked(durationNs)
        return true
    }

    @discardableResult
    public func appendVisibleLookup(startOffsetNs: UInt64, durationNs: UInt64) -> Bool {
        guard canRecord(startOffsetNs: startOffsetNs) else { return false }
        guard lookupStarts.canAppend, lookupDurations.canAppend else {
            return overflow(.lookup)
        }
        lookupStarts.appendUnchecked(startOffsetNs)
        lookupDurations.appendUnchecked(durationNs)
        return true
    }

    @discardableResult
    public func appendAccessibilityPair(
        startOffsetNs: UInt64,
        firstDurationNs: UInt64,
        cachedDurationNs: UInt64,
        itemCount: UInt64,
        firstExtractionDelta: UInt64,
        cachedExtractionDelta: UInt64
    ) -> Bool {
        guard canRecord(startOffsetNs: startOffsetNs) else { return false }
        guard let reservation = reserveAccessibilityPair() else { return false }
        return reservation.commit(
            startOffsetNs: startOffsetNs,
            firstDurationNs: firstDurationNs,
            cachedDurationNs: cachedDurationNs,
            itemCount: itemCount,
            firstExtractionDelta: firstExtractionDelta,
            cachedExtractionDelta: cachedExtractionDelta
        )
    }

    public func reserveAccessibilityPair() -> PineNativeProfileAccessibilityReservation? {
        guard state == .measuring, activeAccessibilityReservation == nil else { return nil }
        guard accessibilityStarts.canAppend,
              firstQueryDurations.canAppend,
              cachedQueryDurations.canAppend,
              accessibilityItemCounts.canAppend,
              firstExtractionDeltas.canAppend,
              cachedExtractionDeltas.canAppend else {
            _ = overflow(.accessibility)
            return nil
        }
        let reservation = PineNativeProfileAccessibilityReservation(recorder: self)
        activeAccessibilityReservation = reservation
        return reservation
    }

    fileprivate func consume(
        _ reservation: PineNativeProfileAccessibilityReservation,
        startOffsetNs: UInt64,
        firstDurationNs: UInt64,
        cachedDurationNs: UInt64,
        itemCount: UInt64,
        firstExtractionDelta: UInt64,
        cachedExtractionDelta: UInt64
    ) -> Bool {
        guard activeAccessibilityReservation === reservation else {
            return false
        }
        guard canRecord(startOffsetNs: startOffsetNs) else {
            activeAccessibilityReservation = nil
            reservation.markCancelled()
            return false
        }
        // Capacity was checked before either public query; no buffer can grow in between.
        accessibilityStarts.appendUnchecked(startOffsetNs)
        firstQueryDurations.appendUnchecked(firstDurationNs)
        cachedQueryDurations.appendUnchecked(cachedDurationNs)
        accessibilityItemCounts.appendUnchecked(itemCount)
        firstExtractionDeltas.appendUnchecked(firstExtractionDelta)
        cachedExtractionDeltas.appendUnchecked(cachedExtractionDelta)
        activeAccessibilityReservation = nil
        reservation.markConsumed()
        return true
    }

    fileprivate func cancel(_ reservation: PineNativeProfileAccessibilityReservation) -> Bool {
        guard activeAccessibilityReservation === reservation else { return false }
        activeAccessibilityReservation = nil
        reservation.markCancelled()
        return true
    }

    public var callbackStartOffsetNs: [UInt64] { callbackStarts.values() }
    public var callbackIntervalNs: [UInt64] { callbackIntervals.values() }
    public var warmupCallbackIntervalNs: [UInt64] { warmupCallbackIntervals.values() }
    public var scheduledPeriodNs: [UInt64] { scheduledPeriods.values() }
    public var displayModeId: [UInt64] { modeIds.values() }
    public var displayModeRefreshRateHz: [Double] { modeRates.values() }
    public var drawStartOffsetNs: [UInt64] { drawStarts.values() }
    public var drawDurationNs: [UInt64] { drawDurations.values() }
    public var visibleLookupStartOffsetNs: [UInt64] { lookupStarts.values() }
    public var visibleLookupDurationNs: [UInt64] { lookupDurations.values() }
    public var accessibilityPairCount: UInt64 { UInt64(accessibilityStarts.count) }
    public var accessibilityPairStartOffsetNs: [UInt64] { accessibilityStarts.values() }
    public var firstQueryDurationNs: [UInt64] { firstQueryDurations.values() }
    public var cachedQueryDurationNs: [UInt64] { cachedQueryDurations.values() }
    public var itemCount: [UInt64] { accessibilityItemCounts.values() }
    public var firstQueryExtractionDelta: [UInt64] { firstExtractionDeltas.values() }
    public var cachedQueryExtractionDelta: [UInt64] { cachedExtractionDeltas.values() }

    public var displaySummaryMs: PineNativeProfileSummaryMs? {
        guard displaySampleOverflowCount == 0 else { return nil }
        return try? PineNativeProfileStatistics.summaryMilliseconds(callbackIntervalNs)
    }

    public var drawSummaryMs: PineNativeProfileSummaryMs? {
        guard drawSampleOverflowCount == 0 else { return nil }
        return try? PineNativeProfileStatistics.summaryMilliseconds(drawDurationNs)
    }

    public var visibleLookupSummaryMs: PineNativeProfileSummaryMs? {
        guard visibleLookupSampleOverflowCount == 0 else { return nil }
        return try? PineNativeProfileStatistics.summaryMilliseconds(visibleLookupDurationNs)
    }

    public var firstAccessibilitySummaryMs: PineNativeProfileSummaryMs? {
        guard accessibilitySampleOverflowCount == 0 else { return nil }
        return try? PineNativeProfileStatistics.summaryMilliseconds(firstQueryDurationNs)
    }

    public var cachedAccessibilitySummaryMs: PineNativeProfileSummaryMs? {
        guard accessibilitySampleOverflowCount == 0 else { return nil }
        return try? PineNativeProfileStatistics.summaryMilliseconds(cachedQueryDurationNs)
    }

    private enum BufferOwner {
        case display
        case draw
        case lookup
        case accessibility
    }

    private func canRecord(startOffsetNs: UInt64) -> Bool {
        state == .measuring && startOffsetNs < measureDurationNs
    }

    @discardableResult
    private func overflow(_ owner: BufferOwner) -> Bool {
        guard state != .terminal else { return false }
        switch owner {
        case .display:
            displaySampleOverflowCount += 1
        case .draw:
            drawSampleOverflowCount += 1
        case .lookup:
            visibleLookupSampleOverflowCount += 1
        case .accessibility:
            accessibilitySampleOverflowCount += 1
        }
        _ = terminate(
            PineNativeProfileError(
                stage: .sampleOverflow,
                message: "fixed-capacity sample buffer overflowed"
            )
        )
        return false
    }
}

#if PINE_NATIVE_PROFILE
import Foundation

public final class PineNativeProfileWeakReference<Value: AnyObject> {
    public weak var value: Value?

    public init(_ value: Value) {
        self.value = value
    }

    @discardableResult
    public func withValue(_ body: (Value) -> Void) -> Bool {
        guard let value else { return false }
        body(value)
        return true
    }
}

public final class PineNativeProfileInvalidationToken {
    private var action: (() -> Void)?

    public init(_ action: @escaping () -> Void) {
        self.action = action
    }

    public func invalidate() {
        guard let action else { return }
        self.action = nil
        action()
    }

    deinit {
        invalidate()
    }
}

public struct PineNativeProfileScrollStep: Equatable {
    public var offset: Double
    public var direction: Double
    public var absoluteDistanceLogicalPx: Double
}

public struct PineNativeProfileScrollMotion {
    private var offset: Double
    private var direction: Double
    private let maximumOffset: Double
    private let speedLogicalPxPerSecond: Double
    private var timestampNs: UInt64

    public init(
        offset: Double,
        direction: Double,
        maximumOffset: Double,
        speedLogicalPxPerSecond: Double,
        timestampNs: UInt64
    ) {
        self.maximumOffset = max(maximumOffset, 0)
        self.offset = min(max(offset, 0), self.maximumOffset)
        self.direction = direction < 0 ? -1 : 1
        self.speedLogicalPxPerSecond = speedLogicalPxPerSecond
        self.timestampNs = timestampNs
    }

    public mutating func advance(to nowNs: UInt64) -> PineNativeProfileScrollStep {
        guard nowNs >= timestampNs, maximumOffset > 0 else {
            return PineNativeProfileScrollStep(
                offset: offset,
                direction: direction,
                absoluteDistanceLogicalPx: 0
            )
        }
        let elapsedNs = nowNs - timestampNs
        timestampNs = nowNs
        let distance = Double(elapsedNs) * speedLogicalPxPerSecond / 1_000_000_000
        let cycle = maximumOffset * 2
        let directedPhase = direction > 0 ? offset : cycle - offset
        let phase = (directedPhase + distance).truncatingRemainder(dividingBy: cycle)
        if phase < maximumOffset {
            offset = phase
            direction = 1
        } else {
            offset = cycle - phase
            direction = -1
        }
        return PineNativeProfileScrollStep(
            offset: offset,
            direction: direction,
            absoluteDistanceLogicalPx: distance
        )
    }
}

public enum PineNativeProfileFrameRequestPath {
    case preferredFrameRateRange
    case preferredFramesPerSecond
}

public enum PineNativeProfileFrameRequest {
    public static func metadata(
        for path: PineNativeProfileFrameRequestPath
    ) -> PineNativeProfileFrameRateRange {
        var range = PineNativeProfileFrameRateRange()
        switch path {
        case .preferredFrameRateRange:
            range.min = 80
            range.max = 120
            range.preferred = 120
        case .preferredFramesPerSecond:
            range.preferred = 120
        }
        return range
    }
}

#if canImport(UIKit)
import Darwin
import PineFFI
import UIKit

private final class PineNativeProfileDisplayLinkTargetProxy: NSObject {
    private let controller: PineNativeProfileWeakReference<PineNativeProfileController>

    init(controller: PineNativeProfileController) {
        self.controller = PineNativeProfileWeakReference(controller)
    }

    @objc func displayLinkDidFire(_ link: CADisplayLink) {
        controller.withValue { $0.displayLinkDidFire(link) }
    }
}

public enum PineNativeProfileClock {
    private static let timebase: mach_timebase_info_data_t = {
        var value = mach_timebase_info_data_t()
        mach_timebase_info(&value)
        return value
    }()

    public static func prepare() {
        _ = timebase
    }

    public static func nowNanoseconds() -> UInt64 {
        let ticks = mach_continuous_time()
        let converted = Double(ticks) * Double(timebase.numer) / Double(timebase.denom)
        return UInt64(converted.rounded())
    }
}

public protocol PineNativeProfileProbeSink: AnyObject {
    func profileDidMeasureDraw(startNs: UInt64, endNs: UInt64, error: Error?)
    func profileDidMeasureVisibleLookup(startNs: UInt64, endNs: UInt64)
}

public enum PineNativeProfileProbe {
    public static weak var sink: PineNativeProfileProbeSink?

    public static func recordDraw(startNs: UInt64, endNs: UInt64, error: Error?) {
        sink?.profileDidMeasureDraw(startNs: startNs, endNs: endNs, error: error)
    }

    public static func recordVisibleLookup(startNs: UInt64, endNs: UInt64) {
        sink?.profileDidMeasureVisibleLookup(startNs: startNs, endNs: endNs)
    }
}

public struct PineNativeProfileLaunchConfiguration {
    public static let resultFileName = "pine-profile-result.json"
    public static let markerRelativePath = "Documents/pine-profile-result.json"
    public static let defaultWarmupMilliseconds: UInt64 = 2_000
    public static let defaultMeasureMilliseconds: UInt64 = 10_000
    public static let accessibilityCadenceNs: UInt64 = 250_000_000
    public static let scrollSpeedLogicalPxPerSecond = 600.0

    public var profile: PineNativeProfileKind
    public var runId: String
    public var configuration: PineNativeProfileConfiguration
    public var outputFileName: String

    public static func isRequested(arguments: [String]) -> Bool {
        arguments.dropFirst().contains("--pine-profile")
    }

    public static func parse(arguments: [String]) throws -> Self {
        let accepted = Set([
            "--pine-profile",
            "--pine-profile-run-id",
            "--pine-profile-warmup-ms",
            "--pine-profile-measure-ms",
            "--pine-profile-output",
        ])
        var values: [String: String] = [:]
        var index = 1
        while index < arguments.count {
            let key = arguments[index]
            guard accepted.contains(key) else {
                throw PineNativeProfileContractError.invalidConfiguration(
                    "unknown profile launch argument: \(key)"
                )
            }
            guard values[key] == nil else {
                throw PineNativeProfileContractError.invalidConfiguration(
                    "duplicate profile launch argument: \(key)"
                )
            }
            guard index + 1 < arguments.count else {
                throw PineNativeProfileContractError.invalidConfiguration(
                    "missing value for profile launch argument: \(key)"
                )
            }
            values[key] = arguments[index + 1]
            index += 2
        }

        guard let profileValue = values["--pine-profile"],
              let profile = PineNativeProfileKind(rawValue: profileValue) else {
            throw PineNativeProfileContractError.invalidConfiguration(
                "--pine-profile must be scroll or accessibility"
            )
        }
        guard let runId = values["--pine-profile-run-id"],
              isCanonicalRunId(runId) else {
            throw PineNativeProfileContractError.invalidConfiguration(
                "--pine-profile-run-id must be a lowercase UUID"
            )
        }
        let output = values["--pine-profile-output"] ?? resultFileName
        guard output == resultFileName else {
            throw PineNativeProfileContractError.invalidConfiguration(
                "--pine-profile-output must be \(resultFileName)"
            )
        }
        let warmupMs = try parseMilliseconds(
            values["--pine-profile-warmup-ms"],
            defaultValue: defaultWarmupMilliseconds,
            name: "--pine-profile-warmup-ms"
        )
        let measureMs = try parseMilliseconds(
            values["--pine-profile-measure-ms"],
            defaultValue: defaultMeasureMilliseconds,
            name: "--pine-profile-measure-ms"
        )
        let configuration = try PineNativeProfileConfiguration.validated(
            profile: profile,
            warmupDurationNs: try millisecondsToNanoseconds(warmupMs),
            measureDurationNs: try millisecondsToNanoseconds(measureMs),
            scrollSpeedLogicalPxPerSecond: scrollSpeedLogicalPxPerSecond,
            accessibilityCadenceNs: accessibilityCadenceNs
        )
        return Self(
            profile: profile,
            runId: runId,
            configuration: configuration,
            outputFileName: output
        )
    }

    private static func parseMilliseconds(
        _ value: String?,
        defaultValue: UInt64,
        name: String
    ) throws -> UInt64 {
        guard let value else { return defaultValue }
        guard !value.isEmpty, value.allSatisfy(\.isNumber),
              let parsed = UInt64(value), parsed > 0 else {
            throw PineNativeProfileContractError.invalidConfiguration(
                "\(name) must be a positive integer"
            )
        }
        return parsed
    }

    private static func millisecondsToNanoseconds(_ value: UInt64) throws -> UInt64 {
        let converted = value.multipliedReportingOverflow(by: 1_000_000)
        guard !converted.overflow else {
            throw PineNativeProfileContractError.invalidConfiguration(
                "profile duration overflowed"
            )
        }
        return converted.partialValue
    }

    private static func isCanonicalRunId(_ value: String) -> Bool {
        guard value == value.lowercased(), let uuid = UUID(uuidString: value) else {
            return false
        }
        return uuid.uuidString.lowercased() == value
    }
}

public enum PineNativeProfileBootstrap {
    public static func deleteFixedResult() {
        try? FileManager.default.removeItem(at: resultURL())
    }

    public static func resultURL() -> URL {
        FileManager.default.urls(for: .documentDirectory, in: .userDomainMask)[0]
            .appendingPathComponent(PineNativeProfileLaunchConfiguration.resultFileName)
    }

    public static func reportLaunchFailure(arguments: [String], error: Error) {
        let rawRunId = value(after: "--pine-profile-run-id", arguments: arguments)
        let runId = rawRunId.flatMap { UUID(uuidString: $0)?.uuidString.lowercased() }
            ?? UUID().uuidString.lowercased()
        let rawProfile = value(after: "--pine-profile", arguments: arguments)
        let profile = rawProfile.flatMap(PineNativeProfileKind.init(rawValue:))
        do {
            let metadata = try metadata()
            let context = PineNativeProfileFailureContext(
                runId: runId,
                platform: metadata.platform,
                build: metadata.build,
                profile: profile
            )
            let result = try PineNativeProfileFailedResultFactory.make(
                stage: .launchConfiguration,
                message: String(describing: error),
                context: context
            )
            emit(result)
        } catch {
            let marker = PineNativeProfileMarker.line(
                runId: runId,
                profile: profile,
                status: .failed,
                errorStage: .launchConfiguration,
                relativePath: nil
            )
            fputs("\(marker)\n", stderr)
            fflush(stderr)
        }
    }

    public static func metadata(bundle: Bundle = .main) throws -> (
        platform: PineNativeProfilePlatform,
        build: PineNativeProfileBuild,
        fixture: PineNativeProfileFixture
    ) {
        let revision = try requiredString("PineGitRevision", bundle: bundle)
        let treeState = try requiredString("PineGitTreeState", bundle: bundle)
        let fixtureDigest = try requiredString("PineFixtureSHA256", bundle: bundle)
        let harness = try requiredString("PineProfileHarnessVersion", bundle: bundle)
        let configuration = try requiredString("PineBuildConfiguration", bundle: bundle)
        guard revision.count == 40,
              revision.allSatisfy({ $0.isHexDigit && !$0.isUppercase }),
              treeState == "clean" || treeState == "dirty",
              fixtureDigest == "f195f468e11d59d06d2714374cfd4dacc8323d7e585c77f5a60015f69b1352d4",
              harness == "1",
              configuration == "Profile" else {
            throw PineNativeProfileContractError.invalidConfiguration(
                "profile build metadata is invalid"
            )
        }
        let abi = pine_ffi_abi_version()
        guard abi == UInt32(PINE_FFI_ABI_VERSION), abi == 11 else {
            throw PineNativeProfileContractError.invalidConfiguration(
                "loaded FFI ABI does not match version 8"
            )
        }

        var platform = PineNativeProfilePlatform()
        platform.osVersion = UIDevice.current.systemVersion
        platform.deviceModel = UIDevice.current.model
#if targetEnvironment(simulator)
        platform.isSimulatorOrEmulator = true
#else
        platform.isSimulatorOrEmulator = false
#endif

        var build = PineNativeProfileBuild()
        build.gitRevision = revision
        build.gitTreeState = treeState
        build.appVersion = bundle.object(forInfoDictionaryKey: "CFBundleShortVersionString") as? String ?? "1.0"
        build.buildConfiguration = configuration
        build.ffiAbiVersion = UInt64(abi)
        build.profileHarnessVersion = 1

        var fixture = PineNativeProfileFixture()
        fixture.name = "long-xhtml-horizontal"
        fixture.repetitions = 64
        fixture.utf8Sha256 = fixtureDigest
        return (platform, build, fixture)
    }

    public static func emit(_ result: PineNativeProfileResult) {
        do {
            let marker = try PineNativeProfileResultWriter.write(
                result,
                to: resultURL(),
                markerRelativePath: PineNativeProfileLaunchConfiguration.markerRelativePath
            )
            print(marker)
            fflush(stdout)
        } catch let error as PineNativeProfileResultWriteError {
            let marker = PineNativeProfileResultWriter.failureMarker(for: result, error: error)
            fputs("Pine profile output failed: \(error)\n\(marker)\n", stderr)
            fflush(stderr)
        } catch {
            let marker = PineNativeProfileMarker.line(
                runId: result.runId,
                profile: result.profile,
                status: .failed,
                errorStage: .outputWrite,
                relativePath: nil
            )
            fputs("Pine profile output failed unexpectedly: \(error)\n\(marker)\n", stderr)
            fflush(stderr)
        }
    }

    private static func requiredString(_ key: String, bundle: Bundle) throws -> String {
        guard let value = bundle.object(forInfoDictionaryKey: key) as? String,
              !value.isEmpty, !value.contains("$(") else {
            throw PineNativeProfileContractError.invalidConfiguration(
                "missing profile build metadata: \(key)"
            )
        }
        return value
    }

    private static func value(after key: String, arguments: [String]) -> String? {
        guard let index = arguments.firstIndex(of: key), index + 1 < arguments.count else {
            return nil
        }
        return arguments[index + 1]
    }
}

public final class PineNativeProfileController: NSObject, PineNativeProfileProbeSink {
    private struct CounterSnapshot {
        var relayout: UInt64
        var shaper: UInt64
        var bufferResize: UInt64
        var verticalBuild: UInt64
        var imageDraw: UInt64
        var accessibilityExtraction: UInt64
    }

    private let launch: PineNativeProfileLaunchConfiguration
    private let scrollViewReference: PineNativeProfileWeakReference<PineNativeScrollView>
    private let recorder: PineNativeProfileRecorder
    private let metadata: (
        platform: PineNativeProfilePlatform,
        build: PineNativeProfileBuild,
        fixture: PineNativeProfileFixture
    )
    private var displayLink: CADisplayLink?
    private var displayLinkTargetProxy: PineNativeProfileDisplayLinkTargetProxy?
    private var displayLinkInvalidationToken: PineNativeProfileInvalidationToken?
    private var lifecycleObservers: [NSObjectProtocol] = []
    private var waitingDeadlineNs: UInt64 = 0
    private var warmupStartNs: UInt64?
    private var measurementStartNs: UInt64?
    private var previousWarmupCallbackNs: UInt64?
    private var previousMeasurementCallbackNs: UInt64?
    private var nextAccessibilityQueryNs: UInt64 = 0
    private var beforeWarmupFootprint: UInt64?
    private var afterMeasurementFootprint: UInt64?
    private var measurementCounters: CounterSnapshot?
    private var finalCounters: CounterSnapshot?
    private var startOffset: Double = 0
    private var endOffset: Double = 0
    private var absoluteDistance: Double = 0
    private var previousOffset: Double = 0
    private var scrollMotion: PineNativeProfileScrollMotion?
    private var requestedFrameRateRangeHz = PineNativeProfileFrameRateRange()
    private var isFinishing = false

    public init(
        launch: PineNativeProfileLaunchConfiguration,
        scrollView: PineNativeScrollView
    ) throws {
        self.launch = launch
        scrollViewReference = PineNativeProfileWeakReference(scrollView)
        recorder = try PineNativeProfileRecorder(
            configuration: launch.configuration,
            profile: launch.profile
        )
        metadata = try PineNativeProfileBootstrap.metadata()
        super.init()
    }

    deinit {
        teardown()
    }

    public func start() {
        guard displayLink == nil, recorder.state == .waitingForLayout else { return }
        PineNativeProfileClock.prepare()
        PineNativeProfileProbe.sink = self
        waitingDeadlineNs = PineNativeProfileClock.nowNanoseconds() + 5_000_000_000
        installLifecycleObservers()
        let targetProxy = PineNativeProfileDisplayLinkTargetProxy(controller: self)
        let link = CADisplayLink(
            target: targetProxy,
            selector: #selector(PineNativeProfileDisplayLinkTargetProxy.displayLinkDidFire(_:))
        )
        if #available(iOS 15.0, *) {
            requestedFrameRateRangeHz = PineNativeProfileFrameRequest.metadata(
                for: .preferredFrameRateRange
            )
            link.preferredFrameRateRange = CAFrameRateRange(
                minimum: 80,
                maximum: 120,
                preferred: 120
            )
        } else {
            requestedFrameRateRangeHz = PineNativeProfileFrameRequest.metadata(
                for: .preferredFramesPerSecond
            )
            link.preferredFramesPerSecond = 120
        }
        link.add(to: .main, forMode: .common)
        displayLinkTargetProxy = targetProxy
        displayLinkInvalidationToken = PineNativeProfileInvalidationToken {
            link.invalidate()
        }
        displayLink = link
    }

    public func failLayout(_ error: Error) {
        finishWithError(stage: .layout, message: String(describing: error))
    }

    fileprivate func displayLinkDidFire(_ link: CADisplayLink) {
        let callbackEntryNs = PineNativeProfileClock.nowNanoseconds()
        guard scrollViewReference.value != nil else {
            finishWithError(
                stage: .lifecycleInterrupted,
                message: "profile view was released during measurement"
            )
            return
        }
        switch recorder.state {
        case .waitingForLayout:
            guard layoutIsReady else {
                if callbackEntryNs >= waitingDeadlineNs {
                    finishWithError(
                        stage: .layout,
                        message: "layout did not produce a positive viewport and scroll range"
                    )
                }
                return
            }
            beginWarmup(at: callbackEntryNs)
            advanceScroll(at: callbackEntryNs)
        case .warmingUp:
            recordWarmupCallback(at: callbackEntryNs)
            guard let warmupStartNs,
                  let warmupDurationNs = launch.configuration.warmupDurationNs else { return }
            advanceScroll(at: callbackEntryNs)
            if callbackEntryNs - warmupStartNs >= warmupDurationNs {
                beginMeasurement(at: callbackEntryNs)
            }
        case .measuring:
            guard let measurementStartNs,
                  let measureDurationNs = launch.configuration.measureDurationNs else { return }
            let elapsedNs = callbackEntryNs - measurementStartNs
            if elapsedNs >= measureDurationNs {
                completeMeasurement()
                return
            }
            let scheduledPeriodNs = max(
                UInt64(((link.targetTimestamp - link.timestamp) * 1_000_000_000).rounded()),
                1
            )
            if !recorder.appendIOSCallback(
                startOffsetNs: elapsedNs,
                scheduledPeriodNs: scheduledPeriodNs
            ) {
                handleRecorderTermination()
                return
            }
            if let previousMeasurementCallbackNs,
               !recorder.appendCallbackInterval(callbackEntryNs - previousMeasurementCallbackNs) {
                handleRecorderTermination()
                return
            }
            previousMeasurementCallbackNs = callbackEntryNs
            advanceScroll(at: callbackEntryNs)
            if launch.profile == .accessibility, elapsedNs >= nextAccessibilityQueryNs {
                measureAccessibilityPair()
                nextAccessibilityQueryNs += PineNativeProfileLaunchConfiguration.accessibilityCadenceNs
            }
        case .writing, .terminal:
            break
        }
    }

    public func profileDidMeasureDraw(startNs: UInt64, endNs: UInt64, error: Error?) {
        if let error {
            finishWithError(stage: .draw, message: String(describing: error))
            return
        }
        guard let measurementStartNs, endNs >= startNs, startNs >= measurementStartNs else {
            return
        }
        if !recorder.appendDraw(
            startOffsetNs: startNs - measurementStartNs,
            durationNs: endNs - startNs
        ) {
            handleRecorderTermination()
        }
    }

    public func profileDidMeasureVisibleLookup(startNs: UInt64, endNs: UInt64) {
        guard let measurementStartNs, endNs >= startNs, startNs >= measurementStartNs else {
            return
        }
        if !recorder.appendVisibleLookup(
            startOffsetNs: startNs - measurementStartNs,
            durationNs: endNs - startNs
        ) {
            handleRecorderTermination()
        }
    }

    private var layoutIsReady: Bool {
        guard let scrollView = scrollViewReference.value else { return false }
        let viewport = scrollView.bounds.size
        return viewport.width > 0
            && viewport.height > 0
            && scrollView.contentSize.height > viewport.height
            && scrollView.textView.contentHeight > viewport.height
    }

    private func beginWarmup(at nowNs: UInt64) {
        guard let scrollView = scrollViewReference.value else {
            finishWithError(
                stage: .lifecycleInterrupted,
                message: "profile view was released before warm-up"
            )
            return
        }
        guard recorder.transitionToWarmingUp() else { return }
        warmupStartNs = nowNs
        previousWarmupCallbackNs = nowNs
        beforeWarmupFootprint = PineNativeProfileIOSEnvironment.currentPhysicalFootprintBytes()
        startOffset = Double(scrollView.contentOffset.y)
        endOffset = startOffset
        previousOffset = startOffset
        let maximumOffset = max(Double(scrollView.contentSize.height - scrollView.bounds.height), 0)
        scrollMotion = PineNativeProfileScrollMotion(
            offset: startOffset,
            direction: 1,
            maximumOffset: maximumOffset,
            speedLogicalPxPerSecond: PineNativeProfileLaunchConfiguration.scrollSpeedLogicalPxPerSecond,
            timestampNs: nowNs
        )
    }

    private func recordWarmupCallback(at nowNs: UInt64) {
        if let previousWarmupCallbackNs {
            guard recorder.appendWarmupCallbackInterval(nowNs - previousWarmupCallbackNs) else {
                finishWithError(stage: .sampleOverflow, message: "warm-up callback buffer overflowed")
                return
            }
        }
        previousWarmupCallbackNs = nowNs
    }

    private func beginMeasurement(at nowNs: UInt64) {
        guard let scrollView = scrollViewReference.value else {
            finishWithError(
                stage: .lifecycleInterrupted,
                message: "profile view was released before measurement"
            )
            return
        }
        guard recorder.transitionToMeasuring() else { return }
        measurementStartNs = nowNs
        previousMeasurementCallbackNs = nil
        nextAccessibilityQueryNs = 0
        measurementCounters = counterSnapshot()
        startOffset = Double(scrollView.contentOffset.y)
        endOffset = startOffset
        previousOffset = startOffset
        absoluteDistance = 0
    }

    private func advanceScroll(at nowNs: UInt64) {
        guard let scrollView = scrollViewReference.value else {
            finishWithError(
                stage: .lifecycleInterrupted,
                message: "profile view was released while scrolling"
            )
            return
        }
        guard var motion = scrollMotion else { return }
        let step = motion.advance(to: nowNs)
        scrollMotion = motion
        if recorder.state == .measuring {
            absoluteDistance += step.absoluteDistanceLogicalPx
            previousOffset = step.offset
            endOffset = step.offset
        }
        scrollView.setContentOffset(CGPoint(x: 0, y: step.offset), animated: false)
        scrollView.textView.setNeedsDisplay()
    }

    private func measureAccessibilityPair() {
        guard let measurementStartNs else { return }
        guard let scrollView = scrollViewReference.value else {
            finishWithError(
                stage: .lifecycleInterrupted,
                message: "profile view was released before accessibility query"
            )
            return
        }
        guard let reservation = recorder.reserveAccessibilityPair() else {
            handleRecorderTermination()
            return
        }
        let textView = scrollView.textView
        let extractionBefore = textView.profileAccessibilityExtractionAttemptCountSnapshot
        let priorGeneration = textView.profilePrepareAccessibilityExtraction()

        let firstStartNs = PineNativeProfileClock.nowNanoseconds()
        let itemCount = textView.accessibilityElementCount()
        let firstEndNs = PineNativeProfileClock.nowNanoseconds()
        let extractionAfterFirst = textView.profileAccessibilityExtractionAttemptCountSnapshot
        guard let outcome = textView.profileConsumeAccessibilityExtraction(newerThan: priorGeneration) else {
            _ = reservation.cancel()
            finishWithError(
                stage: .accessibilityQuery,
                message: "accessibility extraction outcome was absent or stale"
            )
            return
        }
        if case let .failure(message) = outcome.outcome {
            _ = reservation.cancel()
            finishWithError(stage: .accessibilityQuery, message: message)
            return
        }

        let cachedStartNs = PineNativeProfileClock.nowNanoseconds()
        let cachedItemCount = textView.accessibilityElementCount()
        let cachedEndNs = PineNativeProfileClock.nowNanoseconds()
        let extractionAfterCached = textView.profileAccessibilityExtractionAttemptCountSnapshot
        guard itemCount == cachedItemCount,
              reservation.commit(
                  startOffsetNs: firstStartNs - measurementStartNs,
                  firstDurationNs: firstEndNs - firstStartNs,
                  cachedDurationNs: cachedEndNs - cachedStartNs,
                  itemCount: UInt64(itemCount),
                  firstExtractionDelta: extractionAfterFirst - extractionBefore,
                  cachedExtractionDelta: extractionAfterCached - extractionAfterFirst
              ) else {
            _ = reservation.cancel()
            if recorder.state == .terminal {
                handleRecorderTermination()
            } else {
                finishWithError(
                    stage: .accessibilityQuery,
                    message: "accessibility query pair could not be committed atomically"
                )
            }
            return
        }
    }

    private func completeMeasurement() {
        guard !isFinishing else { return }
        afterMeasurementFootprint = PineNativeProfileIOSEnvironment.currentPhysicalFootprintBytes()
        finalCounters = counterSnapshot()
        guard recorder.transitionToWriting() else {
            handleRecorderTermination()
            return
        }
        scheduleResultWrite(error: nil)
    }

    private func handleRecorderTermination() {
        guard recorder.state == .terminal, let error = recorder.terminalError else { return }
        scheduleResultWrite(error: error)
    }

    private func finishWithError(stage: PineNativeProfileFailureStage, message: String) {
        guard !isFinishing else { return }
        let error = PineNativeProfileError(stage: stage, message: message)
        _ = recorder.terminate(error)
        finalCounters = counterSnapshot()
        afterMeasurementFootprint = PineNativeProfileIOSEnvironment.currentPhysicalFootprintBytes()
        scheduleResultWrite(error: error)
    }

    private func scheduleResultWrite(error: PineNativeProfileError?) {
        guard !isFinishing else { return }
        isFinishing = true
        teardown()
        DispatchQueue.main.async { [self] in
            do {
                var result = try makeResult(error: error)
                if error == nil {
                    result.invariants = try result.computedInvariants()
                    let falseNames = falseInvariantNames(result.invariants)
                    if falseNames.isEmpty {
                        result.status = .passed
                        result.error = nil
                    } else {
                        result.status = .failed
                        result.error = PineNativeProfileError(
                            stage: .workloadIntegrity,
                            message: falseNames.joined(separator: ",")
                        )
                    }
                }
                if recorder.state == .writing {
                    _ = recorder.finish()
                }
                PineNativeProfileBootstrap.emit(result)
            } catch {
                let marker = PineNativeProfileMarker.line(
                    runId: launch.runId,
                    profile: launch.profile,
                    status: .failed,
                    errorStage: .workloadIntegrity,
                    relativePath: nil
                )
                fputs("Pine profile result validation failed: \(error)\n\(marker)\n", stderr)
                fflush(stderr)
            }
        }
    }

    private func makeResult(error: PineNativeProfileError?) throws -> PineNativeProfileResult {
        var result = PineNativeProfileResult()
        result.runId = launch.runId
        result.status = error == nil ? .passed : .failed
        result.error = error
        result.platform = metadata.platform
        result.profile = launch.profile
        result.fixture = metadata.fixture
        result.build = metadata.build
        result.configuration = launch.configuration
        result.environment = PineNativeProfileIOSEnvironment.metadata()

        let callbackStarts = recorder.callbackStartOffsetNs
        let callbackIntervals = recorder.callbackIntervalNs
        let scheduledPeriods = recorder.scheduledPeriodNs
        let cadence = try PineNativeProfileStatistics.iosCadence(
            callbackIntervalNs: callbackIntervals,
            scheduledPeriodNs: scheduledPeriods
        )
        let warmupSummary = try PineNativeProfileStatistics.summaryMilliseconds(
            recorder.warmupCallbackIntervalNs
        )
        let warmupEffectiveRate = warmupSummary.flatMap { summary -> Double? in
            guard summary.p50 > 0 else { return nil }
            return 1_000 / summary.p50
        }
        result.display.maximumRefreshRateHz = Double(UIScreen.main.maximumFramesPerSecond)
        result.display.activeDisplayModeRefreshRateHz = nil
        result.display.observedEffectiveRefreshRateHz = warmupEffectiveRate
        result.display.requestedFrameRateRangeHz = requestedFrameRateRangeHz
        result.display.cadenceSource = "target_timestamp"
        result.display.nominalPeriodNs = cadence.nominalPeriodNs
        result.display.callbackStartOffsetNs = callbackStarts
        result.display.callbackIntervalNs = callbackIntervals
        result.display.scheduledPeriodNs = scheduledPeriods
        result.display.displayModeId = []
        result.display.displayModeRefreshRateHz = []
        result.display.displayModeChangeCount = 0
        result.display.sampleOverflowCount = recorder.displaySampleOverflowCount
        result.display.summaryMs = recorder.displaySummaryMs
        result.display.estimatedMissedPeriods = cadence.estimatedMissedPeriods
        result.display.missedEstimateUnavailableReason = cadence.unavailableReason

        if let scrollView = scrollViewReference.value {
            result.scroll.viewportWidthLogicalPx = Double(scrollView.bounds.width)
            result.scroll.viewportHeightLogicalPx = Double(scrollView.bounds.height)
            result.scroll.contentHeightLogicalPx = Double(scrollView.contentSize.height)
        }
        result.scroll.startOffsetLogicalPx = startOffset
        result.scroll.endOffsetLogicalPx = endOffset
        result.scroll.absoluteDistanceLogicalPx = absoluteDistance
        result.scroll.drawStartOffsetNs = recorder.drawStartOffsetNs
        result.scroll.drawDurationNs = recorder.drawDurationNs
        result.scroll.drawSampleOverflowCount = recorder.drawSampleOverflowCount
        result.scroll.drawSummaryMs = recorder.drawSummaryMs
        result.scroll.visibleLookupStartOffsetNs = recorder.visibleLookupStartOffsetNs
        result.scroll.visibleLookupDurationNs = recorder.visibleLookupDurationNs
        result.scroll.visibleLookupSampleOverflowCount = recorder.visibleLookupSampleOverflowCount
        result.scroll.visibleLookupSummaryMs = recorder.visibleLookupSummaryMs
        if let measureDurationNs = launch.configuration.measureDurationNs {
            result.scroll.drawCountByQuarter = try PineNativeProfileQuarterCounter.counts(
                startOffsetNs: result.scroll.drawStartOffsetNs,
                measureDurationNs: measureDurationNs
            )
        }

        result.accessibility.queryPairCount = recorder.accessibilityPairCount
        result.accessibility.queryPairStartOffsetNs = recorder.accessibilityPairStartOffsetNs
        result.accessibility.firstQueryDurationNs = recorder.firstQueryDurationNs
        result.accessibility.cachedQueryDurationNs = recorder.cachedQueryDurationNs
        result.accessibility.itemCount = recorder.itemCount
        result.accessibility.firstQueryExtractionDelta = recorder.firstQueryExtractionDelta
        result.accessibility.cachedQueryExtractionDelta = recorder.cachedQueryExtractionDelta
        result.accessibility.sampleOverflowCount = recorder.accessibilitySampleOverflowCount
        result.accessibility.firstQuerySummaryMs = recorder.firstAccessibilitySummaryMs
        result.accessibility.cachedQuerySummaryMs = recorder.cachedAccessibilitySummaryMs

        if let before = measurementCounters, let after = finalCounters {
            result.counters.coreRelayoutAttemptDelta = after.relayout - before.relayout
            result.counters.hostShaperInvocationDelta = after.shaper - before.shaper
            result.counters.visibleBufferResizeDelta = after.bufferResize - before.bufferResize
            result.counters.verticalLayoutBuildDelta = after.verticalBuild - before.verticalBuild
            result.counters.imageDrawCount = after.imageDraw - before.imageDraw
            result.accessibility.extractionAttemptDelta = after.accessibilityExtraction
                - before.accessibilityExtraction
        }
        result.footprint = PineNativeProfileIOSEnvironment.footprint(
            beforeWarmupBytes: beforeWarmupFootprint,
            afterMeasurementBytes: afterMeasurementFootprint
        )

        result.baselineEligibility.physicalDevice = !metadata.platform.isSimulatorOrEmulator
        result.baselineEligibility.lowPowerModeDisabled = result.environment.lowPowerMode.map { !$0 }
        result.baselineEligibility.cleanGitTree = metadata.build.gitTreeState == "clean"
        result.baselineEligibility.displayModeStable = true
        let fastPeriods = scheduledPeriods.filter {
            $0 > 0 && $0 <= 1_000_000_000 / 115
        }.count
        result.baselineEligibility.requestedOrScheduledCadenceAtLeast115Hz = !scheduledPeriods.isEmpty
            && fastPeriods * 100 >= scheduledPeriods.count * 95
        let eligibility = result.baselineEligibility
        result.baselineEligibility.eligibleFor120HzBaseline = [
            eligibility.physicalDevice,
            eligibility.lowPowerModeDisabled,
            eligibility.cleanGitTree,
            eligibility.displayModeStable,
            eligibility.requestedOrScheduledCadenceAtLeast115Hz,
        ].allSatisfy { $0 == true }
        result.measurementNotes = [
            "callback intervals are not panel presentation timestamps",
            "probe overhead is not subtracted",
        ]
        if error == nil {
            result.invariants = try result.computedInvariants()
        }
        return result
    }

    private func counterSnapshot() -> CounterSnapshot? {
        guard let scrollView = scrollViewReference.value else { return nil }
        let textView = scrollView.textView
        return CounterSnapshot(
            relayout: textView.profileCoreRelayoutAttemptCount,
            shaper: textView.profileHostShaperInvocationCount,
            bufferResize: textView.profileVisibleBufferResizeCount,
            verticalBuild: textView.profileVerticalLayoutBuildCountSnapshot,
            imageDraw: textView.profileImageDrawCountSnapshot,
            accessibilityExtraction: textView.profileAccessibilityExtractionAttemptCountSnapshot
        )
    }

    private func falseInvariantNames(_ invariants: PineNativeProfileInvariants) -> [String] {
        [
            ("noCoreRelayoutDuringMeasurement", invariants.noCoreRelayoutDuringMeasurement),
            ("noHostShapingDuringMeasurement", invariants.noHostShapingDuringMeasurement),
            ("noAccessibilityExtractionInScrollProfile", invariants.noAccessibilityExtractionInScrollProfile),
            ("noVisibleBufferGrowthAfterWarmup", invariants.noVisibleBufferGrowthAfterWarmup),
            ("displayAndDrawSamplesPresent", invariants.displayAndDrawSamplesPresent),
            ("drawPresentInEveryQuarter", invariants.drawPresentInEveryQuarter),
            ("drawToCallbackRatioAtLeastHalf", invariants.drawToCallbackRatioAtLeastHalf),
            ("scrollDistancePositive", invariants.scrollDistancePositive),
            ("accessibilityPairsPresentInEveryQuarter", invariants.accessibilityPairsPresentInEveryQuarter),
            ("firstQueriesExtractOneNonEmptyTree", invariants.firstQueriesExtractOneNonEmptyTree),
            ("cachedQueriesReuseExtraction", invariants.cachedQueriesReuseExtraction),
        ].compactMap { name, value in value == false ? name : nil }
    }

    private func installLifecycleObservers() {
        let center = NotificationCenter.default
        for name in [UIApplication.willResignActiveNotification, UIApplication.didEnterBackgroundNotification] {
            lifecycleObservers.append(center.addObserver(
                forName: name,
                object: nil,
                queue: .main
            ) { [weak self] _ in
                self?.finishWithError(
                    stage: .lifecycleInterrupted,
                    message: "application lifecycle interrupted measurement"
                )
            })
        }
    }

    private func teardown() {
        displayLinkInvalidationToken?.invalidate()
        displayLinkInvalidationToken = nil
        displayLink = nil
        displayLinkTargetProxy = nil
        if PineNativeProfileProbe.sink === self {
            PineNativeProfileProbe.sink = nil
        }
        let center = NotificationCenter.default
        lifecycleObservers.forEach(center.removeObserver)
        lifecycleObservers.removeAll()
    }
}
#endif
#endif

#if PINE_NATIVE_PROFILE
import Foundation

#if canImport(UIKit)
import Darwin
import UIKit

public enum PineNativeProfileIOSEnvironment {
    public static func metadata(processInfo: ProcessInfo = .processInfo) -> PineNativeProfileEnvironment {
        var environment = PineNativeProfileEnvironment()
        environment.thermalState = thermalStateName(processInfo.thermalState)
        environment.lowPowerMode = processInfo.isLowPowerModeEnabled
        environment.powerSource = "unknown"
        return environment
    }

    public static func currentPhysicalFootprintBytes() -> UInt64? {
        var info = task_vm_info_data_t()
        var count = mach_msg_type_number_t(
            MemoryLayout<task_vm_info_data_t>.size / MemoryLayout<natural_t>.size
        )
        let result = withUnsafeMutablePointer(to: &info) { pointer in
            pointer.withMemoryRebound(to: integer_t.self, capacity: Int(count)) { rebound in
                task_info(
                    mach_task_self_,
                    task_flavor_t(TASK_VM_INFO),
                    rebound,
                    &count
                )
            }
        }
        guard result == KERN_SUCCESS else { return nil }
        return UInt64(info.phys_footprint)
    }

    public static func footprint(
        beforeWarmupBytes: UInt64?,
        afterMeasurementBytes: UInt64?
    ) -> PineNativeProfileFootprint {
        PineNativeProfileFootprintBuilder.ios(
            beforeWarmupBytes: beforeWarmupBytes,
            afterMeasurementBytes: afterMeasurementBytes
        )
    }

    private static func thermalStateName(_ state: ProcessInfo.ThermalState) -> String {
        switch state {
        case .nominal:
            return "nominal"
        case .fair:
            return "fair"
        case .serious:
            return "serious"
        case .critical:
            return "critical"
        @unknown default:
            return "unknown"
        }
    }
}
#endif

public enum PineNativeProfileFootprintBuilder {
    public static func ios(
        beforeWarmupBytes: UInt64?,
        afterMeasurementBytes: UInt64?
    ) -> PineNativeProfileFootprint {
        var footprint = PineNativeProfileFootprint()
        guard let beforeWarmupBytes, let afterMeasurementBytes,
              beforeWarmupBytes <= UInt64(Int64.max),
              afterMeasurementBytes <= UInt64(Int64.max) else {
            footprint.metric = "unavailable"
            return footprint
        }
        footprint.metric = "phys_footprint"
        footprint.beforeWarmupBytes = beforeWarmupBytes
        footprint.afterMeasurementBytes = afterMeasurementBytes
        footprint.deltaBytes = Int64(afterMeasurementBytes) - Int64(beforeWarmupBytes)
        return footprint
    }
}

public struct PineNativeProfileFailureContext {
    public var runId: String
    public var platform: PineNativeProfilePlatform
    public var build: PineNativeProfileBuild
    public var profile: PineNativeProfileKind?
    public var fixture: PineNativeProfileFixture
    public var configuration: PineNativeProfileConfiguration
    public var measurementNotes: [String]

    public init(
        runId: String,
        platform: PineNativeProfilePlatform,
        build: PineNativeProfileBuild,
        profile: PineNativeProfileKind? = nil,
        fixture: PineNativeProfileFixture = PineNativeProfileFixture(),
        configuration: PineNativeProfileConfiguration = PineNativeProfileConfiguration(),
        measurementNotes: [String] = [
            "callback intervals are not panel presentation timestamps",
            "probe overhead is not subtracted",
        ]
    ) {
        self.runId = runId
        self.platform = platform
        self.build = build
        self.profile = profile
        self.fixture = fixture
        self.configuration = configuration
        self.measurementNotes = measurementNotes
    }
}

public enum PineNativeProfileEarlyFailureStage: CaseIterable, Equatable {
    case launchConfiguration
    case layout

    public var failureStage: PineNativeProfileFailureStage {
        switch self {
        case .launchConfiguration:
            return .launchConfiguration
        case .layout:
            return .layout
        }
    }
}

public enum PineNativeProfileFailedResultFactory {
    public static func make(
        stage: PineNativeProfileFailureStage,
        message: String,
        preserving partialResult: PineNativeProfileResult
    ) throws -> PineNativeProfileResult {
        var result = partialResult
        result.status = .failed
        result.error = PineNativeProfileError(stage: stage, message: message)
        try result.validateSemantics()
        return result
    }

    public static func make(
        stage: PineNativeProfileEarlyFailureStage,
        message: String,
        context: PineNativeProfileFailureContext
    ) throws -> PineNativeProfileResult {
        var result = PineNativeProfileResult()
        result.runId = context.runId
        result.status = .failed
        result.error = PineNativeProfileError(stage: stage.failureStage, message: message)
        result.platform = context.platform
        result.profile = context.profile
        result.fixture = context.fixture
        result.build = context.build
        result.configuration = context.configuration
        result.measurementNotes = context.measurementNotes
        try result.validateSemantics()
        return result
    }
}

public enum PineNativeProfileMarker {
    public static func line(
        runId: String,
        profile: PineNativeProfileKind?,
        status: PineNativeProfileStatus,
        errorStage: PineNativeProfileFailureStage?,
        relativePath: String?
    ) -> String {
        let profileValue = profile?.rawValue ?? "unknown"
        let errorValue = errorStage?.rawValue ?? "none"
        let pathValue = relativePath ?? "none"
        return "PINE_PROFILE_RESULT "
            + "runId=\(percentEncode(runId)) "
            + "profile=\(percentEncode(profileValue)) "
            + "status=\(percentEncode(status.rawValue)) "
            + "errorStage=\(percentEncode(errorValue)) "
            + "path=\(percentEncode(pathValue))"
    }

    private static func percentEncode(_ value: String) -> String {
        let hexadecimal = Array("0123456789ABCDEF".utf8)
        var encoded = [UInt8]()
        encoded.reserveCapacity(value.utf8.count)
        for byte in value.utf8 {
            if isUnreserved(byte) {
                encoded.append(byte)
            } else {
                encoded.append(37)
                encoded.append(hexadecimal[Int(byte >> 4)])
                encoded.append(hexadecimal[Int(byte & 0x0f)])
            }
        }
        return String(decoding: encoded, as: UTF8.self)
    }

    private static func isUnreserved(_ byte: UInt8) -> Bool {
        (65...90).contains(byte)
            || (97...122).contains(byte)
            || (48...57).contains(byte)
            || byte == 45
            || byte == 46
            || byte == 95
            || byte == 126
    }
}

public struct PineNativeProfileResultWriteError: Error {
    public let stage: PineNativeProfileFailureStage
    public let underlyingError: Error

    public init(stage: PineNativeProfileFailureStage, underlyingError: Error) {
        self.stage = stage
        self.underlyingError = underlyingError
    }
}

public enum PineNativeProfileResultWriter {
    public struct Operations {
        public var validate: (PineNativeProfileResult) throws -> Void
        public var encode: (PineNativeProfileResult) throws -> Data
        public var persist: (Data, URL) throws -> Void

        public init(
            validate: @escaping (PineNativeProfileResult) throws -> Void,
            encode: @escaping (PineNativeProfileResult) throws -> Data,
            persist: @escaping (Data, URL) throws -> Void
        ) {
            self.validate = validate
            self.encode = encode
            self.persist = persist
        }
    }

    @discardableResult
    public static func write(
        _ result: PineNativeProfileResult,
        to destination: URL,
        markerRelativePath: String
    ) throws -> String {
        try write(
            result,
            to: destination,
            markerRelativePath: markerRelativePath,
            operations: Operations(
                validate: { try $0.validateSemantics() },
                encode: { try PineNativeProfileJSON.encode($0) },
                persist: persistAtomically
            )
        )
    }

    @discardableResult
    public static func write(
        _ result: PineNativeProfileResult,
        to destination: URL,
        markerRelativePath: String,
        operations: Operations
    ) throws -> String {
        do {
            try operations.validate(result)
        } catch {
            throw PineNativeProfileResultWriteError(
                stage: .workloadIntegrity,
                underlyingError: error
            )
        }

        let data: Data
        do {
            data = try operations.encode(result)
        } catch {
            throw PineNativeProfileResultWriteError(stage: .jsonEncode, underlyingError: error)
        }

        do {
            try operations.persist(data, destination)
        } catch {
            throw PineNativeProfileResultWriteError(stage: .outputWrite, underlyingError: error)
        }
        return PineNativeProfileMarker.line(
            runId: result.runId,
            profile: result.profile,
            status: result.status,
            errorStage: result.error?.stage,
            relativePath: markerRelativePath
        )
    }

    public static func failureMarker(
        for result: PineNativeProfileResult,
        error: PineNativeProfileResultWriteError
    ) -> String {
        PineNativeProfileMarker.line(
            runId: result.runId,
            profile: result.profile,
            status: .failed,
            errorStage: error.stage,
            relativePath: nil
        )
    }

    private static func persistAtomically(_ data: Data, _ destination: URL) throws {
        let fileManager = FileManager.default
        try fileManager.createDirectory(
            at: destination.deletingLastPathComponent(),
            withIntermediateDirectories: true
        )
        let temporary = destination.deletingLastPathComponent().appendingPathComponent(
            ".\(destination.lastPathComponent).\(UUID().uuidString).tmp"
        )
        do {
            try data.write(to: temporary, options: .withoutOverwriting)
            if fileManager.fileExists(atPath: destination.path) {
                _ = try fileManager.replaceItemAt(
                    destination,
                    withItemAt: temporary,
                    backupItemName: nil,
                    options: []
                )
            } else {
                try fileManager.moveItem(at: temporary, to: destination)
            }
        } catch {
            try? fileManager.removeItem(at: temporary)
            throw error
        }
    }
}
#endif

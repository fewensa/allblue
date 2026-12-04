import CALLBlue
import Foundation

public struct DisconnectReason: Sendable {
    public enum Kind: Int32, Sendable {
        case localClose = 1, deviceRemoved, bluetoothLinkLost, networkLost
        case peerClosed, transportError, unknown
    }

    public let kind: Kind
    public let diagnostic: ALLBlueError?
}

public struct WriteReport: Sendable {
    public enum Outcome: Int32, Sendable {
        case success, failure, cancelled
    }

    public enum Confirmation: Int32, Sendable {
        case driverAccepted, osAccepted, peerAcknowledged
    }

    public let outcome: Outcome
    public let confirmation: Confirmation
    public let confirmedBytes: Int
    public let submittedUnknownBytes: Int?
    public let unsubmittedBytes: Int
    public let observesSubmission: Bool
    public let error: ALLBlueError?
}

extension ALLBlueChannel {
    /// Returns progress through failure or cancellation, including any operational error.
    public func writeReport(
        _ data: Data,
        mode: WriteMode = .default,
        withResponse: Bool? = nil,
        characteristicUuid: String? = nil,
        onSubmitted: (@Sendable () -> Void)? = nil
    ) async throws -> WriteReport {
        let ticket = try prepareWrite()
        let target = withResponse != nil || characteristicUuid != nil
            ? BleWriteTarget(withResponse: withResponse, characteristicUuid: characteristicUuid) : nil
        return try await withCheckedThrowingContinuation { continuation in
            ioQueue.async {
                continuation.resume(with: Result {
                    try ticket.execute(data, mode: mode, target: target, onSubmitted: onSubmitted)
                })
            }
        }
    }

    public func cancelWrites() throws {
        try native.use { try check(allblue_channel_cancel_writes($0)) }
    }

    func prepareWrite() throws -> PreparedChannelWrite {
        try Task.checkCancellation()
        return try native.use { channel in
            var pointer: OpaquePointer?
            try check(allblue_channel_prepare_write(channel, &pointer))
            guard let pointer else {
                throw ALLBlueError(code: .internalError, message: "Missing prepared write")
            }
            return PreparedChannelWrite(pointer)
        }
    }
}

func readDisconnectReason(_ channel: OpaquePointer) -> DisconnectReason? {
    var kind: Int32 = 0
    guard allblue_channel_disconnect_reason(channel, &kind).rawValue == 0, kind != 0 else { return nil }
    return DisconnectReason(
        kind: DisconnectReason.Kind(rawValue: kind) ?? .unknown,
        diagnostic: nativeError(allblue_channel_disconnect_diagnostic(channel))
    )
}

struct BleWriteTarget: Sendable {
    let withResponse: Bool?
    let characteristicUuid: String?
}

final class PreparedChannelWrite: @unchecked Sendable {
    private let pointer: OpaquePointer

    init(_ pointer: OpaquePointer) { self.pointer = pointer }

    deinit { allblue_prepared_write_free(pointer) }

    func execute(
        _ data: Data,
        mode: WriteMode,
        target: BleWriteTarget? = nil,
        onSubmitted: (@Sendable () -> Void)? = nil
    ) throws -> WriteReport {
        let box = onSubmitted.map { callback in CallbackBox<Void> { _ in callback() } }
        let context = box.map { Unmanaged.passUnretained($0).toOpaque() }
        let submitted: allblue_write_submitted_fn? = context == nil ? nil : { context in
            if let context {
                Unmanaged<CallbackBox<Void>>.fromOpaque(context).takeUnretainedValue().receive(())
            }
        }
        let strings = Strings()
        let uuid = try strings.copy(target?.characteristicUuid)
        defer { withExtendedLifetime((box, strings)) {} }

        var report = allblue_write_report_t()
        report.struct_size = UInt32(MemoryLayout<allblue_write_report_t>.size)
        try data.withUnsafeBytes { bytes in
            let payload = bytes.bindMemory(to: UInt8.self).baseAddress
            if let target {
                let response: Int32 = target.withResponse.map { $0 ? 1 : 0 } ?? -1
                try check(allblue_ble_prepared_write_report(
                    pointer, uuid, response, mode.rawValue, payload, bytes.count, submitted, context, &report
                ))
            } else {
                try check(allblue_prepared_write_report(
                    pointer, payload, bytes.count, mode.rawValue, submitted, context, &report
                ))
            }
        }
        return WriteReport(
            outcome: WriteReport.Outcome(rawValue: report.outcome) ?? .failure,
            confirmation: WriteReport.Confirmation(rawValue: report.confirmation) ?? .driverAccepted,
            confirmedBytes: report.confirmed_bytes,
            submittedUnknownBytes: report.submitted_unknown_bytes == -1 ? nil : report.submitted_unknown_bytes,
            unsubmittedBytes: report.unsubmitted_bytes,
            observesSubmission: report.observes_submission != 0,
            error: nativeError(report.status)
        )
    }
}

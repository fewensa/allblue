import CALLBlueHid
import Foundation

public struct HidWriteReport: Sendable {
    public enum Outcome: Int32, Sendable { case success, failure, cancelled }
    public enum Confirmation: Int32, Sendable { case driverAccepted, osAccepted }

    public let reportId: UInt8
    public let outcome: Outcome
    public let confirmation: Confirmation
    public let confirmedBytes: Int
    public let submittedUnknownBytes: Int?
    public let unsubmittedBytes: Int
    public let observesSubmission: Bool
    public let error: ALLBlueHidError?
}

final class PreparedOutputWrite: @unchecked Sendable {
    private let pointer: OpaquePointer

    init(_ pointer: OpaquePointer) { self.pointer = pointer }
    deinit { allblue_hid_prepared_write_free(pointer) }

    func execute(
        reportId: UInt8,
        data: Data,
        onSubmitted: (@Sendable () -> Void)? = nil
    ) throws -> HidWriteReport {
        let box = onSubmitted.map { callback in CallbackBox<Void> { _ in callback() } }
        let context = box.map { Unmanaged.passUnretained($0).toOpaque() }
        let submit: allblue_hid_submitted_fn? = context == nil ? nil : { pointer in
            if let pointer {
                Unmanaged<CallbackBox<Void>>.fromOpaque(pointer).takeUnretainedValue().receive(())
            }
        }
        defer { withExtendedLifetime(box) {} }
        var result = allblue_hid_write_report_t()
        result.struct_size = UInt32(MemoryLayout.size(ofValue: result))
        try data.withUnsafeBytes { bytes in
            try check(allblue_hid_prepared_output_write_report(pointer, reportId,
                bytes.bindMemory(to: UInt8.self).baseAddress, bytes.count, submit, context, &result))
        }
        var error: ALLBlueHidError?
        do { try check(result.status) }
        catch let status as ALLBlueHidError { error = status }
        return HidWriteReport(
            reportId: reportId,
            outcome: HidWriteReport.Outcome(rawValue: result.outcome) ?? .failure,
            confirmation: HidWriteReport.Confirmation(rawValue: result.confirmation) ?? .driverAccepted,
            confirmedBytes: result.confirmed_bytes,
            submittedUnknownBytes: result.submitted_unknown_bytes == -1 ? nil : result.submitted_unknown_bytes,
            unsubmittedBytes: result.unsubmitted_bytes,
            observesSubmission: result.observes_submission != 0,
            error: error
        )
    }
}

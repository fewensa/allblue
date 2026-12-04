import CALLBlue
import Foundation

public enum DriverOwnership: Int32, Sendable {
    case borrowed, transferred
}

public enum DriverFraming: Int32, Sendable {
    case stream, datagram
}

public struct DriverWriteResult: Sendable {
    public let confirmedBytes: Int
    public let deliveryUnknown: Bool
    public let error: ALLBlueError.Code?

    public init(confirmedBytes: Int, deliveryUnknown: Bool = false, error: ALLBlueError.Code? = nil) {
        self.confirmedBytes = confirmedBytes
        self.deliveryUnknown = deliveryUnknown
        self.error = error
    }
}

/// One externally managed connection. Inbound callbacks and writes can run concurrently.
public protocol CustomDriver: Sendable {
    var maxPacketSize: Int { get }
    var writeReady: Bool { get }
    func attach(_ sink: DriverSink) throws
    func detach(_ sink: DriverSink)
    func writePacket(_ payload: Data, control: DriverWriteControl) throws -> DriverWriteResult
}

public protocol TransferableCustomDriver: CustomDriver {
    func close() throws
}

/// Optional capabilities for a caller-managed GATT connection.
public protocol CustomGatt: CustomDriver {
    var observesMtu: Bool { get }
    func profileInfo() throws -> BleProfileInfo
    func readCharacteristic(_ uuid: String, serviceUuid: String?, timeout: TimeInterval) throws -> Data
    func mtu(peerLimit: UInt32?) throws -> BleMtu
}

public struct CustomEndpoint: Sendable {
    let driver: any CustomDriver
    let ownership: DriverOwnership
    let framing: DriverFraming
    let confirmation: WriteReport.Confirmation
    let observesSubmission: Bool
    let readBufferCapacity: Int
    let writeMode: WriteMode

    public init(driver: any CustomDriver, ownership: DriverOwnership = .borrowed, framing: DriverFraming = .stream,
                confirmation: WriteReport.Confirmation = .driverAccepted, observesSubmission: Bool = false,
                readBufferCapacity: Int = 64 * 1024, writeMode: WriteMode = .default) {
        self.driver = driver
        self.ownership = ownership
        self.framing = framing
        self.confirmation = confirmation
        self.observesSubmission = observesSubmission
        self.readBufferCapacity = readBufferCapacity
        self.writeMode = writeMode
    }
}

extension ALLBlue {
    /// Borrows the driver unless ownership is transferred. A late attachment is cleaned up.
    public static func open(_ endpoint: CustomEndpoint, retry: OpenRetry? = nil,
                            interactive _: Bool = false) async throws -> ALLBlueChannel {
        try Task.checkCancellation()
        guard endpoint.readBufferCapacity >= 0 else { throw ALLBlueError.invalid("Negative read buffer capacity") }
        guard endpoint.ownership == .borrowed || endpoint.driver is any TransferableCustomDriver else {
            throw ALLBlueError.invalid("Transferred driver requires close")
        }
        let control = try OpenControl(retry)
        var remaining: UInt32 = 0
        try check(allblue_open_control_remaining(control.pointer, &remaining))
        let deadline = remaining == .max ? nil : DispatchTime.now() + .milliseconds(Int(remaining))
        let attempt = CustomOpenAttempt()
        let channel: ALLBlueChannel = try await withTaskCancellationHandler {
            try await withCheckedThrowingContinuation { continuation in
                guard attempt.start(continuation) else { return }
                if let deadline {
                    ioQueue.asyncAfter(deadline: deadline) {
                        attempt.cancel(ALLBlueError(code: .timeout, message: "Custom driver open timed out"))
                    }
                }
                ioQueue.async {
                    guard attempt.isPending else { return }
                    attempt.finish(Result {
                        var remaining: UInt32 = 0
                        try check(allblue_open_control_remaining(control.pointer, &remaining))
                        let channel = try attachCustomDriver(endpoint)
                        do { try check(allblue_open_control_remaining(control.pointer, &remaining)) }
                        catch { channel.close(); throw error }
                        return channel
                    })
                }
            }
        } onCancel: {
            control.cancel()
            attempt.cancel(CancellationError())
        }
        if Task.isCancelled {
            channel.close()
            throw CancellationError()
        }
        return channel
    }
}

private final class CustomOpenAttempt: @unchecked Sendable {
    private let lock = NSLock()
    private var continuation: CheckedContinuation<ALLBlueChannel, Error>?
    private var cancellation: Error?
    private var completed = false

    var isPending: Bool { lock.whileLocked { continuation != nil } }

    func start(_ continuation: CheckedContinuation<ALLBlueChannel, Error>) -> Bool {
        let error = lock.whileLocked { () -> Error? in
            if let cancellation { return cancellation }
            self.continuation = continuation
            return nil
        }
        if let error {
            continuation.resume(throwing: error)
            return false
        }
        return true
    }

    func cancel(_ error: Error) {
        let pending = lock.whileLocked { () -> CheckedContinuation<ALLBlueChannel, Error>? in
            guard !completed else { return nil }
            completed = true
            cancellation = error
            defer { continuation = nil }
            return continuation
        }
        pending?.resume(throwing: error)
    }

    func finish(_ result: Result<ALLBlueChannel, Error>) {
        let pending = lock.whileLocked {
            completed = true
            defer { continuation = nil }
            return continuation
        }
        if let pending { pending.resume(with: result) }
        else if case let .success(channel) = result { channel.close() }
    }
}

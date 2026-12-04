import CALLBlue
import Foundation

public struct PairingPrompt: Sendable {
    public enum Kind: Int32, Sendable {
        case requestPin = 1, confirm, displayPin
    }

    public let kind: Kind
    public let deviceId: String
    public let passkey: UInt32?
    public let displayPin: String?
}

public enum PairingReply: Sendable {
    case reject, accept, pin(String), cancel
}

public typealias PairingHandler = @Sendable (PairingPrompt) async throws -> PairingReply

private final class PairingCompletion<Value: Sendable>: @unchecked Sendable {
    private let lock = NSLock()
    private var value: Result<Value, Error>?

    func set(_ value: Result<Value, Error>) { lock.whileLocked { self.value = value } }
    func get() -> Result<Value, Error>? { lock.whileLocked { value } }
}

final class PairingDialog: @unchecked Sendable {
    let pointer: OpaquePointer

    init(timeout: TimeInterval) throws {
        let duration = try milliseconds(timeout)
        guard duration > 0 else { throw ALLBlueError.invalid("Pairing timeout must be positive") }
        var handle: OpaquePointer?
        try Self.checkStatus(allblue_pairing_dialog_new(duration, &handle))
        guard let handle else {
            throw ALLBlueError(code: .internalError, message: "Missing native pairing dialog")
        }
        pointer = handle
    }

    deinit { allblue_pairing_dialog_free(pointer) }
    func cancel() { allblue_pairing_dialog_cancel(pointer) }

    private func take() throws -> (UInt64, PairingPrompt)? {
        var prompt: UnsafeMutablePointer<allblue_pairing_prompt_t>?
        try Self.checkStatus(allblue_pairing_dialog_take(pointer, &prompt))
        guard let prompt else { return nil }
        defer { allblue_pairing_prompt_free(prompt) }
        let raw = prompt.pointee
        let display = raw.display_pin.map(String.init(cString:))
        guard let kind = PairingPrompt.Kind(rawValue: raw.kind),
              let device = raw.device_id.map(String.init(cString:)), !device.isEmpty,
              kind != .displayPin || display?.isEmpty == false else {
            throw ALLBlueError.invalid("Invalid Classic pairing challenge")
        }
        return (raw.ticket, PairingPrompt(kind: kind, deviceId: device,
                                          passkey: UInt32(exactly: raw.passkey_or_minus_one), displayPin: display))
    }

    private func reply(_ ticket: UInt64, _ kind: PairingPrompt.Kind, _ reply: PairingReply) throws {
        let status: Int32
        switch reply {
        case .reject: status = allblue_pairing_dialog_reply(pointer, ticket, 0, nil)
        case .cancel: status = allblue_pairing_dialog_reply(pointer, ticket, -11, nil)
        case .accept:
            guard kind != .requestPin else { throw ALLBlueError.invalid("This prompt requires a PIN") }
            status = allblue_pairing_dialog_reply(pointer, ticket, 1, nil)
        case .pin(let pin):
            guard kind == .requestPin, (1...255).contains(pin.utf8.count), !pin.utf8.contains(0) else {
                throw ALLBlueError.invalid("Expected a pairing PIN of 1–255 UTF-8 bytes")
            }
            status = pin.withCString { allblue_pairing_dialog_reply(pointer, ticket, 2, $0) }
        }
        try Self.checkStatus(status)
    }

    static func checkStatus(_ value: Int32) throws {
        try check(allblue_status_t(rawValue: value))
    }

    func run(handler: @escaping PairingHandler, operation: @escaping @Sendable () throws -> AccessResult)
        async throws -> AccessResult {
        let completion = PairingCompletion<AccessResult>()
        let worker = Task.detached {
            let result: Result<AccessResult, Error>
            do { result = .success(try await offload(operation)) }
            catch { result = .failure(error) }
            completion.set(result)
            return result
        }
        return try await withTaskCancellationHandler {
            do {
                try await pump(handler, until: completion)
                let result = await worker.value
                try Task.checkCancellation()
                return try result.get()
            } catch {
                cancel()
                _ = await worker.value
                throw error
            }
        } onCancel: { self.cancel() }
    }

    private func pump(_ handler: @escaping PairingHandler, until completion: PairingCompletion<AccessResult>)
        async throws {
        var active: Task<Void, Never>?
        defer { active?.cancel() }
        var responding: (UInt64, PairingPrompt.Kind, PairingCompletion<PairingReply>)?
        while completion.get() == nil {
            if let (ticket, kind, pending) = responding {
                if let outcome = pending.get() {
                    let response = try outcome.get()
                    do { try reply(ticket, kind, response) }
                    catch let error as ALLBlueError where terminal(error.code) { return }
                    responding = nil
                    active = nil
                }
            } else {
                let prompt: (UInt64, PairingPrompt)?
                do { prompt = try take() }
                catch let error as ALLBlueError where terminal(error.code) { return }
                if let (ticket, challenge) = prompt {
                    let pending = PairingCompletion<PairingReply>()
                    active = Task {
                        do { pending.set(.success(try await handler(challenge))) }
                        catch { pending.set(.failure(error)) }
                    }
                    responding = (ticket, challenge.kind, pending)
                }
            }
            try await Task.sleep(nanoseconds: 10_000_000)
        }
    }

    private func terminal(_ code: ALLBlueError.Code) -> Bool {
        code == .cancelled || code == .timeout || code == .notFound
    }
}

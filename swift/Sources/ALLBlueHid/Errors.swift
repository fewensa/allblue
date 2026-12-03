import CALLBlueHid
import Foundation

public struct ALLBlueHidError: LocalizedError, CustomStringConvertible, Sendable {
    public enum Code: Int32, Sendable {
        case invalidArgument = -1, notFound = -2, permission = -3, timeout = -4
        case disconnected = -5, packetTooBig = -6, unsupported = -7, busy = -8
        case io = -9, internalError = -10, cancelled = -11
    }

    public let code: Code
    public let message: String
    public var description: String { message }
    public var errorDescription: String? { message }

    static let disconnected = Self(code: .disconnected, message: "Device is closed")
    static func invalid(_ message: String) -> Self { Self(code: .invalidArgument, message: message) }
}

func check(_ status: allblue_hid_status_t) throws {
    let value = status
    guard value != 0 else { return }
    let message = allblue_hid_last_error_message().map { String(cString: $0) }
    throw ALLBlueHidError(code: .init(rawValue: value) ?? .internalError, message: message ?? "Native operation failed")
}

func milliseconds(_ seconds: TimeInterval) throws -> Int64 {
    if seconds == -1 { return -1 }
    let scaled = (seconds * 1000).rounded(.up)
    guard scaled >= 0, let result = Int64(exactly: scaled) else {
        throw ALLBlueHidError.invalid("Timeout is outside the supported range")
    }
    return result
}

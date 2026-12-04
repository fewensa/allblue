import CALLBlue
import Foundation

public struct ALLBlueError: LocalizedError, CustomStringConvertible, Sendable {
    public enum Code: Int32, Sendable {
        case invalidArgument = -1, notFound = -2, permission = -3, timeout = -4
        case disconnected = -5, packetTooBig = -6, unsupported = -7, busy = -8
        case io = -9, internalError = -10, cancelled = -11
    }

    public let code: Code
    public let message: String
    public var description: String { message }
    public var errorDescription: String? { message }

    public static let cancelled = Self(code: .cancelled, message: "Operation cancelled")
    static let disconnected = Self(code: .disconnected, message: "Device is closed")
    static func invalid(_ message: String) -> Self { Self(code: .invalidArgument, message: message) }
}

func check(_ status: allblue_status_t) throws {
    if let error = nativeError(status) { throw error }
}

func nativeError(_ status: allblue_status_t) -> ALLBlueError? {
    let value = Int32(status.rawValue)
    guard value != 0 else { return nil }
    let message = allblue_last_error_message().map { String(cString: $0) }
    return ALLBlueError(code: .init(rawValue: value) ?? .internalError, message: message ?? "Native operation failed")
}

func milliseconds(_ seconds: TimeInterval) throws -> UInt32 {

    let scaled = (seconds * 1000).rounded(.up)
    guard scaled >= 0, let result = UInt32(exactly: scaled) else {
        throw ALLBlueError.invalid("Timeout is outside the supported range")
    }
    return result
}

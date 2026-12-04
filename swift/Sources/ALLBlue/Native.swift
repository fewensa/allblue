import CALLBlue
import Foundation

extension NSLock {
    func whileLocked<T>(_ body: () throws -> T) rethrows -> T {
        lock()
        defer { unlock() }
        return try body()
    }
}

let ioQueue = DispatchQueue(label: "io.allblue.channel", attributes: .concurrent)

func offload<T: Sendable>(_ body: @escaping @Sendable () throws -> T) async throws -> T {
    try Task.checkCancellation()
    let result = await withCheckedContinuation { continuation in
        ioQueue.async { continuation.resume(returning: Result(catching: body)) }
    }
    try Task.checkCancellation()
    return try result.get()
}

// Operations retain this owner through their last native call. Close may
// wake a blocked read, but free cannot race that read.
final class NativeHandle: @unchecked Sendable {
    let pointer: OpaquePointer
    init(_ pointer: OpaquePointer) { self.pointer = pointer }
    deinit { allblue_channel_free(pointer) }
}

// Each caller takes a strong reference before entering C. Closing drops the
// owner's reference. In-flight calls and registrations hold their own leases.
final class HandleSlot: @unchecked Sendable {
    private let lock = NSLock()
    private var owned: NativeHandle?
    private weak var closing: NativeHandle?

    init(_ pointer: OpaquePointer) { owned = NativeHandle(pointer) }

    func acquire() throws -> NativeHandle {
        try lock.whileLocked {
            guard let owned else { throw ALLBlueError.disconnected }
            return owned
        }
    }

    func use<T>(_ body: (OpaquePointer) throws -> T) throws -> T {
        let handle = try acquire()
        return try withExtendedLifetime(handle) { try body(handle.pointer) }
    }

    func inspect<T>(_ body: (OpaquePointer) -> T) -> T? {
        let handle = lock.whileLocked { owned ?? closing }
        return handle.map { handle in withExtendedLifetime(handle) { body(handle.pointer) } }
    }

    func takeForClose() -> NativeHandle? {
        lock.whileLocked {
            if let owned {
                closing = owned
                self.owned = nil
                return owned
            }
            return closing
        }
    }
}

final class CallbackBox<Value: Sendable>: Sendable {
    let receive: @Sendable (Value) -> Void
    let complete: @Sendable () -> Void
    let accept: @Sendable (Value) -> Bool
    let fail: @Sendable (ALLBlueError) -> Void
    init(complete: @escaping @Sendable () -> Void = {},
         accept: @escaping @Sendable (Value) -> Bool = { _ in true },
         fail: @escaping @Sendable (ALLBlueError) -> Void = { _ in },
         _ receive: @escaping @Sendable (Value) -> Void) {
        self.complete = complete
        self.accept = accept
        self.fail = fail
        self.receive = receive
    }
}

// Only registration and dictionary access run under this lock. Unwatch and
// finish may call back into Swift, so both run after the lock is released.
final class Subscriptions: @unchecked Sendable {
    private let lock = NSLock()
    private var active: [UInt64: @Sendable () -> Void] = [:]
    private var closed = false

    func add<Value>(
        handle: NativeHandle, box: CallbackBox<Value>,
        register: (OpaquePointer, UnsafeMutableRawPointer, inout UInt64) throws -> Void,
        finish: @escaping @Sendable () -> Void
    ) throws -> UInt64 {
        lock.lock()
        defer { lock.unlock() }
        guard !closed else { throw ALLBlueError.disconnected }
        let retained = Unmanaged.passRetained(box)
        var id: UInt64 = 0
        do {
            try register(handle.pointer, retained.toOpaque(), &id)
        } catch {
            retained.release()
            throw error
        }
        let watchID = id
        active[id] = {
            _ = allblue_channel_unwatch(handle.pointer, watchID)
            retained.release()
            finish()
        }
        return id
    }

    func remove(_ id: UInt64) {
        let stop = lock.whileLocked { active.removeValue(forKey: id) }
        stop?()
    }

    func close() {
        let stops = lock.whileLocked {
            closed = true
            let current = active
            active.removeAll()
            return current
        }
        for stop in stops.values { stop() }
    }
}

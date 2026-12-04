import CALLBlue
import Foundation

public struct ClassicDiscoveryOptions: Sendable {
    public var includeCached: Bool
    public init(includeCached: Bool = true) { self.includeCached = includeCached }
}

extension ALLBlue {
    public static func discover(_ options: ClassicDiscoveryOptions) -> AsyncThrowingStream<ALLBlueDevice, Error> {
        discovery(nil) { context, pointer in
            try check(allblue_discover_classic(options.includeCached ? 1 : 0, { context in
                Unmanaged<CallbackBox<ALLBlueDevice>>.fromOpaque(context!).takeUnretainedValue().complete()
            }, nil, { raw, context in
                guard let raw, let value = ALLBlueDevice(raw.pointee) else { return }
                Unmanaged<CallbackBox<ALLBlueDevice>>.fromOpaque(context!).takeUnretainedValue().receive(value)
            }, context, &pointer))
        }
    }
}

func snapshot(_ transport: Transport, _ filter: (@Sendable (ALLBlueDevice) -> Bool)?) throws -> [ALLBlueDevice] {
    var list: UnsafeMutablePointer<allblue_device_t>?
    var count = 0
    try check(allblue_devices(transport.rawValue, nil, nil, &list, &count))
    defer { allblue_devices_free(list, count) }
    return UnsafeBufferPointer(start: list, count: count).compactMap { raw in
        guard let value = ALLBlueDevice(raw), filter?(value) != false else { return nil }
        return value
    }
}

// Start and stop can race when the consumer is cancelled during backend setup.
// Ordering them on one queue also keeps stop outside every native callback.
private final class Scan: @unchecked Sendable {
    let queue = DispatchQueue(label: "io.allblue.discovery")
    var pointer: OpaquePointer?
    var retained: Unmanaged<CallbackBox<ALLBlueDevice>>?

    func stop() {
        if let pointer { allblue_discover_stop(pointer) }
        pointer = nil
        retained?.release()
        retained = nil
    }
}

func discovery(_ transport: Transport, _ filter: (@Sendable (ALLBlueDevice) -> Bool)?, interactive: Bool = false)
    -> AsyncThrowingStream<ALLBlueDevice, Error> {
    discovery(filter) { context, pointer in
        try check(allblue_discover_with_options(transport.rawValue, interactive ? 1 : 0, nil, { raw, context in
            guard let raw, let value = ALLBlueDevice(raw.pointee) else { return }
            Unmanaged<CallbackBox<ALLBlueDevice>>.fromOpaque(context!).takeUnretainedValue().receive(value)
        }, context, &pointer))
    }
}

func discovery(_ filter: (@Sendable (ALLBlueDevice) -> Bool)?,
               filterInBackend: Bool = false,
               start: @escaping @Sendable (UnsafeMutableRawPointer, inout OpaquePointer?) throws -> Void)
    -> AsyncThrowingStream<ALLBlueDevice, Error> {
    AsyncThrowingStream { sink in
        let scan = Scan()
        scan.queue.async {
            let box = CallbackBox<ALLBlueDevice>(complete: { sink.finish() },
                    accept: { filter?($0) != false }, fail: { sink.finish(throwing: $0) }) { value in
                if filterInBackend || filter?(value) != false { sink.yield(value) }
            }
            let retained = Unmanaged.passRetained(box)
            scan.retained = retained
            do {
                try start(retained.toOpaque(), &scan.pointer)
            } catch {
                scan.stop()
                sink.finish(throwing: error)
            }
        }
        sink.onTermination = { _ in scan.queue.async { scan.stop() } }
    }
}

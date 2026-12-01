import CALLBlueHid
import Foundation

func snapshot(_ filter: (@Sendable (ALLBlueHidInfo) -> Bool)?) throws -> [ALLBlueHidInfo] {
    var list: UnsafeMutablePointer<allblue_hid_info_t>?
    var count = 0
    try check(allblue_hid_devices(nil, nil, &list, &count))
    defer { allblue_hid_devices_free(list, count) }
    return UnsafeBufferPointer(start: list, count: count).compactMap { raw in
        guard let value = ALLBlueHidInfo(raw), filter?(value) != false else { return nil }
        return value
    }
}

// Start and stop can race when the consumer is cancelled during backend setup.
// Ordering them on one queue also keeps stop outside every native callback.
private final class Scan: @unchecked Sendable {
    let queue = DispatchQueue(label: "io.allblue.hid.discovery")
    var pointer: OpaquePointer?
    var retained: Unmanaged<CallbackBox<ALLBlueHidInfo>>?

    func stop() {
        if let pointer { allblue_hid_discover_stop(pointer) }
        pointer = nil
        retained?.release()
        retained = nil
    }
}

func discovery(_ filter: (@Sendable (ALLBlueHidInfo) -> Bool)?)
    -> AsyncThrowingStream<ALLBlueHidInfo, Error> {
    AsyncThrowingStream { sink in
        let scan = Scan()
        scan.queue.async {
            let box = CallbackBox<ALLBlueHidInfo> { value in
                if filter?(value) != false { sink.yield(value) }
            }
            let retained = Unmanaged.passRetained(box)
            scan.retained = retained
            do {
                try check(allblue_hid_discover(nil, { raw, context in
                    guard let raw, let value = ALLBlueHidInfo(raw.pointee) else { return }
                    let box = Unmanaged<CallbackBox<ALLBlueHidInfo>>.fromOpaque(context!).takeUnretainedValue()
                    box.receive(value)
                }, retained.toOpaque(), &scan.pointer))
            } catch {
                scan.stop()
                sink.finish(throwing: error)
            }
        }
        sink.onTermination = { _ in scan.queue.async { scan.stop() } }
    }
}

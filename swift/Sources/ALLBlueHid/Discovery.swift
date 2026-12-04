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

// The native worker only signals this queue. Reads and teardown cannot overlap.
private final class Scan: @unchecked Sendable {
    let queue = DispatchQueue(label: "io.allblue.hid.discovery")
    let ready: DispatchSourceUserDataAdd
    private var pointer: OpaquePointer?

    init() {
        ready = DispatchSource.makeUserDataAddSource(queue: queue)
    }

    func start(_ filter: (@Sendable (ALLBlueHidInfo) -> Bool)?,
               _ sink: AsyncThrowingStream<ALLBlueHidInfo, Error>.Continuation) {
        ready.setEventHandler { [weak self] in
            guard let pointer = self?.pointer else { return }
            do {
                while true {
                    var item: UnsafeMutablePointer<allblue_hid_info_t>?
                    try check(allblue_hid_discover_watcher_try_next(pointer, &item))
                    guard let item else { return }
                    defer { allblue_hid_devices_free(item, 1) }
                    if let value = ALLBlueHidInfo(item.pointee), filter?(value) != false {
                        if case .terminated = sink.yield(value) { return }
                    }
                }
            } catch { sink.finish(throwing: error) }
        }
        ready.activate()
        do {
            try check(allblue_hid_discover_watcher_open(0, { context in
                guard let context else { return }
                Unmanaged<Scan>.fromOpaque(context).takeUnretainedValue().ready.add(data: 1)
            }, Unmanaged.passUnretained(self).toOpaque(), &pointer))
        } catch { sink.finish(throwing: error) }
    }

    func stop() {
        if let pointer { allblue_hid_discover_watcher_close(pointer) }
        pointer = nil
        ready.cancel()
    }
}

func discovery(_ filter: (@Sendable (ALLBlueHidInfo) -> Bool)?)
    -> AsyncThrowingStream<ALLBlueHidInfo, Error> {
    AsyncThrowingStream { sink in
        let scan = Scan()
        scan.queue.async { scan.start(filter, sink) }
        sink.onTermination = { _ in scan.queue.async { scan.stop() } }
    }
}

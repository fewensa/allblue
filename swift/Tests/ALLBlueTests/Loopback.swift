import CALLBlue
import Foundation
@testable import ALLBlue

// Native bind runs once before open returns. The test owns the driver until
// the channel and all its callbacks have finished.
final class Loopback: @unchecked Sendable {
    private var sink: UnsafeMutablePointer<allblue_custom_sink_t>?
    private let lock = NSLock()
    private var lengths: [Int] = []
    var packets: [Int] { lock.whileLocked { lengths } }

    func open() throws -> ALLBlueChannel {
        var table = allblue_custom_driver_vtable_t()
        table.struct_size = UInt32(MemoryLayout.size(ofValue: table))
        table.driver_ctx = Unmanaged.passRetained(self).toOpaque()
        table.on_bind_sink = { ctx, sink in
            Unmanaged<Loopback>.fromOpaque(ctx!).takeUnretainedValue().sink = sink
        }
        table.max_packet_size = { _ in 512 }
        table.is_write_ready = { _ in 1 }
        table.write_packet = { ctx, bytes, n, written in
            let driver = Unmanaged<Loopback>.fromOpaque(ctx!).takeUnretainedValue()
            driver.lock.whileLocked { driver.lengths.append(n) }
            allblue_custom_sink_push_data(driver.sink, bytes, n)
            written?.pointee = n
            return ALLBLUE_OK
        }
        table.destroy = { ctx in
            let driver = Unmanaged<Loopback>.fromOpaque(ctx!).takeRetainedValue()
            allblue_custom_sink_free(driver.sink)
        }
        var channel: OpaquePointer?
        try check(allblue_open_custom(&table, 2 * 1024 * 1024, 0, &channel))
        return ALLBlueChannel(channel!)
    }

    func credit(_ frame: [UInt8]) {
        allblue_custom_sink_push_flow_control(sink, frame, frame.count)
    }
}

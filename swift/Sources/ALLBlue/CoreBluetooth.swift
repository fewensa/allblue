#if canImport(CoreBluetooth)
import CALLBlue
import CoreBluetooth
import Foundation

private final class PeripheralListener {
    let receive: @Sendable (ALLBlueDevice, CBPeripheral, NSDictionary) -> Void
    init(_ receive: @escaping @Sendable (ALLBlueDevice, CBPeripheral, NSDictionary) -> Void) {
        self.receive = receive
    }
}

/// Stop outside the central manager's delegate queue. Native stop drains callbacks.
public final class CoreBluetoothDiscovery {
    private var pointer: OpaquePointer?
    private let listener: PeripheralListener
    fileprivate init(_ pointer: OpaquePointer, listener: PeripheralListener) {
        self.pointer = pointer
        self.listener = listener
    }
    public func stop() {
        guard let pointer else { return }
        self.pointer = nil
        allblue_discover_stop(pointer)
    }
    deinit { stop() }
}

extension ALLBlue {
    /// Call outside the serial delegate queue, passing the queue on which the manager delivers events.
    public static func discover(manager: CBCentralManager? = nil, queue: DispatchQueue? = nil,
                                services: [CBUUID]? = nil,
                                onDevice: @escaping @Sendable (ALLBlueDevice, CBPeripheral, NSDictionary) -> Void)
        throws -> CoreBluetoothDiscovery {
        let listener = PeripheralListener(onDevice)
        let context = Unmanaged.passUnretained(listener).toOpaque()
        let callback: allblue_corebluetooth_discover_fn = { raw, peripheral, advertisement, context in
            guard let raw, let device = ALLBlueDevice(raw.pointee), let peripheral, let context else { return }
            let peer = Unmanaged<CBPeripheral>.fromOpaque(peripheral).takeUnretainedValue()
            let info = advertisement.map { Unmanaged<NSDictionary>.fromOpaque($0).takeUnretainedValue() }
            Unmanaged<PeripheralListener>.fromOpaque(context).takeUnretainedValue().receive(device, peer, info ?? NSDictionary())
        }
        let filters = services.map { $0 as NSArray }
        var pointer: OpaquePointer?
        try withExtendedLifetime((manager, queue, filters, listener)) {
            let q = queue.map { Unmanaged.passUnretained($0).toOpaque() }
            let list = filters.map { Unmanaged.passUnretained($0).toOpaque() }
            if let manager {
                guard let q else { throw ALLBlueError.invalid("Supply the central manager's delegate queue") }
                try check(allblue_corebluetooth_discover_with_manager(q, Unmanaged.passUnretained(manager).toOpaque(),
                                                                       list, callback, context, &pointer))
            } else {
                try check(allblue_corebluetooth_discover_filtered(q, list, callback, context, &pointer))
            }
        }
        guard let pointer else { throw ALLBlueError.invalid("Missing CoreBluetooth discovery handle") }
        return CoreBluetoothDiscovery(pointer, listener: listener)
    }

    /// Synchronously adopt a peripheral outside its delegate queue. Existing delegates and scans stay active.
    public static func open(manager: CBCentralManager, peripheral: CBPeripheral, queue: DispatchQueue,
                            endpoint: ALLBlueEndpoint? = nil) throws -> ALLBlueChannel {
        let request = endpoint ?? .ble(deviceId: peripheral.identifier.uuidString)
        guard case .ble = request else { throw ALLBlueError.invalid("Expected BLE endpoint") }
        return try withExtendedLifetime((queue, manager, peripheral)) {
            try request.open { _, typed, channel in
                allblue_corebluetooth_open(Unmanaged.passUnretained(queue).toOpaque(),
                    Unmanaged.passUnretained(manager).toOpaque(), Unmanaged.passUnretained(peripheral).toOpaque(),
                    typed.assumingMemoryBound(to: allblue_ble_open_opts_t.self), &channel)
            }
        }
    }
}
#endif

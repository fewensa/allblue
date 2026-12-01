import CALLBlue
import Foundation

public struct FlowDecision: Sendable {
    public var creditDelta: Int32
    public var newMtu: Int32
    public init(creditDelta: Int32 = 0, newMtu: Int32 = 0) {
        self.creditDelta = creditDelta
        self.newMtu = newMtu
    }
}

public struct CustomFlowConfig: Sendable {
    public var initialCredits, initialMtu: UInt32
    public var parse: @Sendable (Data) -> FlowDecision

    public init(initialCredits: UInt32 = 0, initialMtu: UInt32 = 0,
                parse: @escaping @Sendable (Data) -> FlowDecision) {
        self.initialCredits = initialCredits
        self.initialMtu = initialMtu
        self.parse = parse
    }
}

final class FlowBox: Sendable {
    private static let callbackKey = "io.allblue.flowCallback"
    static var inCallback: Bool { Thread.current.threadDictionary[callbackKey] != nil }

    func parse(_ bytes: Data) -> FlowDecision {
        let local = Thread.current.threadDictionary
        let outer = local[Self.callbackKey]
        local[Self.callbackKey] = true
        defer { local[Self.callbackKey] = outer }
        return config.parse(bytes)
    }

    let config: CustomFlowConfig
    init(_ config: CustomFlowConfig) { self.config = config }
}

// Transfer the retain to the channel only when native registration succeeds.
func withFlow(_ config: CustomFlowConfig?, _ install: (UnsafePointer<allblue_custom_flow_t>?) throws -> Void)
    throws -> Unmanaged<FlowBox>? {
    guard let config else {
        try install(nil)
        return nil
    }
    let box = Unmanaged.passRetained(FlowBox(config))
    var descriptor = allblue_custom_flow_t()
    descriptor.struct_size = UInt32(MemoryLayout.size(ofValue: descriptor))
    descriptor.initial_credits = config.initialCredits
    descriptor.initial_mtu = config.initialMtu
    descriptor.user_data = box.toOpaque()
    descriptor.parse_fn = { bytes, length, credits, mtu, context in
        let box = Unmanaged<FlowBox>.fromOpaque(context!).takeUnretainedValue()
        let decision = box.parse(bytes.map { Data(bytes: $0, count: length) } ?? Data())
        credits?.pointee = decision.creditDelta
        mtu?.pointee = decision.newMtu
    }
    do {
        try install(&descriptor)
        return box
    } catch {
        box.release()
        throw error
    }
}

const c = @import("c.zig").abi;
const types = @import("types.zig");
const errors = @import("error.zig");
const Channel = @import("channel.zig").Channel;
const CustomFlowConfig = @import("flow.zig").CustomFlowConfig;

pub const BleEndpoint = struct {
    preferred_mtu: ?u16 = null,
    write_stall_timeout_ms: u32 = 0,
    ivt_fallback_on_credit_timeout: bool = false,
    inter_chunk_delay_ms: u32 = 0,
    profile_candidates: []const @import("ble.zig").ProfileCandidate = &.{},
    open_options: @import("open_options.zig").OpenOptions = .{},
    service_selection_order: types.BleServiceSelectionOrder = .auto,
    device_id: [:0]const u8,
    profile: types.BleProfile = .auto,
    service_uuid: ?[:0]const u8 = null,
    write_uuid: ?[:0]const u8 = null,
    notify_uuid: ?[:0]const u8 = null,
    flow_uuid: ?[:0]const u8 = null,
    write_with_response: types.WriteWithResponse = .auto,
    write_mode: types.WriteMode = .default,
    override_chunk_size: usize = 0,
    custom_flow: ?*const CustomFlowConfig = null,
    connect_timeout_ms: u32 = 0,
    ring_capacity: usize = 0,

    pub fn toNative(self: BleEndpoint) c.allblue_ble_open_opts_t {
        return .{
            .struct_size = @sizeOf(c.allblue_ble_open_opts_t),
            .preferred_mtu = self.preferred_mtu orelse 0,
            .write_stall_timeout_ms = self.write_stall_timeout_ms,
            .ivt_fallback_on_credit_timeout = @intFromBool(self.ivt_fallback_on_credit_timeout),
            .inter_chunk_delay_ms = self.inter_chunk_delay_ms,
            .profile_candidates = if (self.profile_candidates.len == 0) null else @ptrCast(self.profile_candidates.ptr),
            .profile_candidate_count = self.profile_candidates.len,
            .service_selection_order = @intFromEnum(self.service_selection_order),
            .device_id = self.device_id.ptr,
            .profile = @intFromEnum(self.profile),
            .service_uuid = if (self.service_uuid) |s| s.ptr else null,
            .write_uuid = if (self.write_uuid) |s| s.ptr else null,
            .notify_uuid = if (self.notify_uuid) |s| s.ptr else null,
            .flow_uuid = if (self.flow_uuid) |s| s.ptr else null,
            .write_with_response = @intFromEnum(self.write_with_response),
            .write_mode = @intFromEnum(self.write_mode),
            .override_chunk_size = self.override_chunk_size,
            .custom_flow = if (self.custom_flow) |flow| &flow.raw else null,
            .connect_timeout_ms = self.connect_timeout_ms,
            .ring_capacity = self.ring_capacity,
        };
    }
};

pub const ClassicEndpoint = struct {
    open_options: @import("open_options.zig").OpenOptions = .{},
    overflow_policy: types.OverflowPolicy = .default,
    read_buffer_capacity: ?usize = null,
    device_id: [:0]const u8,
    spp_uuid: ?[:0]const u8 = null,
    rfcomm_channel: ?u8 = null,
    mfi_protocol: ?[:0]const u8 = null,
    secure: bool = true,
    connect_timeout_ms: u32 = 0,
    ring_capacity: usize = 0,

    pub fn toNative(self: ClassicEndpoint) c.allblue_classic_open_opts_t {
        return .{
            .struct_size = @sizeOf(c.allblue_classic_open_opts_t),
            .overflow_policy = @intFromEnum(self.overflow_policy),
            .device_id = self.device_id.ptr,
            .rfcomm_channel = self.rfcomm_channel orelse 0,
            .spp_uuid = if (self.spp_uuid) |s| s.ptr else null,
            .mfi_protocol = if (self.mfi_protocol) |s| s.ptr else null,
            .secure = @intFromBool(self.secure),
            .connect_timeout_ms = self.connect_timeout_ms,
            .ring_capacity = self.read_buffer_capacity orelse self.ring_capacity,
        };
    }
};

pub const UsbEndpoint = struct {
    open_options: @import("open_options.zig").OpenOptions = .{},
    zero_length_in_policy: types.ZeroLengthInPolicy = .ignore,
    vid: u16,
    pid: u16,
    serial_number: ?[:0]const u8 = null,
    interface_number: i32 = -1,
    in_endpoint: i32 = -1,
    out_endpoint: i32 = -1,
    backend: types.UsbBackend = .auto,
    android_fd: i32 = -1,
    open_timeout_ms: u32 = 0,
    ring_capacity: usize = 0,
    device_id: ?[:0]const u8 = null,
    configuration_value: ?u8 = null,
    alternate_setting: ?u8 = null,
    detach_kernel_driver: ?bool = null,

    pub fn toNative(self: UsbEndpoint) c.allblue_usb_open_opts_t {
        return .{
            .struct_size = @sizeOf(c.allblue_usb_open_opts_t),
            .zero_length_in_policy = @intFromEnum(self.zero_length_in_policy),
            .device_id = if (self.device_id) |s| s.ptr else null,
            .has_configuration_value = @intFromBool(self.configuration_value != null),
            .configuration_value = self.configuration_value orelse 0,
            .has_alternate_setting = @intFromBool(self.alternate_setting != null),
            .alternate_setting = self.alternate_setting orelse 0,
            .detach_kernel_driver = if (self.detach_kernel_driver) |detach| (if (detach) @as(i8, 1) else -1) else 0,
            .vid = self.vid,
            .pid = self.pid,
            .serial_number = if (self.serial_number) |s| s.ptr else null,
            .interface_number = self.interface_number,
            .in_endpoint = self.in_endpoint,
            .out_endpoint = self.out_endpoint,
            .backend = @intFromEnum(self.backend),
            .android_fd = self.android_fd,
            .open_timeout_ms = self.open_timeout_ms,
            .ring_capacity = self.ring_capacity,
        };
    }
};

pub const SerialEndpoint = struct {
    open_options: @import("open_options.zig").OpenOptions = .{},
    path: [:0]const u8,
    baud_rate: u32 = 115200,
    data_bits: u8 = 8,
    parity: types.SerialParity = .none,
    stop_bits: u8 = 1,
    flow_control: types.SerialFlowControl = .none,
    android_fd: i32 = -1,
    vid: u16 = 0,
    pid: u16 = 0,
    ring_capacity: usize = 0,

    pub fn toNative(self: SerialEndpoint) c.allblue_serial_open_opts_t {
        return .{
            .struct_size = @sizeOf(c.allblue_serial_open_opts_t),
            .path = self.path.ptr,
            .baud_rate = self.baud_rate,
            .data_bits = self.data_bits,
            .parity = @intFromEnum(self.parity),
            .stop_bits = self.stop_bits,
            .flow_control = @intFromEnum(self.flow_control),
            .android_fd = self.android_fd,
            .vid = self.vid,
            .pid = self.pid,
            .ring_capacity = self.ring_capacity,
        };
    }
};

pub const Endpoint = union(enum) {
    tcp: @import("net.zig").TcpEndpoint,
    udp: @import("net.zig").UdpEndpoint,
    custom: @import("custom.zig").Endpoint,
    ble: BleEndpoint,
    classic: ClassicEndpoint,
    usb: UsbEndpoint,
    serial: SerialEndpoint,

    pub fn open(self: Endpoint) errors.Error!Channel {
        var handle: ?*c.allblue_channel_t = null;
        const status = switch (self) {
            .custom => |ep| ep.open(&handle),
            .tcp => |ep| ep.open(&handle),
            .udp => |ep| ep.open(&handle),
            .ble => |ep| blk: {
                if (ep.preferred_mtu) |n| if (n < 23 or n > 517) return error.InvalidArg;
                break :blk ep.open_options.open(1, &ep.toNative(), &handle);
            },
            .classic => |ep| blk: {
                if (ep.rfcomm_channel) |channel| {
                    if (channel < 1 or channel > 30) return error.InvalidArg;
                }
                break :blk ep.open_options.open(2, &ep.toNative(), &handle);
            },
            .usb => |ep| ep.open_options.open(3, &ep.toNative(), &handle),
            .serial => |ep| ep.open_options.open(4, &ep.toNative(), &handle),
        };
        try errors.check(status);
        return .{ .raw = handle.?, .has_ble = self == .ble or (self == .custom and self.custom.driver.gatt != null) };
    }
};

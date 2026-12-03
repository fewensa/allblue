pub const WriteMode = enum(i32) { default, single_packet, chunked, ivt_ff03, custom_flow = 1000 };
pub const BleProfile = enum(i32) { auto, ivt_ff00, fsc_uart, custom = 1000 };
pub const Transport = enum(i32) { all, ble, classic, usb, serial, net };
pub const ConnectionState = enum(i32) { connecting, connected, disconnecting, disconnected };
pub const UsbBackend = enum(i32) { auto, usb_print, win_usb, libusb };
pub const WriteWithResponse = enum(i32) { auto = -1, without_response = 0, with_response = 1 };
pub const SerialParity = enum(u8) { none, odd, even };
pub const SerialFlowControl = enum(u8) { none, rts_cts, xon_xoff };

pub const BleServiceSelectionOrder = enum { auto, declaration_order };

pub const ZeroLengthInPolicy = enum { ignore, emit_empty_packet, close_stream };

pub const OverflowPolicy = enum { default, block, drop_oldest, drop_newest };

pub const PacketKind = enum { data, flow_control };

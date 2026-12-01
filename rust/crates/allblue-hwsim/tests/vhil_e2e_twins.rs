use allblue_core::{
    Channel, ChannelConfig, CustomFlowConfig, Error, ErrorCode, FlowController, FlowDecision,
    InboundSink, RawDriver, Transport, WriteMode,
};
use allblue_hid::{ALLBlueHidDevice, HidResult, HidTransport};
use allblue_hwsim::twins::*;
use std::any::Any;
use std::io::{Read, Write};
use std::process::{Command, Stdio};
use std::sync::{Arc, Mutex, PoisonError};
use std::time::Duration;

type TestResult = Result<(), Box<dyn std::error::Error>>;
const LIMIT: Duration = Duration::from_secs(2);

struct PacketDriver<F> {
    transfer: Mutex<F>,
    sink: Arc<dyn InboundSink>,
}

impl<F> RawDriver for PacketDriver<F>
where
    F: FnMut(&[u8], &dyn InboundSink) -> TwinResult<()> + Send + 'static,
{
    fn transport(&self) -> Option<Transport> {
        None
    }
    fn max_packet_size(&self) -> usize {
        20
    }
    fn is_write_ready(&self) -> bool {
        true
    }
    fn write_packet(&self, bytes: &[u8]) -> allblue_core::Result<usize> {
        (self.transfer.lock().unwrap_or_else(PoisonError::into_inner))(bytes, self.sink.as_ref())
            .map_err(|e| Error::new(ErrorCode::Io, e.to_string()))?;
        Ok(bytes.len())
    }
    fn close(&self) -> allblue_core::Result<()> {
        Ok(())
    }
    fn as_any(&self) -> &dyn Any {
        self
    }
}

fn deliver(frames: Vec<GattNotification>, sink: &dyn InboundSink) {
    for frame in frames {
        match frame.characteristic_uuid {
            IVT_FLOW_UUID | CUSTOM_FLOW_CTRL_UUID => sink.push_flow_control(&frame.payload),
            _ => sink.push_data(&frame.payload),
        }
    }
}

fn round_trip(
    config: ChannelConfig,
    initial: Vec<GattNotification>,
    transfer: impl FnMut(&[u8], &dyn InboundSink) -> TwinResult<()> + Send + 'static,
) -> TestResult {
    let channel = Channel::open_with(
        ChannelConfig {
            write_stall_timeout: Some(LIMIT),
            ..config
        },
        |sink| {
            deliver(initial, sink.as_ref());
            Ok(Box::new(PacketDriver {
                transfer: Mutex::new(transfer),
                sink,
            }))
        },
    )?;
    let watch = channel.watch();
    let payload: Vec<_> = (0..=255).collect();
    channel.write(&payload, WriteMode::Default)?;
    let mut buffer = [0; 256];
    channel.read_exact(&mut buffer, LIMIT)?;
    assert_eq!(buffer.as_slice(), payload);
    assert_eq!(watch.try_read(&mut buffer)?, payload.len());
    assert_eq!(buffer.as_slice(), payload);
    channel.close()?;
    Ok(())
}

struct CustomCredits;
impl FlowController for CustomCredits {
    fn parse_flow_packet(&self, packet: &[u8]) -> FlowDecision {
        decode_custom_flow_frame(packet).map_or_else(FlowDecision::default, |(credits, mtu)| {
            FlowDecision {
                credit_delta: i32::from(credits),
                new_mtu: Some(usize::from(mtu)),
            }
        })
    }
}

#[test]
fn ble_profiles_feed_channel_flow_control_and_both_readers() -> TestResult {
    let mut ivt = IvtFf00WithFf03Twin::new(IvtFf03Config {
        strict_cccd_order: true,
        ..Default::default()
    });
    ivt.set_echo_on_ff01(true);
    ivt.write_cccd(IVT_FLOW_UUID, CCCD_NOTIFY_ENABLE)?;
    ivt.write_cccd(IVT_NOTIFY_UUID, CCCD_NOTIFY_ENABLE)?;
    round_trip(
        ChannelConfig {
            write_mode: WriteMode::IvtFf03,
            ..Default::default()
        },
        ivt.drain_notifications(),
        move |data, sink| {
            ivt.write_ff02(data)?;
            deliver(ivt.drain_notifications(), sink);
            Ok(())
        },
    )?;

    let mut plain = IvtFf00NoFf03Twin::new("stream", [0; 6], MacByteOrder::BigEndian, 23);
    plain.set_echo_on_ff01(true);
    plain.write_cccd(IVT_NOTIFY_UUID, CCCD_NOTIFY_ENABLE)?;
    round_trip(Default::default(), vec![], move |data, sink| {
        plain.write_ff02(data)?;
        deliver(plain.drain_notifications(), sink);
        Ok(())
    })?;

    let mut fsc = FscUartTwin::new(FscLayout::SplitTxRx);
    fsc.set_echo_enabled(true);
    fsc.write_cccd(FSC_NOTIFY_UUID, CCCD_NOTIFY_ENABLE)?;
    round_trip(Default::default(), vec![], move |data, sink| {
        fsc.write_characteristic(FSC_WRITE_UUID, data)?;
        deliver(fsc.drain_notifications(), sink);
        Ok(())
    })?;

    let mut custom = CustomFlow1000Twin::new(1, 20);
    custom.set_echo_enabled(true);
    custom.write_cccd(CUSTOM_FLOW_CTRL_UUID, CCCD_NOTIFY_ENABLE)?;
    custom.write_cccd(CUSTOM_FLOW_NOTIFY_UUID, CCCD_NOTIFY_ENABLE)?;
    let config = ChannelConfig {
        write_mode: WriteMode::CustomFlow,
        custom_flow: Some(CustomFlowConfig {
            initial_credits: 0,
            initial_mtu: None,
            controller: Arc::new(CustomCredits),
        }),
        ..Default::default()
    };
    round_trip(config, custom.drain_notifications(), move |data, sink| {
        custom.write_data(data)?;
        custom.emit_flow_update(1, 20)?;
        deliver(custom.drain_notifications(), sink);
        Ok(())
    })
}

#[test]
fn usb_printer_and_vendor_endpoints_feed_channel() -> TestResult {
    let mut printer = UsbPrinter0x07Twin::new("printer");
    printer.set_echo_enabled(true);
    round_trip(Default::default(), vec![], move |data, sink| {
        printer.bulk_out(DEFAULT_PRINTER_EP_OUT, data)?;
        sink.push_data(&printer.bulk_in(DEFAULT_PRINTER_EP_IN, data.len())?);
        Ok(())
    })?;
    let mut vendor = UsbVendor0xFFTwin::new("vendor");
    vendor.claim_interface(1)?;
    vendor.set_echo_pair(2, 0x82);
    round_trip(Default::default(), vec![], move |data, sink| {
        vendor.bulk_out(2, data)?;
        sink.push_data(&vendor.bulk_in(0x82, data.len())?);
        Ok(())
    })
}

#[test]
fn serial_chip_streams_feed_channel_without_status_headers() -> TestResult {
    let mut ftdi = FtdiChipTwin::new("serial");
    round_trip(Default::default(), vec![], move |data, sink| {
        ftdi.bulk_out(data)?;
        let packet = ftdi.bulk_in_packet()?;
        assert_eq!(&packet[..2], &FTDI_DEFAULT_MODEM_STATUS);
        sink.push_data(&packet[2..]);
        Ok(())
    })?;
    macro_rules! serial_echo {
        ($twin:ty) => {{
            let mut twin = <$twin>::new("serial");
            round_trip(Default::default(), vec![], move |data, sink| {
                twin.bulk_out(data)?;
                sink.push_data(&twin.bulk_in(data.len())?);
                Ok(())
            })?;
        }};
    }
    serial_echo!(Cp210xChipTwin);
    serial_echo!(Ch340ChipTwin);
    serial_echo!(CdcAcmChipTwin);
    Ok(())
}

enum HidTwin {
    Numbered(HidNumberedTwin),
    Unnumbered(HidUnnumbered0x00Twin),
}

struct HidWire(Mutex<HidTwin>);

impl HidWire {
    fn input(&self) -> TwinResult<Option<HidReportFrame>> {
        match &mut *self.0.lock().unwrap_or_else(PoisonError::into_inner) {
            HidTwin::Numbered(t) => t.pop_input_report_normalized(),
            HidTwin::Unnumbered(t) => t.pop_input_report_normalized(),
        }
    }
}

fn hid_error(error: TwinError) -> allblue_hid::HidError {
    std::io::Error::other(error.to_string()).into()
}

impl HidTransport for HidWire {
    fn output(&self, id: u8, data: &[u8]) -> HidResult<usize> {
        match &mut *self.0.lock().unwrap_or_else(PoisonError::into_inner) {
            HidTwin::Numbered(t) => {
                let wire = [&[id], data].concat();
                t.handle_output_report_wire(&wire)
            }
            HidTwin::Unnumbered(t) => {
                assert_eq!(id, 0);
                t.handle_output_report_wire(data)
            }
        }
        .map_err(hid_error)?;
        Ok(data.len())
    }
    fn send_feature(&self, id: u8, data: &[u8]) -> HidResult<()> {
        match &mut *self.0.lock().unwrap_or_else(PoisonError::into_inner) {
            HidTwin::Numbered(t) => t.set_feature_report(id, data),
            HidTwin::Unnumbered(t) => t.set_feature_report(id, data),
        }
        .map_err(hid_error)
    }
    fn get_feature(&self, id: u8, data: &mut [u8]) -> HidResult<usize> {
        let frame = match &*self.0.lock().unwrap_or_else(PoisonError::into_inner) {
            HidTwin::Numbered(t) => t.get_feature_report(id),
            HidTwin::Unnumbered(t) => t.get_feature_report(id),
        }
        .map_err(hid_error)?;
        assert_eq!(id, frame.report_id);
        let len = frame.payload.len();
        data[..len].copy_from_slice(&frame.payload);
        Ok(len)
    }
}

#[test]
fn hid_twins_preserve_report_ids_and_feature_payloads() -> TestResult {
    let mut numbered = HidNumberedTwin::new("numbered");
    numbered.set_echo_output_to_input(true);
    let mut plain = HidUnnumbered0x00Twin::new("unnumbered");
    plain.set_echo_output_to_input(true);
    for (twin, input, output, feature, in_len, out_len, feature_len) in [
        (HidTwin::Numbered(numbered), 1, 2, 5, 16, 32, 64),
        (HidTwin::Unnumbered(plain), 0, 0, 0, 64, 64, 32),
    ] {
        let wire = Arc::new(HidWire(Mutex::new(twin)));
        let (device, sink) = ALLBlueHidDevice::open_custom(wire.clone());
        let mut watch = device.watch_input_reports();
        let data: Vec<_> = (0..out_len as u8).collect();
        assert_eq!(device.write_output_report(output, &data)?, out_len);
        let reply = wire.input()?.ok_or("twin did not emit input")?;
        sink.input(reply.report_id, &reply.payload)?;
        let mut buf = [0; 64];
        assert_eq!(
            device.read_input_report(&mut buf, Some(LIMIT))?,
            (input, in_len)
        );
        assert_eq!(&buf[..in_len], &data[..in_len]);
        let frame = watch.next().ok_or("watch ended")?;
        assert_eq!(
            (frame.report_id, frame.payload.as_ref()),
            (input, &data[..in_len])
        );
        let feature_data = vec![0x5a; feature_len];
        device.send_feature_report(feature, &feature_data)?;
        assert_eq!(device.get_feature_report(feature, &mut buf)?, feature_len);
        assert_eq!(&buf[..feature_len], feature_data);
        device.close()?;
    }
    Ok(())
}

// A separate C ABI consumer drives the vtable. Its standard streams carry the
// actual command and reply across the boundary to the Rust RFCOMM peripheral.
const CUSTOM_CLIENT: &str = r#"
import ctypes as c
import json
import subprocess
import sys

# Cargo reports the artifact path for the active host and build layout.
build = subprocess.run([sys.argv[1], 'build', '--offline', '-p', 'allblue-ffi',
                        '--lib', '--no-default-features', '--message-format=json'],
                       stdout=subprocess.PIPE, text=True, check=True)
library, = (path for msg in map(json.loads, build.stdout.splitlines())
            if msg.get('reason') == 'compiler-artifact' and msg['target']['name'] == 'allblue_ffi'
            for path in msg['filenames'] if path.endswith(sys.argv[2]))
lib = c.CDLL(library)
ptr, size, status = c.c_void_p, c.c_size_t, c.c_int32
bind = c.CFUNCTYPE(None, ptr, ptr)
mtu = c.CFUNCTYPE(size, ptr)
ready = c.CFUNCTYPE(c.c_uint8, ptr)
write = c.CFUNCTYPE(status, ptr, ptr, size, c.POINTER(size))

class Driver(c.Structure):
    _fields_ = [('struct_size', c.c_uint32), ('ctx', ptr), ('bind', bind), ('mtu', mtu),
                ('ready', ready), ('write', write), ('close', ptr), ('destroy', ptr)]

def api(name, result, *args):
    fn = getattr(lib, 'allblue_' + name)
    fn.restype, fn.argtypes = result, args
    return fn

open_custom = api('open_custom', status, c.POINTER(Driver), size, status, c.POINTER(ptr))
send = api('channel_write', status, ptr, ptr, size, status)
read = api('channel_read_exact', status, ptr, ptr, size, c.c_uint32)
push = api('custom_sink_push_data', None, ptr, ptr, size)
free = api('channel_free', None, ptr)
free_sink = api('custom_sink_free', None, ptr)
sink, channel = ptr(), ptr()

def exchange(ctx, data, length, written):
    sys.stdout.buffer.write(c.string_at(data, length))
    sys.stdout.buffer.flush()
    reply = sys.stdin.buffer.read(4)
    if len(reply) != 4:
        return -9
    push(sink, reply, len(reply))
    written[0] = length
    return 0

table = Driver(c.sizeof(Driver), None, bind(lambda _, p: setattr(sink, 'value', p)),
               mtu(lambda _: 64), ready(lambda _: 1), write(exchange), None, None)
try:
    assert open_custom(c.byref(table), 1024, 1, c.byref(channel)) == 0
    assert send(channel, b'STAT?', 5, 1) == 0
    buf = c.create_string_buffer(4)
    assert read(channel, buf, 4, 2000) == 0
    assert buf.raw == bytes([0, 17, 128, 255])
finally:
    if channel:
        free(channel)
    if sink:
        free_sink(sink)
"#;

#[test]
fn classic_twin_answers_a_custom_driver_through_the_c_abi() -> TestResult {
    let mut twin = SppRfcommTwin::new("classic", [0; 6], 4);
    twin.connect(SPP_STANDARD_UUID)?;
    twin.set_mode(SppMode::FramedCommandReply { delimiter: b'?' });
    twin.register_command_reply(b"STAT?".to_vec(), vec![0, 17, 128, 255]);
    let python = if cfg!(windows) { "python" } else { "python3" };
    let mut client = Command::new(python)
        .args(["-I", "-c", CUSTOM_CLIENT])
        .args([env!("CARGO"), std::env::consts::DLL_SUFFIX])
        .current_dir(env!("CARGO_MANIFEST_DIR"))
        .env("CARGO_BUILD_JOBS", "4")
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .spawn()?;
    let mut command = [0; 5];
    let exchange = (|| -> TestResult {
        client
            .stdout
            .take()
            .ok_or("missing client output")?
            .read_exact(&mut command)?;
        assert_eq!(twin.write_from_host(&command)?, command.len());
        let reply = twin.read_to_host(4)?;
        client
            .stdin
            .take()
            .ok_or("missing client input")?
            .write_all(&reply)?;
        Ok(())
    })();
    drop(client.stdin.take());
    let status = client.wait()?;
    exchange?;
    assert!(status.success(), "C ABI client exited with {status}");
    assert_eq!(twin.received_from_host(), b"STAT?");
    Ok(())
}

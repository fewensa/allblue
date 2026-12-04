use super::*;
use std::ffi::c_void;

extern "C" fn parse(_: *const u8, len: usize, delta: *mut i32, mtu: *mut i32, _: *mut c_void) {
    // SAFETY: the parser trampoline supplies two distinct writable integers.
    unsafe {
        *delta = len as i32;
        *mtu = 42;
    }
}

#[test]
fn custom_endpoint_owns_uuids_and_drains_its_parser() -> Result<()> {
    let flow = allblue_custom_flow_t {
        struct_size: size_of::<allblue_custom_flow_t>() as u32,
        initial_credits: 4,
        initial_mtu: 5,
        parse_fn: Some(parse),
        user_data: std::ptr::null_mut(),
    };
    let opts = allblue_ble_open_opts_t {
        struct_size: size_of::<allblue_ble_open_opts_t>() as u32,
        device_id: c"device".as_ptr(),
        profile: 1000,
        write_mode: 1000,
        write_with_response: 1,
        service_uuid: c"abcd".as_ptr(),
        write_uuid: c"1234".as_ptr(),
        flow_uuid: c"5678".as_ptr(),
        notify_uuid: std::ptr::null(),
        override_chunk_size: 20,
        custom_flow: &flow,
        connect_timeout_ms: 750,
        ring_capacity: 1024,
        preferred_mtu: 185,
        ivt_fallback_on_credit_timeout: 1,
        write_stall_timeout_ms: 20,
        profile_candidates: std::ptr::null(),
        profile_candidate_count: 0,
        inter_chunk_delay_ms: 0,
        service_selection_order: 0,
    };
    for profile in [0, 1000] {
        let service_only = allblue_ble_open_opts_t {
            profile,
            write_uuid: std::ptr::null(),
            ..opts
        };
        // SAFETY: the descriptor borrows the same live strings and parser as opts.
        let (scoped, parsers) = unsafe { endpoint(service_only)? };
        assert_eq!(scoped.service_uuid, Some("abcd".parse()?));
        assert_eq!(scoped.write_property, WritePropertyMode::WithResponse);
        assert_eq!(scoped.flow_uuid, Some("5678".parse()?));
        parsers.close();
    }
    // SAFETY: the descriptor and all strings outlive conversion and the synchronous parser calls.
    let (ep, parsers) = unsafe { endpoint(opts)? };
    assert_eq!(ep.preferred_mtu, Some(185));
    assert!(ep.channel.ivt_fallback_on_credit_timeout);
    assert_eq!(
        ep.channel.write_stall_timeout,
        Some(Duration::from_millis(20))
    );
    assert_eq!(ep.profile, BleProfile::Custom);
    let custom = ep
        .custom_profile
        .ok_or_else(|| invalid("Missing profile"))?;
    assert_eq!(custom.service_uuid, "abcd".parse()?);
    assert_eq!(custom.write_property, WritePropertyMode::WithResponse);
    assert_eq!(ep.channel.write_mode, allblue_core::WriteMode::CustomFlow);
    assert_eq!(ep.channel.override_chunk_size, Some(20));
    assert_eq!(ep.channel.ring_capacity, 1024);
    assert_eq!(ep.connect_timeout, Duration::from_millis(750));
    let flow = ep
        .channel
        .custom_flow
        .ok_or_else(|| invalid("Missing parser"))?;
    assert_eq!((flow.initial_credits, flow.initial_mtu), (4, Some(5)));
    let decision = flow.controller.parse_flow_packet(&[1, 2]);
    assert_eq!((decision.credit_delta, decision.new_mtu), (2, Some(42)));
    parsers.close();
    assert_eq!(flow.controller.parse_flow_packet(&[1]), Default::default());
    Ok(())
}

#[test]
fn gatt_read_returns_the_complete_value_or_required_capacity() -> Result<()> {
    use crate::channel::allblue_ble_read_characteristic;
    use allblue_ble::{
        backend::mock::{MockBleBackend, MockPeripheral},
        BleDetail, Characteristic, DiscoveredService, Uuid,
    };
    let service = Uuid::assigned(0xff00);
    let chr = Uuid::assigned(0xff02);
    let device = MockPeripheral::new(
        Advertisement {
            id: "one".into(),
            name: None,
            detail: BleDetail::default(),
        },
        vec![DiscoveredService {
            uuid: service,
            characteristics: vec![Characteristic {
                uuid: chr,
                properties: Characteristic::READ | Characteristic::WRITE,
            }],
        }],
    );
    let backend = MockBleBackend::new(device);
    let mut ep = BleEndpoint::new("one");
    ep.profile = BleProfile::Custom;
    ep.custom_profile = Some(CustomProfile {
        service_uuid: service,
        write_uuid: chr,
        notify_uuid: None,
        flow_uuid: None,
        write_property: WritePropertyMode::Auto,
    });
    let mut channel = ChannelHandle::new(BleChannelDriver::open(&backend, ep)?);
    let link = backend.last_connection().ok_or_else(Error::disconnected)?;
    link.set_read_value(service, chr, vec![7, 0, 9]);
    let mut data = [0; 3];
    for (cap, expected) in [(2, ErrorCode::PacketTooBig as i32), (3, 0)] {
        let mut count = 0;
        // SAFETY: this test holds the channel and all input/output storage through the call.
        let status = unsafe {
            allblue_ble_read_characteristic(
                &mut channel,
                c"ff00".as_ptr(),
                c"ff02".as_ptr(),
                data.as_mut_ptr(),
                cap,
                25,
                &mut count,
            )
        };
        assert_eq!(status, expected);
        assert_eq!(count, 3);
    }
    assert_eq!(data, [7, 0, 9]);
    Ok(())
}

use allblue_hwsim::twins::{
    HidNumberedTwin, HidReportFrame, HidUnnumbered0x00Twin, TwinError, HID_DEFAULT_USAGE,
    HID_NUMBERED_FEATURE_ID, HID_NUMBERED_FEATURE_LEN, HID_NUMBERED_INPUT_ID,
    HID_NUMBERED_INPUT_LEN, HID_NUMBERED_OUTPUT_ID, HID_NUMBERED_OUTPUT_LEN,
    HID_UNNUMBERED_FEATURE_LEN, HID_UNNUMBERED_INPUT_LEN, HID_UNNUMBERED_OUTPUT_LEN,
    HID_VENDOR_USAGE_PAGE,
};
use std::collections::BTreeMap;

#[derive(Default)]
struct ParsedDescriptor {
    usage_page: u16,
    usage: u16,
    numbered: bool,
    max_bytes: [usize; 3],
    report_ids: Vec<u8>,
}

/// Validates HID report descriptor structure using the same USB HID 1.11 item rules
/// enforced by `allblue-hid`'s descriptor parser.
fn parse_hid_descriptor(mut bytes: &[u8]) -> Result<ParsedDescriptor, &'static str> {
    let mut out = ParsedDescriptor::default();
    let (mut page, mut size, mut count, mut id) = (0u32, 0usize, 0usize, 0u8);
    let mut first_usage = None;
    let mut app_seen = false;
    let mut depth = 0usize;
    let mut bits = BTreeMap::<(usize, u8), usize>::new();

    while let Some((&prefix, rest)) = bytes.split_first() {
        let len = [0, 1, 2, 4][(prefix & 3) as usize];
        let (data, tail) = rest.split_at_checked(len).ok_or("truncated item")?;
        bytes = tail;
        let mut raw = [0u8; 4];
        raw[..len].copy_from_slice(data);
        let value = u32::from_le_bytes(raw);
        match prefix & 0xFC {
            0x04 => page = value,
            0x74 => size = value as usize,
            0x94 => count = value as usize,
            0x84 => {
                id = u8::try_from(value).map_err(|_| "report id overflow")?;
                if id == 0 {
                    return Err("report id zero forbidden in descriptor");
                }
                out.numbered = true;
                out.report_ids.push(id);
            }
            0x08 if first_usage.is_none() => {
                first_usage = Some((page as u16, value as u16));
            }
            0xA0 => {
                if depth == 0 && value == 1 && !app_seen {
                    (out.usage_page, out.usage) = first_usage.unwrap_or_default();
                    app_seen = true;
                }
                depth += 1;
            }
            0xC0 => depth = depth.checked_sub(1).ok_or("unbalanced end collection")?,
            tag @ (0x80 | 0x90 | 0xB0) => {
                let kind = match tag {
                    0x80 => 0,
                    0x90 => 1,
                    _ => 2,
                };
                let entry = bits.entry((kind, id)).or_default();
                *entry += size * count;
                out.max_bytes[kind] = out.max_bytes[kind].max(entry.div_ceil(8));
            }
            _ => {}
        }
        if prefix & 0x0C == 0 {
            first_usage = None;
        }
    }
    if depth != 0 || bits.is_empty() {
        return Err("incomplete descriptor");
    }
    Ok(out)
}

#[test]
fn hid_unnumbered_0x00_descriptor_and_report_round_trip() -> Result<(), Box<dyn std::error::Error>>
{
    let mut twin = HidUnnumbered0x00Twin::new("SIM-HID-00");
    assert!(!twin.is_numbered());
    let parsed = parse_hid_descriptor(twin.report_descriptor())?;
    assert!(!parsed.numbered);
    assert!(parsed.report_ids.is_empty());
    assert_eq!(parsed.usage_page, HID_VENDOR_USAGE_PAGE);
    assert_eq!(parsed.usage, HID_DEFAULT_USAGE);
    assert_eq!(
        parsed.max_bytes,
        [
            HID_UNNUMBERED_INPUT_LEN,
            HID_UNNUMBERED_OUTPUT_LEN,
            HID_UNNUMBERED_FEATURE_LEN,
        ]
    );

    // Input report: wire has no leading 0x00, normalized carries report_id = 0x00
    assert_eq!(
        twin.queue_input_report(0x01, &[1, 2, 3]),
        Err(TwinError::InvalidReportId(0x01))
    );
    twin.queue_input_report(0x00, &[0xDE, 0xAD, 0xBE, 0xEF])?;
    let wire = twin
        .pop_input_report_wire()?
        .ok_or("expected queued wire input report")?;
    assert_eq!(wire.len(), 64);
    assert_eq!(&wire[..4], &[0xDE, 0xAD, 0xBE, 0xEF]);

    // Output report (both raw 64 B and [0x00, 64 B] prefixed) + echo to input
    twin.set_echo_output_to_input(true);
    let mut prefixed_out = vec![0x00];
    prefixed_out.extend_from_slice(&[0x5A; 64]);
    let frame = twin.handle_output_report_wire(&prefixed_out)?;
    assert_eq!(
        frame,
        HidReportFrame {
            report_id: 0x00,
            payload: vec![0x5A; 64],
        }
    );
    let echoed = twin
        .pop_input_report_normalized()?
        .ok_or("expected echoed input report")?;
    assert_eq!(echoed.report_id, 0x00);
    assert_eq!(echoed.payload, vec![0x5A; 64]);

    // Feature report SET/GET
    twin.handle_set_feature_wire(&[0x42; 12])?;
    let feat_wire = twin.handle_get_feature_wire(0x00)?;
    assert_eq!(feat_wire.len(), 32);
    assert_eq!(&feat_wire[..12], &[0x42; 12]);
    assert_eq!(&feat_wire[12..], &[0x00; 20]);

    twin.inject_disconnect();
    assert_eq!(twin.pop_input_report_wire(), Err(TwinError::Disconnected));
    Ok(())
}

#[test]
fn hid_numbered_0x01_0x02_0x05_descriptor_and_report_round_trip(
) -> Result<(), Box<dyn std::error::Error>> {
    let mut twin = HidNumberedTwin::new("SIM-HID-NUM");
    assert!(twin.is_numbered());
    let parsed = parse_hid_descriptor(twin.report_descriptor())?;
    assert!(parsed.numbered);
    assert_eq!(
        parsed.report_ids,
        vec![
            HID_NUMBERED_INPUT_ID,
            HID_NUMBERED_OUTPUT_ID,
            HID_NUMBERED_FEATURE_ID,
        ]
    );
    assert_eq!(parsed.usage_page, HID_VENDOR_USAGE_PAGE);
    assert_eq!(parsed.usage, HID_DEFAULT_USAGE);
    assert_eq!(
        parsed.max_bytes,
        [
            HID_NUMBERED_INPUT_LEN,
            HID_NUMBERED_OUTPUT_LEN,
            HID_NUMBERED_FEATURE_LEN,
        ]
    );

    // Input report ID 0x01 (16 B payload => 17 B wire packet)
    assert_eq!(
        twin.queue_input_report(0x02, &[1, 2]),
        Err(TwinError::InvalidReportId(0x02))
    );
    assert_eq!(
        twin.queue_input_report(0x01, &[0xAA; 17]),
        Err(TwinError::PacketTooBig { len: 17, max: 16 })
    );
    twin.queue_input_report(0x01, &[0x11, 0x22, 0x33])?;
    let wire_in = twin
        .pop_input_report_wire()?
        .ok_or("expected numbered wire input report")?;
    assert_eq!(wire_in.len(), 17);
    assert_eq!(wire_in[0], 0x01);
    assert_eq!(&wire_in[1..4], &[0x11, 0x22, 0x33]);

    // Output report ID 0x02 (32 B payload)
    twin.set_echo_output_to_input(true);
    assert_eq!(
        twin.handle_output_report_wire(&[0x01, 0x00]),
        Err(TwinError::InvalidReportId(0x01))
    );
    let mut out_wire = vec![0x02];
    out_wire.extend_from_slice(&[0x7E; 32]);
    let out_frame = twin.handle_output_report_wire(&out_wire)?;
    assert_eq!(out_frame.report_id, 0x02);
    assert_eq!(out_frame.payload, vec![0x7E; 32]);
    let echoed = twin
        .pop_input_report_normalized()?
        .ok_or("expected echoed numbered input report")?;
    assert_eq!(echoed.report_id, 0x01);
    assert_eq!(echoed.payload, vec![0x7E; 16]);

    // Feature report ID 0x05 (64 B payload => 65 B wire buffer)
    assert_eq!(
        twin.handle_set_feature_wire(&[0x01, 0xFF]),
        Err(TwinError::InvalidReportId(0x01))
    );
    let mut set_feat = vec![0x05];
    set_feat.extend_from_slice(&[0xC3; 64]);
    twin.handle_set_feature_wire(&set_feat)?;
    let get_feat = twin.handle_get_feature_wire(0x05)?;
    assert_eq!(get_feat.len(), 65);
    assert_eq!(get_feat[0], 0x05);
    assert_eq!(&get_feat[1..], &[0xC3; 64]);

    twin.inject_disconnect();
    assert_eq!(
        twin.handle_get_feature_wire(0x05),
        Err(TwinError::Disconnected)
    );
    Ok(())
}

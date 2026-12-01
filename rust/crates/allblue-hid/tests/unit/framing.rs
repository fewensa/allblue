use super::*;

#[test]
fn native_frames_preserve_payload_and_use_the_correct_id_prefix() -> HidResult<()> {
    for id in [0, 2, 255] {
        let data = [id, 0x85, 0];
        assert_eq!(padded(6, id, &data)?, [id, id, 0x85, 0, 0, 0]);
        assert_eq!(padded(1, id, &[])?, [id]);
        let raw = numbered(id, &data);
        assert_eq!(&raw[usize::from(id != 0)..], data);
        if id != 0 {
            assert_eq!(raw[0], id);
        }
        assert_eq!(numbered(id, &[]).len(), usize::from(id != 0));
    }
    assert!(matches!(padded(0, 0, &[]), Err(e) if e.code == HidErrorCode::Unsupported));
    assert!(matches!(padded(4, 2, &[0; 4]), Err(e) if e.code == HidErrorCode::PacketTooBig));
    Ok(())
}

#![cfg(any(target_os = "android", feature = "jni"))]

use allblue_pal::jni_ext::JavaVmSlot;

#[test]
fn attachment_requires_registration() {
    assert!(JavaVmSlot::new().attach().is_err());
}

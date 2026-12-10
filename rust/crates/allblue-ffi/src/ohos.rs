use allblue_pal::ohos::{self, HostVTable};

/// Register the process-lifetime HarmonyOS host callbacks for this library.
///
/// # Safety
/// See the table and callback lifetime requirements in allblue_ohos.h.
#[no_mangle]
pub unsafe extern "C" fn allblue_ohos_register_host(host: *const HostVTable) -> i32 {
    // SAFETY: the C caller supplies the documented table prefix and callback lifetime.
    unsafe { ohos::register(host) }
}

#[cfg(test)]
mod tests {
    use super::*;
    use allblue_pal::ohos::{testing, Op, Request};

    #[test]
    fn c_registration_rejects_invalid_prefixes_and_copies_the_table() -> ohos::Result<()> {
        let mut table = testing::table(|call| {
            if call.request.operation == Op::Probe as u32 {
                testing::Response::value(17)
            } else {
                testing::Response::error(ohos::ErrorCode::Permission)
            }
        });
        // SAFETY: null is accepted as invalid, and the shorter prefix contains a size field.
        unsafe {
            assert_eq!(allblue_ohos_register_host(std::ptr::null()), -1);
            let short = size_of::<usize>();
            assert_eq!(allblue_ohos_register_host((&raw const short).cast()), -1);
            table.abi_version = 2;
            assert_eq!(allblue_ohos_register_host(&table), -7);
            table.abi_version = 1;
            assert_eq!(allblue_ohos_register_host(&table), 0);
            assert_eq!(allblue_ohos_register_host(&table), -8);
        }
        let host = ohos::host()?;
        assert_eq!(host.capabilities()?, 17);
        assert_eq!(
            host.call(Op::Access, Request::default())
                .err()
                .map(|e| e.code() as i32),
            Some(-3)
        );
        Ok(())
    }
}

//! iOS system DNS-SD. Each outstanding browse or resolve owns its callback context.

mod browse;
#[cfg(target_os = "ios")]
mod native;
#[cfg(target_os = "ios")]
pub(super) use native::prepare;

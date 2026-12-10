#[cfg(any(test, target_env = "ohos"))]
mod host;

#[cfg(target_env = "ohos")]
mod registration;

use super::{platform, watch::Observation, WifiHotspotStateWatch};
use crate::NetworkBinding;
use allblue_core::{Error, ErrorCode, Result};
use std::{net::IpAddr, sync::Arc, time::Duration};
#[derive(Clone, Debug, Eq, PartialEq)]
pub enum SsidMatch {
    Exact(String),
    Prefix(String),
}
impl SsidMatch {
    pub fn text(&self) -> &str {
        match self {
            Self::Exact(s) | Self::Prefix(s) => s,
        }
    }
    pub fn matches(&self, ssid: &str) -> bool {
        match self {
            Self::Exact(s) => s == ssid,
            Self::Prefix(s) => ssid.starts_with(s),
        }
    }
}
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum WifiSecurity {
    Open,
    Wpa2Personal,
    Wpa3Personal,
    Unsupported = 3,
}
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
#[repr(u8)]
pub enum WifiBand {
    #[default]
    Unknown,
    Band2Ghz,
    Band5Ghz,
    Band6Ghz,
}

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct WifiRadioInfo {
    pub bssid: Option<String>,
    pub rssi_dbm: Option<i16>,
    pub frequency_mhz: Option<u32>,
    pub seen_timestamp_ms: Option<u64>,
}
impl WifiRadioInfo {
    pub fn band(&self) -> WifiBand {
        match self.frequency_mhz {
            Some(2400..=2500) => WifiBand::Band2Ghz,
            Some(4900..=5900) => WifiBand::Band5Ghz,
            Some(5925..=7125) => WifiBand::Band6Ghz,
            _ => WifiBand::Unknown,
        }
    }
}

#[derive(Clone, Debug)]
pub struct WifiAccessPoint {
    pub radio: WifiRadioInfo,
    pub ssid: String,
    pub security: WifiSecurity,
}
/// One-shot cancellation shared by the caller and any pending join.
#[derive(Clone, Default)]
pub struct WifiJoinCancellation(std::sync::Arc<std::sync::atomic::AtomicBool>);
impl WifiJoinCancellation {
    pub fn cancel(&self) {
        self.0.store(true, std::sync::atomic::Ordering::Release);
    }
    pub fn is_cancelled(&self) -> bool {
        self.0.load(std::sync::atomic::Ordering::Acquire)
    }
    pub(crate) fn check(&self) -> Result<()> {
        if self.is_cancelled() {
            Err(Error::cancelled("Wi-Fi join cancelled"))
        } else {
            Ok(())
        }
    }
}

#[derive(Clone)]
pub struct WifiHotspotConfig {
    pub cancellation: Option<WifiJoinCancellation>,
    pub ssid: SsidMatch,
    pub passphrase: Option<String>,
    pub security: WifiSecurity,
    pub join_once: bool,
    pub timeout: Duration,
}
impl std::fmt::Debug for WifiHotspotConfig {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("WifiHotspotConfig")
            .field("ssid", &self.ssid)
            .field("security", &self.security)
            .field("join_once", &self.join_once)
            .field("timeout", &self.timeout)
            .finish_non_exhaustive()
    }
}
impl WifiHotspotConfig {
    pub fn new(ssid: SsidMatch) -> Self {
        Self {
            ssid,
            passphrase: None,
            cancellation: None,
            security: WifiSecurity::Open,
            join_once: true,
            timeout: Duration::from_secs(30),
        }
    }
}
#[derive(Clone, Debug)]
pub struct WifiHotspotInfo {
    pub radio: WifiRadioInfo,
    pub ssid: String,
    pub local_ip: IpAddr,
    pub prefix_len: u8,
    pub gateway_ip: Option<IpAddr>,
    pub binding: NetworkBinding,
}
pub struct WifiHotspotSession {
    #[cfg(target_os = "android")]
    pub(super) framework_session: Option<i32>,
    observation: Arc<Observation>,
    info: WifiHotspotInfo,
    release: Option<Box<dyn FnMut(bool) -> Result<()> + Send>>,
}
impl WifiHotspotSession {
    pub(super) fn new(
        info: WifiHotspotInfo,
        mut release: impl FnMut() -> Result<()> + Send + 'static,
    ) -> Self {
        Self::with_rollback(info, move |_| release())
    }
    pub(super) fn with_rollback(
        info: WifiHotspotInfo,
        release: impl FnMut(bool) -> Result<()> + Send + 'static,
    ) -> Self {
        let original = info.clone();
        Self {
            observation: Arc::new(Observation::new(
                info.clone(),
                Box::new(move |cancel| platform::selected(&original, cancel)),
            )),
            info,
            release: Some(Box::new(release)),
            #[cfg(target_os = "android")]
            framework_session: None,
        }
    }
    pub fn info(&self) -> &WifiHotspotInfo {
        &self.info
    }
    #[cfg(any(target_os = "android", test))]
    pub(super) fn set_observer(&mut self, source: super::watch::Observer) {
        self.observation = Arc::new(Observation::new(self.info.clone(), source));
    }
    pub(super) fn observe(&self, cancel: &WifiJoinCancellation) -> Result<Option<WifiHotspotInfo>> {
        (self.observation.source)(cancel)
    }
    /// Observe this session's original association without opening a channel or changing routing.
    pub fn watch_state(&self) -> Result<WifiHotspotStateWatch> {
        self.observation.subscribe()
    }
    pub(super) fn publish(
        mut self,
        cancel: Option<&WifiJoinCancellation>,
        notify: impl FnOnce(&WifiHotspotInfo) -> Result<()>,
    ) -> Result<Self> {
        let check = || cancel.map_or(Ok(()), WifiJoinCancellation::check);
        check()
            .and_then(|()| notify(self.info()))
            .and_then(|()| check())
            .inspect_err(|_| {
                let _ = self.finish(true);
            })?;
        Ok(self)
    }
    pub fn close(&mut self) -> Result<()> {
        self.finish(false)
    }
    pub(super) fn finish(&mut self, rollback: bool) -> Result<()> {
        self.observation.close();
        if let Some(f) = self.release.as_mut() {
            f(rollback)?;
            self.release = None
        }
        Ok(())
    }
}
impl Drop for WifiHotspotSession {
    fn drop(&mut self) {
        let _ = self.close();
    }
}
pub struct WifiHotspot;
impl WifiHotspot {
    pub fn scan_access_points(timeout: Duration) -> Result<Vec<WifiAccessPoint>> {
        platform::scan(timeout)
    }
    pub fn current_network() -> Result<Option<WifiHotspotInfo>> {
        platform::current()
    }
    pub fn connect(cfg: WifiHotspotConfig) -> Result<WifiHotspotSession> {
        Self::connect_with_info(cfg, |_| Ok(()))
    }

    /// Keep a join provisional until the binding has copied its network information.
    #[doc(hidden)]
    pub fn connect_with_info(
        cfg: WifiHotspotConfig,
        notify: impl FnOnce(&WifiHotspotInfo) -> Result<()>,
    ) -> Result<WifiHotspotSession> {
        cfg.validate()?;
        let cancel = cfg.cancellation.clone();
        platform::connect(cfg)?.publish(cancel.as_ref(), notify)
    }
}
impl WifiHotspotConfig {
    pub(super) fn validate(&self) -> Result<()> {
        let cfg = self;
        if cfg.ssid.text().is_empty()
            || cfg.ssid.text().len() > 32
            || cfg.ssid.text().contains('\0')
            || cfg.timeout.is_zero()
        {
            return Err(Error::new(
                ErrorCode::InvalidArg,
                "Invalid SSID or association timeout",
            ));
        }
        match (cfg.security, cfg.passphrase.as_deref()) {
            (WifiSecurity::Unsupported, _) => {
                return Err(Error::new(
                    ErrorCode::Unsupported,
                    "Unsupported Wi-Fi security",
                ))
            }
            (WifiSecurity::Open, None) => (),
            (WifiSecurity::Wpa2Personal | WifiSecurity::Wpa3Personal, Some(s))
                if (8..=63).contains(&s.len()) && !s.contains(['\n', '\r', '\0']) => {}
            _ => {
                return Err(Error::new(
                    ErrorCode::InvalidArg,
                    "Invalid hotspot credentials",
                ))
            }
        }
        if let Some(cancel) = &cfg.cancellation {
            cancel.check()?;
        }
        Ok(())
    }
}
#[cfg(not(any(target_os = "android", target_env = "ohos")))]
pub(super) fn info(ssid: String, bind: NetworkBinding) -> Result<WifiHotspotInfo> {
    let i =
        crate::discovery::interfaces::selected(&bind, true).map_err(crate::socket_sys::error)?;
    #[cfg(windows)]
    let gateway_ip = i.gateway;
    #[cfg(unix)]
    let gateway_ip =
        crate::discovery::interfaces::routes::gateway(i.binding.interface_index.unwrap_or(0))
            .map_err(crate::socket_sys::error)?;
    Ok(WifiHotspotInfo {
        radio: WifiRadioInfo::default(),
        ssid,
        local_ip: i
            .binding
            .local_ip
            .ok_or_else(|| Error::new(ErrorCode::NotFound, "No local address"))?,
        prefix_len: i.prefix_len,
        gateway_ip,
        binding: i.binding,
    })
}

impl std::ops::Deref for WifiAccessPoint {
    type Target = WifiRadioInfo;
    fn deref(&self) -> &WifiRadioInfo {
        &self.radio
    }
}

impl std::ops::Deref for WifiHotspotInfo {
    type Target = WifiRadioInfo;
    fn deref(&self) -> &WifiRadioInfo {
        &self.radio
    }
}

use super::platform;
use crate::NetworkBinding;
use allblue_core::{Error, ErrorCode, Result};
use std::{net::IpAddr, time::Duration};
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
}
#[derive(Clone, Debug)]
pub struct WifiAccessPoint {
    pub ssid: String,
    pub security: WifiSecurity,
}
pub struct WifiHotspotConfig {
    pub ssid: SsidMatch,
    pub passphrase: Option<String>,
    pub security: WifiSecurity,
    pub join_once: bool,
    pub timeout: Duration,
}
impl WifiHotspotConfig {
    pub fn new(ssid: SsidMatch) -> Self {
        Self {
            ssid,
            passphrase: None,
            security: WifiSecurity::Open,
            join_once: true,
            timeout: Duration::from_secs(30),
        }
    }
}
#[derive(Clone, Debug)]
pub struct WifiHotspotInfo {
    pub ssid: String,
    pub local_ip: IpAddr,
    pub prefix_len: u8,
    pub gateway_ip: Option<IpAddr>,
    pub binding: NetworkBinding,
}
pub struct WifiHotspotSession {
    info: WifiHotspotInfo,
    release: Option<Box<dyn FnMut() -> Result<()> + Send>>,
}
impl WifiHotspotSession {
    pub(super) fn new(
        info: WifiHotspotInfo,
        release: impl FnMut() -> Result<()> + Send + 'static,
    ) -> Self {
        Self {
            info,
            release: Some(Box::new(release)),
        }
    }
    pub fn info(&self) -> &WifiHotspotInfo {
        &self.info
    }
    pub fn close(&mut self) -> Result<()> {
        if let Some(f) = self.release.as_mut() {
            f()?;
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
            (WifiSecurity::Open, None) => (),
            (WifiSecurity::Wpa2Personal | WifiSecurity::Wpa3Personal, Some(s))
                if (8..=63).contains(&s.len()) && !s.contains(['\n', '\r', '\0']) =>
            {
            }
            _ => {
                return Err(Error::new(
                    ErrorCode::InvalidArg,
                    "Invalid hotspot credentials",
                ))
            }
        }
        platform::connect(cfg)
    }
}
#[cfg(not(target_os = "android"))]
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

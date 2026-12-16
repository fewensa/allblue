use super::{types::info, *};
use crate::NetworkBinding;
use allblue_core::{Error, ErrorCode, Result};
use std::{
    ptr,
    time::{Duration, Instant},
};
use windows_sys::{
    core::GUID,
    Win32::{
        Foundation::HANDLE,
        NetworkManagement::{
            IpHelper::{ConvertInterfaceGuidToLuid, ConvertInterfaceLuidToIndex},
            WiFi::*,
        },
    },
};

#[path = "windows_scan.rs"]
mod scan_notification;

fn check(code: u32) -> Result<()> {
    if code == 0 {
        Ok(())
    } else {
        Err(crate::socket_sys::error(std::io::Error::from_raw_os_error(
            code as i32,
        )))
    }
}
struct Client(HANDLE);
impl Drop for Client {
    fn drop(&mut self) {
        // SAFETY: this handle came from WlanOpenHandle and is closed once.
        unsafe {
            WlanCloseHandle(self.0, ptr::null());
        }
    }
}
struct Buffer<T>(*mut T);
impl<T> Drop for Buffer<T> {
    fn drop(&mut self) {
        // SAFETY: this allocation was returned by the WLAN API and is released exactly once.
        unsafe { WlanFreeMemory(self.0.cast()) }
    }
}
fn client() -> Result<Client> {
    let mut version = 0;
    let mut h = ptr::null_mut();
    // SAFETY: both output parameters are valid for the call.
    check(unsafe { WlanOpenHandle(2, ptr::null(), &mut version, &mut h) })?;
    Ok(Client(h))
}
impl Client {
    fn interfaces(&self) -> Result<Vec<WLAN_INTERFACE_INFO>> {
        let mut list = ptr::null_mut();
        // SAFETY: the WLAN API fills an owned variable-length list; copy before freeing.
        unsafe {
            check(WlanEnumInterfaces(self.0, ptr::null(), &mut list))?;
            let list = Buffer(list);
            let p = list.0;
            Ok(std::slice::from_raw_parts(
                (*p).InterfaceInfo.as_ptr(),
                (*p).dwNumberOfItems as usize,
            )
            .to_vec())
        }
    }
    fn bss(&self, g: &GUID) -> Result<Vec<WLAN_BSS_ENTRY>> {
        let mut p = ptr::null_mut();
        // SAFETY: a null SSID requests all BSS entries. Copy before releasing the WLAN buffer.
        unsafe {
            check(WlanGetNetworkBssList(
                self.0,
                g,
                ptr::null(),
                dot11_BSS_type_any,
                0,
                ptr::null(),
                &mut p,
            ))?;
            let list = Buffer(p);
            Ok(std::slice::from_raw_parts(
                (*list.0).wlanBssEntries.as_ptr(),
                (*list.0).dwNumberOfItems as usize,
            )
            .to_vec())
        }
    }
    fn points(
        &self,
        g: &GUID,
        start: Instant,
        timeout: Duration,
        cancel: Option<&WifiJoinCancellation>,
    ) -> Result<Vec<WifiAccessPoint>> {
        scan_notification::wait(g, start, timeout, cancel)?;
        let mut list = ptr::null_mut();
        // SAFETY: g belongs to this client and returned entries stay live while list is owned.
        unsafe {
            check(WlanGetAvailableNetworkList(
                self.0,
                g,
                0,
                ptr::null(),
                &mut list,
            ))?;
            let list = Buffer(list);
            let p = list.0;
            let entries = self.bss(g)?;
            let mut points = Vec::new();
            for n in
                std::slice::from_raw_parts((*p).Network.as_ptr(), (*p).dwNumberOfItems as usize)
            {
                let security = match n.dot11DefaultAuthAlgorithm {
                    DOT11_AUTH_ALGO_80211_OPEN if n.bSecurityEnabled == 0 => WifiSecurity::Open,
                    DOT11_AUTH_ALGO_WPA_PSK | DOT11_AUTH_ALGO_RSNA_PSK => {
                        WifiSecurity::Wpa2Personal
                    }
                    DOT11_AUTH_ALGO_WPA3_SAE => WifiSecurity::Wpa3Personal,
                    _ => WifiSecurity::Unsupported,
                };
                let Some(name) = ssid(&n.dot11Ssid) else {
                    continue;
                };
                let start = points.len();
                for b in entries.iter().filter(|b| {
                    ssid(&b.dot11Ssid).as_ref() == Some(&name)
                        && (b.usCapabilityInformation & 0x10 != 0) == (n.bSecurityEnabled != 0)
                }) {
                    points.push(WifiAccessPoint {
                        ssid: name.clone(),
                        security,
                        radio: radio(b),
                    });
                }
                if points.len() == start {
                    points.push(WifiAccessPoint {
                        ssid: name,
                        security,
                        radio: Default::default(),
                    });
                }
            }
            Ok(points)
        }
    }
    fn associated(&self, g: &GUID) -> Result<Option<windows_join::Connection>> {
        let mut len = 0;
        let mut raw = ptr::null_mut();
        // SAFETY: outputs are live and the selected opcode returns connection attributes.
        unsafe {
            let rc = WlanQueryInterface(
                self.0,
                g,
                wlan_intf_opcode_current_connection,
                ptr::null(),
                &mut len,
                &mut raw,
                ptr::null_mut(),
            );
            if rc == 5023 {
                return Ok(None);
            }
            check(rc)?;
            let data = Buffer(raw.cast::<WLAN_CONNECTION_ATTRIBUTES>());
            if (*data.0).isState != wlan_interface_state_connected {
                return Ok(None);
            }
            let assoc = &(*data.0).wlanAssociationAttributes;
            let radio = self
                .bss(g)
                .unwrap_or_default()
                .iter()
                .find(|b| b.dot11Bssid == assoc.dot11Bssid)
                .map(radio)
                .unwrap_or_else(|| WifiRadioInfo {
                    bssid: Some(mac(assoc.dot11Bssid)),
                    ..Default::default()
                });
            Ok(ssid(&assoc.dot11Ssid).map(|name| (name, radio, (*data.0).wlanConnectionMode)))
        }
    }
}
fn mac(a: [u8; 6]) -> String {
    format!(
        "{:02x}:{:02x}:{:02x}:{:02x}:{:02x}:{:02x}",
        a[0], a[1], a[2], a[3], a[4], a[5]
    )
}
fn radio(b: &WLAN_BSS_ENTRY) -> WifiRadioInfo {
    WifiRadioInfo {
        bssid: Some(mac(b.dot11Bssid)),
        rssi_dbm: i16::try_from(b.lRssi).ok(),
        frequency_mhz: Some(b.ulChCenterFrequency / 1000),
        seen_timestamp_ms: Some(b.ullHostTimestamp / 10_000),
    }
}
fn ssid(s: &DOT11_SSID) -> Option<String> {
    String::from_utf8(s.ucSSID.get(..s.uSSIDLength as usize)?.to_vec()).ok()
}
fn interface_index(g: &GUID) -> Result<u32> {
    let mut index = 0;
    // SAFETY: the OS initializes the LUID and index from the enumerated GUID.
    unsafe {
        let mut luid = std::mem::zeroed();
        check(ConvertInterfaceGuidToLuid(g, &mut luid))?;
        check(ConvertInterfaceLuidToIndex(&luid, &mut index))?;
    }
    Ok(index)
}
fn link(g: &GUID, ssid: String) -> Result<WifiHotspotInfo> {
    info(
        ssid,
        NetworkBinding {
            interface_index: Some(interface_index(g)?),
            ..Default::default()
        },
    )
}
pub(super) fn scan(timeout: Duration) -> Result<Vec<WifiAccessPoint>> {
    let c = client()?;
    let start = Instant::now();
    let mut list = Vec::new();
    for iface in c.interfaces()? {
        list.extend(c.points(&iface.InterfaceGuid, start, timeout, None)?)
    }
    Ok(list)
}
pub(super) fn matching(ssid: &SsidMatch) -> Result<Option<WifiHotspotInfo>> {
    find_current(None, Some(ssid))
}
pub(super) fn selected(
    link: &WifiHotspotInfo,
    _: &WifiJoinCancellation,
) -> Result<Option<WifiHotspotInfo>> {
    find_current(link.binding.interface_index, None)
}
pub(super) fn current() -> Result<Option<WifiHotspotInfo>> {
    find_current(None, None)
}
fn find_current(index: Option<u32>, ssid: Option<&SsidMatch>) -> Result<Option<WifiHotspotInfo>> {
    let c = client()?;
    for iface in c.interfaces()? {
        if let Some(index) = index {
            if index != interface_index(&iface.InterfaceGuid)? {
                continue;
            }
        }
        if let Some((s, radio, _)) = c.associated(&iface.InterfaceGuid)? {
            if ssid.is_some_and(|pattern| !pattern.matches(&s)) {
                continue;
            }
            return link(&iface.InterfaceGuid, s).map(|mut link| {
                link.radio = radio;
                Some(link)
            });
        }
    }
    Ok(None)
}
fn xml(text: &str) -> String {
    text.replace('&', "&amp;")
        .replace('<', "&lt;")
        .replace('>', "&gt;")
}
pub(super) fn connect(cfg: WifiHotspotConfig) -> Result<WifiHotspotSession> {
    let c = client()?;
    let start = Instant::now();
    let mut target = None;
    for iface in c.interfaces()? {
        if let Some(ap) = c
            .points(
                &iface.InterfaceGuid,
                start,
                cfg.timeout,
                cfg.cancellation.as_ref(),
            )?
            .into_iter()
            .find(|ap| cfg.ssid.matches(&ap.ssid) && ap.security == cfg.security)
        {
            target = Some((iface.InterfaceGuid, ap.ssid));
            break;
        }
    }
    let (g, ssid) =
        target.ok_or_else(|| Error::new(ErrorCode::NotFound, "No matching access point"))?;
    let (auth, cipher) = match cfg.security {
        WifiSecurity::Unsupported => {
            return Err(Error::new(
                ErrorCode::Unsupported,
                "Unsupported Wi-Fi security",
            ))
        }
        WifiSecurity::Open => ("open", "none"),
        WifiSecurity::Wpa2Personal => ("WPA2PSK", "AES"),
        WifiSecurity::Wpa3Personal => ("WPA3SAE", "AES"),
    };
    let key=cfg.passphrase.as_ref().map(|p|format!("<sharedKey><keyType>passPhrase</keyType><protected>false</protected><keyMaterial>{}</keyMaterial></sharedKey>",xml(p))).unwrap_or_default();
    let name = xml(&ssid);
    let profile = format!(
        r#"<WLANProfile xmlns="http://www.microsoft.com/networking/WLAN/profile/v1"><name>{name}</name><SSIDConfig><SSID><name>{name}</name></SSID></SSIDConfig><connectionType>ESS</connectionType><connectionMode>manual</connectionMode><MSM><security><authEncryption><authentication>{auth}</authentication><encryption>{cipher}</encryption><useOneX>false</useOneX></authEncryption>{key}</security></MSM></WLANProfile>"#
    );
    let wide: Vec<u16> = profile.encode_utf16().chain([0]).collect();
    let name: Vec<u16> = ssid.encode_utf16().chain([0]).collect();
    // SAFETY: all input buffers and the GUID remain valid for these synchronous API calls.
    let mode = unsafe {
        let mut params: WLAN_CONNECTION_PARAMETERS = std::mem::zeroed();
        if cfg.join_once {
            params.wlanConnectionMode = wlan_connection_mode_temporary_profile;
            params.strProfile = wide.as_ptr()
        } else {
            let mut reason = 0;
            check(WlanSetProfile(
                c.0,
                &g,
                WLAN_PROFILE_USER,
                wide.as_ptr(),
                ptr::null(),
                0,
                ptr::null(),
                &mut reason,
            ))?;
            params.wlanConnectionMode = wlan_connection_mode_profile;
            params.strProfile = name.as_ptr()
        }
        params.dot11BssType = dot11_BSS_type_infrastructure;
        check(WlanConnect(c.0, &g, &params, ptr::null()))?;
        params.wlanConnectionMode
    };
    let cancel_pending = || {
        windows_join::cancel_if_selected(c.associated(&g), &ssid, mode, || {
            // SAFETY: a fresh observation confirmed the requested profile on this GUID.
            let _ = unsafe { WlanDisconnect(c.0, &g, ptr::null()) };
        });
    };
    while start.elapsed() < cfg.timeout {
        if cfg.cancellation.as_ref().is_some_and(|c| c.is_cancelled()) {
            cancel_pending();
            return Err(Error::cancelled("Wi-Fi join cancelled"));
        }
        if let Some(radio) = windows_join::selected(c.associated(&g), &ssid, mode)
            .inspect_err(|_| cancel_pending())?
        {
            if let Ok(mut details) = link(&g, ssid.clone()) {
                let joined_bssid = radio.bssid.clone();
                details.radio = radio;
                return Ok(WifiHotspotSession::new(details, move || {
                    let c = client()?;
                    if cfg.join_once
                        && windows_join::selected(c.associated(&g), &ssid, mode)?
                            .is_some_and(|radio| radio.bssid == joined_bssid)
                    {
                        // SAFETY: this GUID identifies the temporary association we created.
                        let _ = unsafe { WlanDisconnect(c.0, &g, ptr::null()) };
                    }
                    Ok(())
                }));
            }
        }
        std::thread::sleep(Duration::from_millis(50))
    }
    cancel_pending();
    Err(Error::timeout())
}

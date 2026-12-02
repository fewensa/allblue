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
    fn points(&self, g: &GUID) -> Result<Vec<WifiAccessPoint>> {
        let mut list = ptr::null_mut();
        // SAFETY: g belongs to this client and returned entries stay live while list is owned.
        unsafe {
            check(WlanScan(self.0, g, ptr::null(), ptr::null(), ptr::null()))?;
            check(WlanGetAvailableNetworkList(
                self.0,
                g,
                0,
                ptr::null(),
                &mut list,
            ))?;
            let list = Buffer(list);
            let p = list.0;
            Ok(
                std::slice::from_raw_parts((*p).Network.as_ptr(), (*p).dwNumberOfItems as usize)
                    .iter()
                    .filter_map(|n| {
                        let security = match n.dot11DefaultAuthAlgorithm {
                            DOT11_AUTH_ALGO_80211_OPEN if n.bSecurityEnabled == 0 => {
                                WifiSecurity::Open
                            }
                            DOT11_AUTH_ALGO_RSNA_PSK => WifiSecurity::Wpa2Personal,
                            DOT11_AUTH_ALGO_WPA3_SAE => WifiSecurity::Wpa3Personal,
                            _ => return None,
                        };
                        Some(WifiAccessPoint {
                            ssid: ssid(&n.dot11Ssid)?,
                            security,
                        })
                    })
                    .collect(),
            )
        }
    }
    fn associated(&self, g: &GUID) -> Result<Option<String>> {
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
            Ok(ssid(&(*data.0).wlanAssociationAttributes.dot11Ssid))
        }
    }
}
fn ssid(s: &DOT11_SSID) -> Option<String> {
    String::from_utf8(s.ucSSID.get(..s.uSSIDLength as usize)?.to_vec()).ok()
}
fn link(g: &GUID, ssid: String) -> Result<WifiHotspotInfo> {
    let mut index = 0;
    // SAFETY: the OS initializes the LUID and index from the enumerated GUID.
    unsafe {
        let mut luid = std::mem::zeroed();
        check(ConvertInterfaceGuidToLuid(g, &mut luid))?;
        check(ConvertInterfaceLuidToIndex(&luid, &mut index))?;
    }
    info(
        ssid,
        NetworkBinding {
            interface_index: Some(index),
            ..Default::default()
        },
    )
}
pub(super) fn scan(_: Duration) -> Result<Vec<WifiAccessPoint>> {
    let c = client()?;
    let mut list = Vec::new();
    for iface in c.interfaces()? {
        list.extend(c.points(&iface.InterfaceGuid)?)
    }
    Ok(list)
}
pub(super) fn current() -> Result<Option<WifiHotspotInfo>> {
    let c = client()?;
    for iface in c.interfaces()? {
        if let Some(s) = c.associated(&iface.InterfaceGuid)? {
            return link(&iface.InterfaceGuid, s).map(Some);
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
    let mut target = None;
    for iface in c.interfaces()? {
        if let Some(ap) = c
            .points(&iface.InterfaceGuid)?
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
    unsafe {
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
    }
    let start = Instant::now();
    while start.elapsed() < cfg.timeout {
        if c.associated(&g)?.as_ref() == Some(&ssid) {
            if let Ok(details) = link(&g, ssid.clone()) {
                return Ok(WifiHotspotSession::new(details, move || {
                    let c = client()?;
                    if cfg.join_once && c.associated(&g)?.as_ref() == Some(&ssid) {
                        // SAFETY: this GUID identifies the temporary association we created.
                        check(unsafe { WlanDisconnect(c.0, &g, ptr::null()) })?;
                    }
                    Ok(())
                }));
            }
        }
        std::thread::sleep(Duration::from_millis(50))
    }
    // SAFETY: cancel this client's pending connection on its selected interface.
    unsafe {
        WlanDisconnect(c.0, &g, ptr::null());
    }
    Err(Error::timeout())
}

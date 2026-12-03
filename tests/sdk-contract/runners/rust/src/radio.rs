use allblue::net::{SsidMatch, WifiHotspot, WifiHotspotConfig, WifiJoinCancellation};
use std::time::{Duration, Instant};

pub fn run(steps: &[Vec<&str>]) {
    let timeout = Duration::from_secs(5);
    for step in &steps[1..] {
        match step[0] {
            "ASSERT_WIFI_AP" => {
                let points = WifiHotspot::scan_access_points(timeout).unwrap();
                let index = super::num(step[1]);
                let ap = points.iter().find(|p| p.ssid == format!("Office-{index}")).unwrap();
                assert_eq!(ap.bssid.as_deref(), Some(format!("02:00:00:00:00:0{index}").as_str()));
                assert_eq!(ap.security as usize, super::num(step[3]));
                assert_eq!(ap.frequency_mhz, Some(step[2].parse().unwrap()));
                assert_eq!(ap.band() as usize, [1, 2, 3, 2][index]);
                assert_eq!((ap.rssi_dbm, ap.seen_timestamp_ms), ((index == 3).then_some(-60), None));
            }
            "ASSERT_WIFI_CURRENT" => {
                let info = WifiHotspot::current_network().unwrap().unwrap();
                assert_eq!(info.ssid, "Office-2");
                assert_eq!(info.bssid.as_deref(), Some("02:00:00:00:00:02"));
                assert_eq!(info.frequency_mhz, Some(5955));
                assert_eq!(info.band() as usize, 3);
                assert_eq!((info.rssi_dbm, info.seen_timestamp_ms), (None, None));
            }
            "ASSERT_WIFI_CANCEL" => {
                let token = WifiJoinCancellation::default();
                let mut config = WifiHotspotConfig::new(SsidMatch::Exact("Office-0".into()));
                config.cancellation = Some(token.clone());
                config.timeout = timeout;
                let pending = std::thread::spawn(move || WifiHotspot::connect(config).err().unwrap().code());
                let marker = std::path::PathBuf::from(std::env::var("CONTRACT_WIFI_PENDING").unwrap());
                let start = Instant::now();
                while !marker.exists() {
                    assert!(start.elapsed() < timeout, "Wi-Fi join never started");
                    std::thread::sleep(Duration::from_millis(5));
                }
                token.cancel();
                assert_eq!(pending.join().unwrap() as i32, step[1].parse::<i32>().unwrap());
            }
            op => panic!("Unknown radio operation {op}"),
        }
        super::assertion(step[0]);
    }
}

use super::{lease::ConfigAction, SsidMatch, WifiHotspotConfig};
use allblue_core::{Error, ErrorCode, Result};
use std::sync::{Arc, Mutex};

// Explicit sessions and the endpoint lease worker have separate lifetimes.
// Reserve the radio before querying or applying so the last release cannot
// remove a configuration between a successful match and session publication.
#[derive(Clone, Default)]
pub(super) struct Radio(Arc<Mutex<Option<Active>>>);

struct Active {
    target: SsidMatch,
    temporary: bool,
    owners: usize,
    remove: bool,
    keep: bool,
}

struct Owner<F: Fn(&SsidMatch)> {
    radio: Radio,
    remove: F,
}

impl Radio {
    pub(super) fn reserve(
        &self,
        cfg: &WifiHotspotConfig,
        remove: impl Fn(&SsidMatch) + Send + 'static,
    ) -> Result<impl Fn(ConfigAction) + Send + 'static> {
        let mut slot = self.0.lock().unwrap_or_else(|e| e.into_inner());
        let active = slot.get_or_insert_with(|| Active {
            target: cfg.ssid.clone(),
            temporary: cfg.join_once,
            owners: 0,
            remove: false,
            keep: false,
        });
        if active.target != cfg.ssid || active.temporary != cfg.join_once {
            return Err(Error::new(
                ErrorCode::Busy,
                "A different hotspot configuration is in use",
            ));
        }
        active.owners += 1;
        let owner = Owner {
            radio: self.clone(),
            remove,
        };
        Ok(move |action| owner.record(action))
    }
}

impl<F: Fn(&SsidMatch)> Owner<F> {
    fn record(&self, action: ConfigAction) {
        let mut slot = self.radio.0.lock().unwrap_or_else(|e| e.into_inner());
        if let Some(active) = slot.as_mut() {
            // The reservation itself protects a live owner. Remember a successful
            // persistent close even if a different caller rolls back later.
            match action {
                ConfigAction::Remove => active.remove = true,
                ConfigAction::Keep => active.keep = true,
            }
        }
    }
}

impl<F: Fn(&SsidMatch)> Drop for Owner<F> {
    fn drop(&mut self) {
        let mut slot = self.radio.0.lock().unwrap_or_else(|e| e.into_inner());
        if let Some(active) = slot.as_mut() {
            active.owners -= 1;
            if active.owners == 0 {
                if active.remove && !active.keep {
                    (self.remove)(&active.target);
                }
                *slot = None;
            }
        }
    }
}

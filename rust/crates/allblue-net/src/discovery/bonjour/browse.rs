use crate::{NetDetail, NetProtocol};
use std::collections::BTreeMap;
use std::io;
use std::time::{Duration, Instant};

#[derive(Clone, Debug, Eq, Ord, PartialEq, PartialOrd)]
pub(super) struct Instance {
    pub(super) interface: u32,
    pub(super) name: String,
    pub(super) regtype: String,
    pub(super) domain: String,
}

pub(super) struct Resolved {
    pub(super) host: String,
    pub(super) port: u16,
    pub(super) txt: Vec<(String, Vec<u8>)>,
}

pub(super) enum Event {
    Seen(Instance, bool),
    Resolved(Resolved),
    Failed(i32),
}

pub(super) trait Query {
    fn events(&mut self) -> io::Result<Vec<Event>>;
}

struct Pending<Q> {
    query: Q,
    deadline: Instant,
}

pub(super) struct Browse<Q> {
    query: Q,
    pending: BTreeMap<Instance, Pending<Q>>,
    service: String,
    protocol: NetProtocol,
}

pub(super) fn dns_error(code: i32) -> io::Error {
    let kind = match code {
        -65570 => io::ErrorKind::PermissionDenied, // kDNSServiceErr_PolicyDenied
        -65568 => io::ErrorKind::TimedOut,
        -65540 => io::ErrorKind::InvalidInput,
        _ => io::ErrorKind::Other,
    };
    io::Error::new(kind, format!("System Bonjour returned DNS-SD error {code}"))
}

impl<Q: Query> Browse<Q> {
    #[cfg(target_os = "ios")]
    pub(super) fn new(query: Q, service: String, protocol: NetProtocol) -> Self {
        Self {
            query,
            pending: BTreeMap::new(),
            service,
            protocol,
        }
    }

    pub(super) fn step(
        &mut self,
        now: Instant,
        resolve: impl Fn(&Instance) -> io::Result<Q>,
        mut emit: impl FnMut(NetDetail),
    ) -> io::Result<()> {
        for event in self.query.events()? {
            match event {
                Event::Seen(key, false) => {
                    self.pending.remove(&key);
                }
                Event::Seen(key, true) => {
                    if let std::collections::btree_map::Entry::Vacant(slot) =
                        self.pending.entry(key)
                    {
                        match resolve(slot.key()) {
                            Ok(query) => {
                                slot.insert(Pending {
                                    query,
                                    deadline: now + Duration::from_secs(5),
                                });
                            }
                            Err(e) if e.kind() == io::ErrorKind::PermissionDenied => return Err(e),
                            Err(_) => {} // A vanished service does not terminate the browser.
                        }
                    }
                }
                Event::Failed(code) => return Err(dns_error(code)),
                Event::Resolved(_) => {}
            }
        }
        let mut failure = None;
        self.pending.retain(|key, pending| {
            if now >= pending.deadline {
                return false;
            }
            let events = match pending.query.events() {
                Ok(events) => events,
                Err(err) => {
                    if err.kind() == io::ErrorKind::PermissionDenied {
                        failure = Some(err);
                    }
                    return false;
                }
            };
            for event in events {
                match event {
                    Event::Failed(code) => {
                        let err = dns_error(code);
                        if err.kind() == io::ErrorKind::PermissionDenied {
                            failure = Some(err);
                        }
                        return false;
                    }
                    Event::Resolved(r) => {
                        // DNSServiceResolve supplies an absolute SRV hostname. Keep its trailing dot
                        // so opening the selected endpoint uses the system resolver without suffix search.
                        emit(NetDetail {
                            host: r.host.clone(),
                            hostname: Some(r.host),
                            port: r.port,
                            protocol: self.protocol,
                            service_type: Some(self.service.clone()),
                            service_instance_name: Some(key.name.clone()),
                            interface_index: (key.interface != 0).then_some(key.interface),
                            interface_name: None,
                            network_handle: None,
                            txt_records: r.txt,
                            raw_probe_response: Vec::new(),
                        });
                        return false;
                    }
                    Event::Seen(..) => {}
                }
            }
            true
        });
        failure.map_or(Ok(()), Err)
    }
}

#[cfg(test)]
#[path = "tests.rs"]
mod tests;

use super::{
    interfaces::Interface,
    provider::{detail, Scan},
};
use crate::{socket_sys, NetProtocol};
use socket2::Type;
use std::{
    io,
    sync::{
        atomic::{AtomicUsize, Ordering},
        Arc,
    },
    time::Duration,
};
pub(super) fn start(
    candidates: Vec<(String, u16)>,
    links: Vec<Interface>,
    scan: Arc<Scan>,
) -> io::Result<()> {
    let count = candidates.len();
    let candidates = Arc::new(candidates);
    let links = Arc::new(links);
    let next = Arc::new(AtomicUsize::new(0));
    let remaining = Arc::new(AtomicUsize::new(count.min(4)));
    for _ in 0..count.min(4) {
        let remaining = remaining.clone();
        let (candidates, links, scan, next) = (
            candidates.clone(),
            links.clone(),
            scan.clone(),
            next.clone(),
        );
        allblue_core::spawn_worker(
            None,
            Box::new(move || {
                while scan.running() {
                    let Some((host, port)) = candidates.get(next.fetch_add(1, Ordering::Relaxed))
                    else {
                        break;
                    };
                    let addrs = match socket_sys::resolve_addresses(host, *port) {
                        Ok(addrs) => addrs,
                        #[cfg(target_os = "android")]
                        Err(e) if e.kind() == io::ErrorKind::PermissionDenied => {
                            scan.fail(e);
                            return;
                        }
                        Err(_) => continue,
                    };
                    for addr in addrs {
                        for link in links.iter().filter(|i| {
                            i.binding
                                .local_ip
                                .is_some_and(|v| v.is_ipv4() == addr.is_ipv4())
                        }) {
                            if !scan.running() {
                                return;
                            }
                            let probe =
                                socket_sys::socket(addr, Type::STREAM, Some(&link.binding), None)
                                    .and_then(|s| {
                                        s.connect_timeout(&addr.into(), Duration::from_millis(500))
                                    });
                            match probe {
                                Ok(()) => scan.emit(detail(addr, NetProtocol::Tcp, &link.binding)),
                                #[cfg(target_os = "android")]
                                Err(e) if e.kind() == io::ErrorKind::PermissionDenied => {
                                    scan.fail(e);
                                    return;
                                }
                                Err(_) => {}
                            }
                        }
                    }
                }
                if remaining.fetch_sub(1, Ordering::AcqRel) == 1 {
                    scan.source_done();
                }
            }),
        )?;
    }
    Ok(())
}

use super::*;
use std::cell::RefCell;
use std::rc::Rc;

#[derive(Clone, Default)]
struct Queue(Rc<RefCell<Vec<Event>>>);

impl Query for Queue {
    fn events(&mut self) -> io::Result<Vec<Event>> {
        Ok(self.0.take())
    }
}
impl Queue {
    fn send(&self, event: Event) {
        self.0.borrow_mut().push(event);
    }
}
fn browser(query: &Queue) -> Browse<Queue> {
    Browse {
        query: query.clone(),
        service: "_printer._tcp".into(),
        protocol: NetProtocol::Tcp,
        pending: BTreeMap::new(),
    }
}
fn instance(interface: u32) -> Instance {
    Instance {
        interface,
        name: "Printer".into(),
        regtype: "_printer._tcp.".into(),
        domain: "local.".into(),
    }
}
fn response() -> Resolved {
    Resolved {
        host: "printer.local.".into(),
        port: 9100,
        txt: vec![("id".into(), vec![0, 255])],
    }
}

#[test]
fn same_instance_on_two_links_retains_both_bindings() -> io::Result<()> {
    let events = Queue::default();
    let mut browser = browser(&events);
    for idx in [4, 4, 5] {
        events.send(Event::Seen(instance(idx), true));
    }
    let mut emitted = Vec::new();
    browser.step(
        Instant::now(),
        |_| {
            let q = Queue::default();
            q.send(Event::Resolved(response()));
            Ok(q)
        },
        |detail| emitted.push(detail),
    )?;
    assert_eq!(emitted.len(), 2);
    for (detail, idx) in emitted.iter().zip([4, 5]) {
        assert_eq!(detail.interface_index, Some(idx));
        assert_eq!(detail.hostname.as_deref(), Some("printer.local."));
        assert_eq!(detail.host, "printer.local.");
        assert_eq!(detail.port, 9100);
        assert_eq!(detail.service_instance_name.as_deref(), Some("Printer"));
        assert_eq!(detail.txt_records, response().txt);
    }
    Ok(())
}

#[test]
fn removal_expiry_and_cancel_discard_late_results() -> io::Result<()> {
    let now = Instant::now();
    for mode in ["removal", "expiry", "cancel"] {
        let events = Queue::default();
        let resolve = Queue::default();
        let mut browse = browser(&events);
        events.send(Event::Seen(instance(7), true));
        browse.step(now, |_| Ok(resolve.clone()), |_| unreachable!())?;
        let mut time = now;
        match mode {
            "removal" => events.send(Event::Seen(instance(7), false)),
            "expiry" => time += Duration::from_secs(5),
            _ => {
                drop(browse);
                browse = browser(&Queue::default());
            }
        }
        resolve.send(Event::Resolved(response()));
        browse.step(
            time,
            |_| unreachable!(),
            |_| panic!("late result delivered"),
        )?;
        assert!(browse.pending.is_empty());
    }
    Ok(())
}

#[test]
fn only_witnessed_denial_terminates_resolve_with_permission() {
    for code in [-65568, -65570, -65538] {
        let events = Queue::default();
        let mut browse = browser(&events);
        events.send(Event::Seen(instance(3), true));
        let result = browse.step(
            Instant::now(),
            |_| {
                let resolve = Queue::default();
                resolve.send(Event::Failed(code));
                Ok(resolve)
            },
            |_| unreachable!(),
        );
        assert_eq!(
            result.err().map(|e| e.kind()),
            (code == -65570).then_some(io::ErrorKind::PermissionDenied)
        );
        events.send(Event::Failed(code));
        let failure = browse
            .step(Instant::now(), |_| unreachable!(), |_| unreachable!())
            .err();
        assert_eq!(failure.map(|e| e.kind()), Some(dns_error(code).kind()));
    }
}

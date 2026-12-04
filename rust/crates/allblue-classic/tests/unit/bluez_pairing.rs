use super::*;
use dbus::arg::{PropMap, Variant};
use std::{
    collections::HashMap,
    io::{BufRead, BufReader},
    process::{Child, Command, Stdio},
    sync::{
        atomic::{AtomicUsize, Ordering},
        Arc,
    },
    thread,
    time::Instant,
};

type TestResult<T = ()> = std::result::Result<T, Box<dyn std::error::Error + Send + Sync>>;
const TARGET: &str = "12:34:56:78:9A:BC";
const PATH: &str = "/org/bluez/hci0/dev_12_34_56_78_9A_BC";

struct Bus(Child);
impl Drop for Bus {
    fn drop(&mut self) {
        let _ = self.0.kill();
        let _ = self.0.wait();
    }
}

fn connect(address: &str) -> TestResult<Channel> {
    let mut bus = Channel::open_private(address)?;
    bus.register()?;
    Ok(bus)
}

fn snapshot(paired: bool) -> TestResult<HashMap<Path<'static>, HashMap<String, PropMap>>> {
    let mut adapter = PropMap::new();
    adapter.insert("Powered".into(), Variant(Box::new(true)));
    let mut device = PropMap::new();
    device.insert("Address".into(), Variant(Box::new(TARGET.to_owned())));
    device.insert("Paired".into(), Variant(Box::new(paired)));
    Ok(HashMap::from([
        (
            Path::new("/org/bluez/hci0")?,
            HashMap::from([(ADAPTER.into(), adapter)]),
        ),
        (Path::new(PATH)?, HashMap::from([(DEVICE.into(), device)])),
    ]))
}

#[derive(Clone, Copy, PartialEq, Debug)]
enum Case {
    Passive,
    Already,
    System,
    Custom,
    Denied,
    Cancelled,
    Timeout,
}

fn serve(bus: Channel, case: Case) -> TestResult {
    let mut registered = None;
    let mut paired = case == Case::Already;
    loop {
        let Some(call) = bus.blocking_pop_message(Duration::from_secs(3))? else {
            return Err("bus fixture timed out".into());
        };
        if call.msg_type() != MessageType::MethodCall {
            continue;
        }
        let reply = match call.member().as_deref() {
            Some("GetManagedObjects") => call.method_return().append1(snapshot(paired)?),
            Some("RegisterAgent") if case == Case::Custom => {
                let (path, capability) = call.read2::<Path, String>()?;
                assert_eq!(&*path, AGENT);
                assert_eq!(capability, "KeyboardDisplay");
                registered = call.sender().map(|n| n.to_string());
                call.method_return()
            }
            Some("Pair") => {
                assert_eq!(call.path().as_deref(), Some(PATH));
                if case == Case::Custom {
                    let owner = registered.as_ref().ok_or("no scoped agent")?;
                    assert_eq!(call.sender().as_deref(), Some(owner.as_str()));
                    let ask = |path: &str| -> TestResult<Message> {
                        Ok(Message::new_method_call(
                            owner.as_str(),
                            AGENT,
                            "org.bluez.Agent1",
                            "RequestConfirmation",
                        )?
                        .append2(Path::new(path.to_owned())?, 123456u32))
                    };
                    let wrong = bus
                        .send_with_reply_and_block(ask("/another/peer")?, Duration::from_secs(1));
                    assert_eq!(
                        wrong
                            .err()
                            .and_then(|e| e.name().map(str::to_owned))
                            .as_deref(),
                        Some("org.bluez.Error.Rejected")
                    );
                    bus.send_with_reply_and_block(ask(PATH)?, Duration::from_secs(1))?;
                }
                match case {
                    Case::Denied => call.error(
                        &"org.bluez.Error.AuthenticationRejected".into(),
                        c"rejected",
                    ),
                    Case::Cancelled => call.error(
                        &"org.bluez.Error.AuthenticationCanceled".into(),
                        c"cancelled",
                    ),
                    Case::Timeout => {
                        thread::sleep(Duration::from_millis(150));
                        return Ok(());
                    }
                    Case::System | Case::Custom => {
                        paired = true;
                        call.method_return()
                    }
                    _ => return Err("unrequested pairing".into()),
                }
            }
            Some("Get") if paired => call.method_return().append1(Variant(true)),
            other => return Err(format!("unexpected method {other:?}").into()),
        };
        let done = matches!(call.member().as_deref(), Some("Get"))
            || (call.member().as_deref() == Some("GetManagedObjects")
                && matches!(case, Case::Passive | Case::Already))
            || reply.msg_type() == MessageType::Error;
        bus.send(reply).map_err(|_| "reply failed")?;
        bus.flush();
        if done {
            return Ok(());
        }
    }
}

struct Handler(Arc<AtomicUsize>);
impl PairingHandler for Handler {
    fn respond(&self, id: &str, challenge: PairingChallenge<'_>) -> Result<PairingResponse> {
        assert_eq!(id, TARGET);
        assert_eq!(
            challenge,
            PairingChallenge::Confirm {
                passkey: Some(123456)
            }
        );
        self.0.fetch_add(1, Ordering::Relaxed);
        Ok(PairingResponse::Accept)
    }
}

#[test]
fn private_bus_pairs_only_the_caller_target_and_maps_terminal_outcomes() -> TestResult {
    let mut daemon = Bus(Command::new("dbus-daemon")
        .args(["--session", "--nofork", "--print-address=1"])
        .stdout(Stdio::piped())
        .spawn()?);
    let mut address = String::new();
    BufReader::new(daemon.0.stdout.take().ok_or("no bus address")?).read_line(&mut address)?;
    for (case, expected) in [
        (Case::Passive, AccessStatus::PairingNeeded),
        (Case::Already, AccessStatus::Ready),
        (Case::System, AccessStatus::Ready),
        (Case::Custom, AccessStatus::Ready),
        (Case::Denied, AccessStatus::Denied),
        (Case::Cancelled, AccessStatus::Cancelled),
        (Case::Timeout, AccessStatus::Timeout),
    ] {
        let service = connect(address.trim())?;
        let request =
            method(DBUS, "/org/freedesktop/DBus", DBUS, "RequestName")?.append2(BLUEZ, 0u32);
        let acquired: u32 = service
            .send_with_reply_and_block(request, Duration::from_secs(1))?
            .read1()?;
        assert_eq!(acquired, 1);
        let client = connect(address.trim())?;
        let worker = thread::spawn(move || serve(service, case));
        let ep = ClassicEndpoint::new(TARGET);
        let deadline = Instant::now()
            + if case == Case::Timeout {
                Duration::from_millis(80)
            } else {
                Duration::from_secs(2)
            };
        let handler = Handler(Arc::new(AtomicUsize::new(0)));
        let interactive = case != Case::Passive;
        let result = on_bus(
            &client,
            AccessOperation::Pair,
            Some(&ep),
            interactive,
            &|| {
                deadline
                    .checked_duration_since(Instant::now())
                    .ok_or_else(Error::timeout)
            },
            (case == Case::Custom).then_some(&handler as &dyn PairingHandler),
        )
        .or_else(|e| AccessStatus::from_host_error(e, interactive));
        worker.join().map_err(|_| "fixture failed")??;
        assert_eq!(result?, expected, "{case:?}");
        assert_eq!(
            handler.0.load(Ordering::Relaxed),
            usize::from(case == Case::Custom)
        );
    }
    Ok(())
}

use crate::device::Transport;
use crate::info::descriptor::Layout;
use crate::report_queue::{Queue, Reports, CAPACITY};
use crate::{
    ALLBlueHidDevice, ALLBlueHidInfo, HidBusType, HidDeviceWatcher, HidError, HidErrorCode,
    HidReport, HidResult, HidWatcher,
};
use allblue_pal::unix::{
    hidraw, poll_fd_interruptible, set_nonblocking, OwnedFd, PollOutcome, WakePipe,
};
use rustix::event::PollFlags;
use rustix::fs::{inotify, OFlags};
use std::collections::BTreeMap;
use std::fs::{self, File, OpenOptions};
use std::io::{self, Read, Write};
use std::mem::MaybeUninit;
use std::os::fd::AsFd;
use std::os::unix::fs::{FileTypeExt, MetadataExt, OpenOptionsExt};
use std::path::Path;
use std::sync::Arc;
use std::thread::{self, JoinHandle};

const CLASS: &str = "/sys/class/hidraw";
fn node_name(name: &str) -> bool {
    name.strip_prefix("hidraw")
        .is_some_and(|s| !s.is_empty() && s.bytes().all(|b| b.is_ascii_digit()))
}

fn info(entry: &Path) -> HidResult<ALLBlueHidInfo> {
    let device = entry.join("device");
    let event = fs::read_to_string(device.join("uevent"))?;
    let fields: BTreeMap<_, _> = event.lines().filter_map(|s| s.split_once('=')).collect();
    let mut ids = fields.get("HID_ID").into_iter().flat_map(|s| s.split(':'));
    let mut hex = || {
        ids.next()
            .and_then(|v| u16::from_str_radix(v, 16).ok())
            .ok_or_else(|| HidError::new(HidErrorCode::Io, "missing or invalid HID identity"))
    };
    let bus = hex()?;
    let vid = hex()?;
    let pid = hex()?;
    let layout = Layout::parse(&fs::read(device.join("report_descriptor"))?)?;
    let name = entry.file_name().unwrap_or_default().to_string_lossy();
    let optional = |key| {
        fields
            .get(key)
            .filter(|v| !v.is_empty())
            .map(|v| v.to_string())
    };
    let device_path = fs::canonicalize(device)?;
    let usb = device_path
        .ancestors()
        .find(|p| p.join("idVendor").is_file());
    let attr = |key: &str| {
        fs::read_to_string(usb?.join(key))
            .ok()
            .map(|s| s.trim().to_owned())
    };
    let mut info = ALLBlueHidInfo {
        id: device_path.to_string_lossy().into_owned(),
        path: format!("/dev/{name}"),
        vid,
        pid,
        usage_page: layout.usage_page,
        usage: layout.usage,
        bus_type: match bus {
            3 => HidBusType::Usb,
            5 => HidBusType::Bluetooth,
            _ => HidBusType::Unknown,
        },
        release_number: attr("bcdDevice")
            .and_then(|v| u16::from_str_radix(&v, 16).ok())
            .unwrap_or_default(),
        manufacturer: attr("manufacturer"),
        product: optional("HID_NAME"),
        serial_number: optional("HID_UNIQ").or_else(|| attr("serial")),
        max_input_report_len: layout.max_bytes[0],
        max_output_report_len: layout.max_bytes[1],
        max_feature_report_len: layout.max_bytes[2],
    };
    info.sanitize_metadata();
    Ok(info)
}

pub(crate) fn devices() -> HidResult<Vec<ALLBlueHidInfo>> {
    snapshot(Path::new(CLASS))
}

fn snapshot(class: &Path) -> HidResult<Vec<ALLBlueHidInfo>> {
    let entries = match fs::read_dir(class) {
        Ok(v) => v,
        Err(e) if e.kind() == io::ErrorKind::NotFound => return Ok(Vec::new()),
        Err(e) => return Err(e.into()),
    };
    let mut devices = Vec::new();
    for entry in entries {
        let entry = entry?;
        if node_name(&entry.file_name().to_string_lossy()) {
            // An interface may vanish or lack a readable descriptor during enumeration.
            if let Ok(device) = info(&entry.path()) {
                devices.push(device);
            }
        }
    }
    devices.sort_by(|a, b| a.path.cmp(&b.path));
    Ok(devices)
}

struct Worker {
    wake: Arc<WakePipe>,
    thread: Option<JoinHandle<()>>,
}
impl Worker {
    fn start(name: &str, run: impl FnOnce(Arc<WakePipe>) + Send + 'static) -> HidResult<Self> {
        let wake = Arc::new(WakePipe::new()?);
        let signal = wake.clone();
        let thread = thread::Builder::new()
            .name(name.into())
            .spawn(move || run(signal))?;
        Ok(Self {
            wake,
            thread: Some(thread),
        })
    }
}
impl Drop for Worker {
    fn drop(&mut self) {
        let _ = self.wake.wake();
        if let Some(worker) = self.thread.take() {
            if worker.thread().id() != thread::current().id() {
                let _ = worker.join();
            }
        }
    }
}

fn readable(fd: &impl AsFd, wake: &WakePipe) -> HidResult<bool> {
    match poll_fd_interruptible(
        fd.as_fd(),
        wake.read_fd(),
        PollFlags::IN.bits() as i16,
        None,
    )? {
        PollOutcome::Ready(flags) if flags & PollFlags::IN.bits() as i16 != 0 => Ok(true),
        PollOutcome::Ready(_) => Err(HidError::disconnected()),
        PollOutcome::Woken | PollOutcome::TimedOut => Ok(false),
    }
}

pub(crate) fn discover(
    filter: Option<impl Fn(&ALLBlueHidInfo) -> bool + Send + 'static>,
) -> HidResult<HidDeviceWatcher> {
    monitor(Path::new("/dev"), Path::new(CLASS).to_owned(), filter)
}

fn monitor(
    dev: &Path,
    class: std::path::PathBuf,
    filter: Option<impl Fn(&ALLBlueHidInfo) -> bool + Send + 'static>,
) -> HidResult<HidDeviceWatcher> {
    let fd: OwnedFd = inotify::init(inotify::CreateFlags::NONBLOCK | inotify::CreateFlags::CLOEXEC)
        .map_err(io::Error::from)?;
    inotify::add_watch(
        &fd,
        dev,
        inotify::WatchFlags::CREATE
            | inotify::WatchFlags::MOVED_TO
            | inotify::WatchFlags::DELETE
            | inotify::WatchFlags::MOVED_FROM
            | inotify::WatchFlags::ATTRIB,
    )
    .map_err(io::Error::from)?;
    let mut seen: BTreeMap<_, _> = snapshot(&class)?
        .into_iter()
        .map(|d| (d.path, d.id))
        .collect();
    let queue = Queue::new(CAPACITY);
    let arrivals = queue.clone();
    let worker = Worker::start("hid-discovery", move |wake| {
        let result = (|| -> HidResult<()> {
            let mut buf = [MaybeUninit::uninit(); 4096];
            let mut events = inotify::Reader::new(&fd, &mut buf);
            while readable(&fd, &wake)? {
                loop {
                    let event = match events.next() {
                        Ok(e) => e,
                        Err(rustix::io::Errno::AGAIN) => break,
                        Err(rustix::io::Errno::INTR) => continue,
                        Err(e) => return Err(io::Error::from(e).into()),
                    };
                    let publish = |seen: &mut BTreeMap<String, String>, d: ALLBlueHidInfo| {
                        if seen.insert(d.path.clone(), d.id.clone()).as_ref() != Some(&d.id)
                            && filter.as_ref().is_none_or(|f| f(&d))
                        {
                            arrivals.push(d);
                        }
                    };
                    if event.events().contains(inotify::ReadFlags::QUEUE_OVERFLOW) {
                        let current = snapshot(&class)?;
                        seen.retain(|p, _| current.iter().any(|d| &d.path == p));
                        for d in current {
                            publish(&mut seen, d);
                        }
                    } else if let Some(name) = event
                        .file_name()
                        .and_then(|n| n.to_str().ok())
                        .filter(|n| node_name(n))
                    {
                        if event
                            .events()
                            .intersects(inotify::ReadFlags::DELETE | inotify::ReadFlags::MOVED_FROM)
                        {
                            seen.remove(&format!("/dev/{name}"));
                        } else if let Ok(d) = info(&class.join(name)) {
                            publish(&mut seen, d);
                        }
                    }
                    if events.is_buffer_empty() {
                        break;
                    }
                }
            }
            Ok(())
        })();
        arrivals.close(result.err().unwrap_or_else(HidError::disconnected));
    })?;
    Ok(HidWatcher {
        queue,
        _subscription: Some(Box::new(worker)),
    })
}

struct Linux {
    file: Arc<File>,
    layout: Layout,
    _reader: Worker,
}

pub(crate) fn open(
    device: &ALLBlueHidInfo,
    reports: Arc<Reports>,
    transient: &mut bool,
) -> HidResult<ALLBlueHidDevice> {
    let name = device
        .path
        .strip_prefix("/dev/")
        .filter(|s| node_name(s))
        .ok_or_else(|| HidError::new(HidErrorCode::InvalidArg, "invalid hidraw path"))?;
    let file = Arc::new(
        OpenOptions::new()
            .read(true)
            .write(true)
            .custom_flags((OFlags::NOFOLLOW | OFlags::NONBLOCK).bits() as i32)
            .open(&device.path)
            .inspect_err(|err| {
                *transient = matches!(
                    err.kind(),
                    io::ErrorKind::ResourceBusy | io::ErrorKind::WouldBlock
                );
            })?,
    );
    let entry = Path::new(CLASS).join(name);
    let meta = file.metadata()?;
    let dev = meta.rdev();
    let expected = format!("{}:{}", rustix::fs::major(dev), rustix::fs::minor(dev));
    if !meta.file_type().is_char_device()
        || fs::read_to_string(entry.join("dev"))?.trim() != expected
        || fs::canonicalize(entry.join("device"))?.to_string_lossy() != device.id
    {
        return Err(HidError::disconnected());
    }
    set_nonblocking(file.as_fd(), true)?;
    let layout = Layout::parse(&hidraw::report_descriptor(file.as_fd())?)?;
    let input = file.clone();
    let sink = reports.clone();
    let numbered = layout.numbered;
    let input_len = layout.max_bytes[0] + usize::from(numbered);
    let worker = Worker::start("hid-input", move |wake| {
        let mut buf = vec![0; input_len.max(1)];
        let result = (|| -> HidResult<()> {
            while readable(&*input, &wake)? {
                match (&*input).read(&mut buf) {
                    Ok(0) => break,
                    Ok(n) => {
                        let (report_id, payload) = split_input(numbered, &buf[..n])?;
                        sink.publish(HidReport {
                            report_id,
                            payload: Arc::from(payload),
                        });
                    }
                    Err(e)
                        if matches!(
                            e.kind(),
                            io::ErrorKind::Interrupted | io::ErrorKind::WouldBlock
                        ) =>
                    {
                        continue
                    }
                    Err(e) => return Err(device_error(e.into())),
                }
            }
            Ok(())
        })();
        sink.close(result.err().unwrap_or_else(HidError::disconnected));
    })?;
    Ok(ALLBlueHidDevice::new(
        reports,
        Arc::new(Linux {
            file,
            layout,
            _reader: worker,
        }),
    ))
}

fn device_error(mut error: HidError) -> HidError {
    if matches!(error.os_error, Some(5 | 6 | 19 | 32)) {
        error.code = HidErrorCode::Disconnected;
    }
    error
}

fn split_input(numbered: bool, raw: &[u8]) -> HidResult<(u8, &[u8])> {
    if !numbered {
        return Ok((0, raw));
    }
    let (&id, payload) = raw
        .split_first()
        .filter(|(id, _)| **id != 0)
        .ok_or_else(|| HidError::new(HidErrorCode::Io, "missing numbered HID report ID"))?;
    Ok((id, payload))
}

fn frame(numbered: bool, id: u8, data: &[u8], max: usize) -> HidResult<Vec<u8>> {
    if numbered != (id != 0) {
        return Err(HidError::new(
            HidErrorCode::InvalidArg,
            "unexpected HID report ID",
        ));
    }
    if data.len() > max {
        return Err(HidError::new(
            HidErrorCode::PacketTooBig,
            "HID report exceeds descriptor length",
        ));
    }
    let mut raw = Vec::with_capacity(data.len() + 1);
    raw.push(id);
    raw.extend_from_slice(data);
    Ok(raw)
}

fn written(count: usize, expected: usize) -> HidResult<usize> {
    if count == expected {
        Ok(count - 1)
    } else {
        Err(HidError::new(HidErrorCode::Io, "short HID report transfer"))
    }
}

impl Transport for Linux {
    fn output_capabilities(&self) -> crate::HidOutputCapabilities {
        crate::HidOutputCapabilities {
            confirmation: crate::HidWriteConfirmation::OsAccepted,
            observes_submission: true,
        }
    }

    fn output(&self, id: u8, data: &[u8]) -> HidResult<usize> {
        let raw = frame(self.layout.numbered, id, data, self.layout.max_bytes[1])?;
        let n = (&*self.file)
            .write(&raw)
            .map_err(|e| device_error(e.into()))?;
        written(n, raw.len())
    }
    fn output_tracked(
        &self,
        id: u8,
        data: &[u8],
        op: &mut crate::HidOutputControl<'_>,
    ) -> HidResult<usize> {
        let raw = frame(self.layout.numbered, id, data, self.layout.max_bytes[1])?;
        op.attempting()?;
        let n = (&*self.file)
            .write(&raw)
            .map_err(|e| device_error(e.into()))?;
        if n == raw.len() {
            op.submitted();
        }
        if n == 0 {
            return Err(HidError::new(HidErrorCode::Io, "Empty HID output transfer"));
        }
        Ok(n - 1)
    }
    fn send_feature(&self, id: u8, data: &[u8]) -> HidResult<()> {
        let mut raw = frame(self.layout.numbered, id, data, self.layout.max_bytes[2])?;
        let n = hidraw::send_feature(self.file.as_fd(), &mut raw)
            .map_err(|e| device_error(e.into()))?;
        written(n, raw.len()).map(|_| ())
    }
    fn get_feature(&self, id: u8, buf: &mut [u8]) -> HidResult<usize> {
        let mut raw = frame(self.layout.numbered, id, &[], 0)?;
        raw.resize(1 + self.layout.max_bytes[2], 0);
        let n =
            hidraw::get_feature(self.file.as_fd(), &mut raw).map_err(|e| device_error(e.into()))?;
        let (actual, payload) =
            feature_payload(self.layout.numbered, self.layout.max_bytes[2], &raw[..n])?;
        if actual != id {
            return Err(HidError::new(
                HidErrorCode::Io,
                "unexpected feature report ID",
            ));
        }
        let out = buf
            .get_mut(..payload.len())
            .ok_or_else(|| HidError::new(HidErrorCode::PacketTooBig, "feature buffer too small"))?;
        out.copy_from_slice(payload);
        Ok(out.len())
    }
}

// Some Linux transports include the zero selector on an unnumbered GET.
// Its length distinguishes it from a payload whose first data byte is zero.
fn feature_payload(numbered: bool, max: usize, raw: &[u8]) -> HidResult<(u8, &[u8])> {
    if !numbered && raw.len() == max + 1 {
        return raw
            .strip_prefix(&[0])
            .map(|payload| (0, payload))
            .ok_or_else(|| HidError::new(HidErrorCode::Io, "invalid unnumbered feature frame"));
    }
    split_input(numbered, raw)
}
#[cfg(test)]
#[path = "../../tests/linux/backend.rs"]
mod tests;

use std::ffi::c_void;
use std::sync::{Arc, Condvar, Mutex, MutexGuard};
use std::time::Duration;

pub type Post = extern "C" fn(i64, *mut c_void) -> bool;
type Cleanup = Box<dyn FnOnce() + Send>;

#[repr(C)]
struct Integer {
    kind: i32,
    value: i64,
    storage: [usize; 5],
}

#[repr(C)]
struct Target {
    key: i64,
    proxy: Post,
    instance_name: usize,
    port: i64,
    post: Post,
}

struct Entry {
    target: Arc<Target>,
    cleanup: Option<Cleanup>,
    dead: bool,
}

struct Registry {
    entries: Vec<Entry>,
    running: bool,
}

impl Registry {
    fn find(&mut self, key: i64) -> Option<&mut Entry> {
        self.entries
            .iter_mut()
            .find(|entry| entry.target.key == key)
    }
}

static PORTS: Mutex<Registry> = Mutex::new(Registry {
    entries: Vec::new(),
    running: false,
});
static WAKE: Condvar = Condvar::new();

#[cfg(test)]
#[path = "../tests/unit/dart_ports.rs"]
mod tests;

fn registry() -> MutexGuard<'static, Registry> {
    PORTS.lock().unwrap_or_else(|err| err.into_inner())
}

pub fn open(port: i64, post: Post, instance_name: usize) -> *mut c_void {
    let target = Arc::new_cyclic(|weak| Target {
        key: weak.as_ptr() as usize as i64,
        proxy: dispatch,
        instance_name,
        port,
        post,
    });
    let key = target.key as usize;
    let mut ports = registry();
    if !ports.running {
        if std::thread::Builder::new()
            .name("dart-ports".into())
            .spawn(reap)
            .is_err()
        {
            return std::ptr::null_mut();
        }
        ports.running = true;
    }
    ports.entries.push(Entry {
        target,
        cleanup: None,
        dead: false,
    });
    key as *mut c_void
}

pub fn arm(context: *mut c_void, cleanup: impl FnOnce() + Send + 'static) {
    if let Some(entry) = registry().find(context as usize as i64) {
        entry.cleanup = Some(Box::new(cleanup));
        if entry.dead {
            WAKE.notify_one();
        }
    }
}

impl Entry {
    fn close(mut self) {
        if let Some(cleanup) = self.cleanup.take() {
            cleanup();
        }
    }
}

pub fn close(context: *mut c_void) {
    let mut ports = registry();
    if let Some(index) = ports
        .entries
        .iter()
        .position(|entry| entry.target.key == context as usize as i64)
    {
        let entry = ports.entries.swap_remove(index);
        drop(ports);
        entry.close();
    }
}

extern "C" fn dispatch(key: i64, message: *mut c_void) -> bool {
    let target = registry()
        .find(key)
        .filter(|entry| !entry.dead)
        .map(|entry| entry.target.clone());
    let Some(target) = target else { return false };
    if (target.post)(target.port, message) {
        return true;
    }
    if let Some(entry) = registry().find(key) {
        entry.dead = true;
        WAKE.notify_one();
    }
    false
}

pub fn send(context: *mut c_void, value: i64) -> bool {
    let mut message = Integer {
        kind: 3,
        value,
        storage: [0; 5],
    };
    dispatch(
        context as usize as i64,
        std::ptr::from_mut(&mut message).cast(),
    )
}

#[repr(C)]
struct Bytes {
    kind: i32,
    data: Data,
}

#[repr(C)]
struct Data {
    kind: i32,
    length: usize,
    bytes: *const u8,
    storage: [usize; 2],
    align: [i64; 0],
}

pub fn send_bytes(context: *mut c_void, bytes: *const u8, length: usize) -> bool {
    let mut message = Bytes {
        kind: 7,
        data: Data {
            kind: 2,
            length,
            bytes,
            storage: [0; 2],
            align: [],
        },
    };
    dispatch(
        context as usize as i64,
        std::ptr::from_mut(&mut message).cast(),
    )
}

fn reap() {
    loop {
        let mut ports = registry();
        if ports.entries.is_empty() {
            ports.running = false;
            return;
        }
        if let Some(index) = ports
            .entries
            .iter()
            .position(|entry| entry.dead && entry.cleanup.is_some())
        {
            let removed = ports.entries.swap_remove(index);
            drop(ports);
            removed.close();
            continue;
        }
        let (ports, timeout) = WAKE
            .wait_timeout(ports, Duration::from_secs(1))
            .unwrap_or_else(|err| err.into_inner());
        if timeout.timed_out() {
            let targets: Vec<_> = ports
                .entries
                .iter()
                .filter(|entry| entry.cleanup.is_some())
                .map(|entry| entry.target.clone())
                .collect();
            drop(ports);
            for target in targets {
                send(target.key as usize as *mut c_void, -1);
            }
        }
    }
}

#[macro_export]
macro_rules! dart_exports {
    ($open:ident, $close:ident, $bell:ident, $own:ident) => {
        #[no_mangle]
        pub extern "C" fn $open(
            port: i64,
            post: $crate::dart::Post,
            name: usize,
        ) -> *mut std::ffi::c_void {
            $crate::dart::open(port, post, name)
        }
        #[no_mangle]
        pub extern "C" fn $close(ctx: *mut std::ffi::c_void) {
            $crate::dart::close(ctx);
        }
        #[no_mangle]
        pub extern "C" fn $bell(ctx: *mut std::ffi::c_void) {
            $crate::dart::send(ctx, 1);
        }
        #[no_mangle]
        pub extern "C" fn $own(
            ctx: *mut std::ffi::c_void,
            handle: *mut std::ffi::c_void,
            release: extern "C" fn(*mut std::ffi::c_void),
        ) {
            let address = handle as usize;
            $crate::dart::arm(ctx, move || release(address as *mut std::ffi::c_void));
        }
    };
}

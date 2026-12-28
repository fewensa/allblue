use std::ffi::c_void;
use std::sync::{Arc, Mutex, MutexGuard};
use std::time::Duration;

pub type Post = extern "C" fn(i64, *mut c_void) -> bool;
type Cleanup = Box<dyn FnOnce() + Send>;
type Reply = Arc<dyn Fn(i32, i32) + Send + Sync>;

#[repr(C)]
struct Integer {
    kind: i32,
    value: i64,
    storage: [usize; 5],
}

#[repr(C)]
pub struct Target {
    key: i64,
    proxy: Post,
    instance_name: usize,
    port: i64,
    post: Post,
}

struct Entry {
    target: Arc<Target>,
    cleanup: Option<Cleanup>,
    reply: Option<Reply>,
    dead: bool,
}

struct Registry {
    last: usize,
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
    last: 0,
    entries: Vec::new(),
    running: false,
});

#[cfg(test)]
#[path = "../tests/unit/dart_ports.rs"]
mod tests;

fn registry() -> MutexGuard<'static, Registry> {
    PORTS.lock().unwrap_or_else(|err| err.into_inner())
}

pub fn open(
    port: i64,
    post: Post,
    instance_name: usize,
    spawn: impl FnOnce(Cleanup) -> bool,
) -> *mut c_void {
    let mut ports = registry();
    let Some(key) = ports.last.checked_add(1) else {
        return std::ptr::null_mut();
    };
    ports.last = key;
    if !ports.running {
        if !spawn(Box::new(reap)) {
            return std::ptr::null_mut();
        }
        ports.running = true;
    }
    ports.entries.push(Entry {
        target: Arc::new(Target {
            key: key as i64,
            proxy: dispatch,
            instance_name,
            port,
            post,
        }),
        cleanup: None,
        reply: None,
        dead: false,
    });
    key as *mut c_void
}

pub fn target(context: *mut c_void) -> Option<Arc<Target>> {
    registry()
        .find(context as usize as i64)
        .map(|entry| entry.target.clone())
}

impl Target {
    pub fn ptr(&self) -> *mut c_void {
        std::ptr::from_ref(self).cast_mut().cast()
    }
}

pub fn bind(key: usize, reply: Reply) {
    if let Some(entry) = registry().find(key as i64) {
        entry.reply = Some(reply);
    }
}

pub fn reply(key: usize, credits: i32, mtu: i32) {
    let callback = registry()
        .find(key as i64)
        .and_then(|entry| entry.reply.clone());
    if let Some(callback) = callback {
        callback(credits, mtu);
    }
}

pub fn arm(context: *mut c_void, cleanup: Cleanup) {
    let mut ports = registry();
    if let Some(entry) = ports.find(context as usize as i64) {
        entry.cleanup = Some(cleanup);
    } else {
        drop(ports);
        cleanup();
    }
}

/// # Safety
/// On success `out` must contain one live handle owned by `release`.
pub unsafe fn finish<T: 'static>(
    context: *mut c_void,
    status: i32,
    out: *mut *mut T,
    release: unsafe extern "C" fn(*mut T),
) -> i32 {
    if status == 0 {
        // SAFETY: the successful constructor initialized this slot and transfers its handle once.
        let address = unsafe { *out } as usize;
        arm(
            context,
            Box::new(move || {
                // SAFETY: the registry takes the release action once, outside its lock.
                unsafe { release(address as *mut T) };
            }),
        );
    } else {
        close(context);
    }
    status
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
        .map(|entry| (entry.target.post, entry.target.port));
    let Some((post, port)) = target else {
        return false;
    };
    if post(port, message) {
        return true;
    }
    if let Some(entry) = registry().find(key) {
        entry.dead = true;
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
        std::thread::sleep(Duration::from_millis(500));
        let mut ports = registry();
        if ports.entries.is_empty() {
            ports.running = false;
            return;
        }
        let keys: Vec<_> = ports.entries.iter().map(|entry| entry.target.key).collect();
        drop(ports);
        for key in keys {
            let context = key as usize as *mut c_void;
            if !send(context, -1) {
                close(context);
            }
        }
    }
}

#[macro_export]
macro_rules! dart_exports {
    ($open:ident, $close:ident, $bell:ident, $spawn:expr) => {
        #[no_mangle]
        pub extern "C" fn $open(
            port: i64,
            post: $crate::dart::Post,
            name: usize,
        ) -> *mut std::ffi::c_void {
            $crate::dart::open(port, post, name, $spawn)
        }
        #[no_mangle]
        pub extern "C" fn $close(ctx: *mut std::ffi::c_void) {
            $crate::dart::close(ctx);
        }
        #[no_mangle]
        pub extern "C" fn $bell(ctx: *mut std::ffi::c_void) {
            $crate::dart::send(ctx, 1);
        }
    };
}

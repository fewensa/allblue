//! Calls into the application class loader registered by JNI_OnLoad.
use crate::jni_ext::{sys::jvalue, Env, JavaVmSlot, Reply, Return};
use crate::PalError;
static HOST: JavaVmSlot = JavaVmSlot::new();
static NETWORK: JavaVmSlot = JavaVmSlot::new();

pub fn register(env: &Env) -> Result<(), PalError> {
    HOST.install(
        env,
        c"io/allblue/android/ALLBlueBluetoothAccess",
        &[
            (c"begin", c"(IILjava/lang/String;Z)I"),
            (c"poll", c"(II)I"),
            (c"release", c"(I)V"),
        ],
    )
}

pub fn register_local_network(env: &Env) -> Result<(), PalError> {
    register(env)?;
    NETWORK.install(
        env,
        c"io/allblue/android/ALLBlueBluetoothAccess",
        &[(c"lanAllowed", c"(Ljava/lang/String;J)I")],
    )
}

pub fn is_local_network_registered() -> bool {
    NETWORK.is_registered()
}

/// An empty numeric address denotes an operation already known to use the LAN.
pub fn permits_lan(address: &str, network: Option<u64>) -> Result<bool, PalError> {
    if !is_local_network_registered() {
        return Ok(true);
    }
    let env = NETWORK.attach()?;
    let args = [
        env.string_arg(address)?,
        jvalue {
            j: network.unwrap_or(0) as i64,
        },
    ];
    // SAFETY: index zero is the registered (String,long)->int method.
    match unsafe { env.invoke(0, &args, Return::Int) }? {
        Reply::Int(0) => Ok(false),
        Reply::Int(1) => Ok(true),
        _ => Err(PalError::new("Invalid Android LAN permission response")),
    }
}

pub enum Response {
    Done(i32),
    Waiting(Ticket),
}
pub struct Ticket(i32);
pub fn begin(
    op: i32,
    transport: i32,
    target: &str,
    interactive: bool,
) -> Result<Response, PalError> {
    let env = HOST.attach()?;
    let args = [
        jvalue { i: op },
        jvalue { i: transport },
        env.string_arg(target)?,
        jvalue { z: interactive },
    ];
    // SAFETY: index zero is the registered (int,int,String,boolean)->int begin method.
    match unsafe { env.invoke(0, &args, Return::Int) }? {
        Reply::Int(n) if n < 0 => Ok(Response::Done(-1 - n)),
        Reply::Int(n) if n > 0 => Ok(Response::Waiting(Ticket(n))),
        _ => Err(PalError::new("Invalid Android access response")),
    }
}
impl Ticket {
    pub fn poll(&self, ms: i32) -> Result<Option<i32>, PalError> {
        let env = HOST.attach()?;
        // SAFETY: index one polls a retained int ticket with an integer timeout.
        match unsafe { env.invoke(1, &[jvalue { i: self.0 }, jvalue { i: ms }], Return::Int) }? {
            Reply::Int(-1) => Ok(None),
            Reply::Int(status) => Ok(Some(status)),
            _ => Err(PalError::new("Invalid Android access poll response")),
        }
    }
}
impl Drop for Ticket {
    fn drop(&mut self) {
        if let Ok(env) = HOST.attach() {
            // SAFETY: release(int) removes this caller's reference to a ticket.
            let _ = unsafe { env.invoke(2, &[jvalue { i: self.0 }], Return::Void) };
        }
    }
}

#[cfg(all(
    test,
    all(target_os = "linux", not(target_env = "ohos")),
    feature = "jni"
))]
mod smoke;

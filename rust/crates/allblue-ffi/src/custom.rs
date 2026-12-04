use crate::abi::*;
use crate::boundary::{guard, handle, input, invalid, mode, output, status, versioned, Context};
use crate::channel::ChannelHandle;
use allblue_core::{
    Channel, ChannelConfig, ConnectionState, Error, ErrorCode, InboundSink, RawDriver, Result,
    Transport,
};
pub(crate) mod external;

use std::any::Any;
use std::ffi::c_void;
use std::sync::Arc;

#[repr(C)]
struct Sink {
    prefix: allblue_custom_sink_t,
    inner: Arc<dyn InboundSink>,
}

pub(crate) struct Driver {
    ctx: Context,
    mtu: extern "C" fn(*mut c_void) -> usize,
    ready: extern "C" fn(*mut c_void) -> u8,
    write: extern "C" fn(*mut c_void, *const u8, usize, *mut usize) -> i32,
    close: Option<extern "C" fn(*mut c_void) -> i32>,
    destroy: Option<extern "C" fn(*mut c_void)>,
}

fn driver_result(code: i32) -> Result<()> {
    let code = match code {
        0 => return Ok(()),
        -1 => ErrorCode::InvalidArg,
        -2 => ErrorCode::NotFound,
        -3 => ErrorCode::Permission,
        -4 => ErrorCode::Timeout,
        -5 => ErrorCode::Disconnected,
        -6 => ErrorCode::PacketTooBig,
        -7 => ErrorCode::Unsupported,
        -8 => ErrorCode::Busy,
        -9 => ErrorCode::Io,
        -11 => ErrorCode::Cancelled,
        _ => ErrorCode::Internal,
    };
    Err(Error::new(code, "Custom driver returned an error"))
}

impl RawDriver for Driver {
    fn transport(&self) -> Option<Transport> {
        None
    }
    fn max_packet_size(&self) -> usize {
        (self.mtu)(self.ctx.ptr())
    }
    fn is_write_ready(&self) -> bool {
        (self.ready)(self.ctx.ptr()) != 0
    }
    fn write_packet(&self, bytes: &[u8]) -> Result<usize> {
        let mut written = 0;
        driver_result((self.write)(
            self.ctx.ptr(),
            bytes.as_ptr(),
            bytes.len(),
            &mut written,
        ))
        .map_err(|e| e.with_bytes_written(written.min(bytes.len())))?;
        Ok(written)
    }
    fn close(&self) -> Result<()> {
        self.close
            .map_or(Ok(()), |cb| driver_result(cb(self.ctx.ptr())))
    }
    fn as_any(&self) -> &dyn Any {
        self
    }
}
impl Drop for Driver {
    fn drop(&mut self) {
        if let Some(cb) = self.destroy {
            cb(self.ctx.ptr());
        }
    }
}

/// On bind the driver receives ownership of a sink and must free it exactly once.
/// The vtable is copied. Its context must be thread-safe and live until destroy.
#[no_mangle]
pub unsafe extern "C" fn allblue_open_custom(
    vtable: *const allblue_custom_driver_vtable_t,
    ring_capacity: usize,
    write_mode: i32,
    out_ch: *mut *mut allblue_channel_t,
) -> allblue_status_t {
    status(|| {
        // SAFETY: caller provides writable handle storage and a versioned vtable.
        let table = unsafe {
            output(out_ch, std::ptr::null_mut())?;
            versioned(vtable)?
        };
        let config = ChannelConfig {
            ring_capacity,
            write_mode: mode(write_mode)?,
            ..Default::default()
        };
        let bind = table
            .on_bind_sink
            .ok_or_else(|| invalid("Missing sink binding"))?;
        let driver = Driver {
            ctx: Context(table.driver_ctx),
            mtu: table
                .max_packet_size
                .ok_or_else(|| invalid("Missing packet size callback"))?,
            ready: table
                .is_write_ready
                .ok_or_else(|| invalid("Missing readiness callback"))?,
            write: table
                .write_packet
                .ok_or_else(|| invalid("Missing write callback"))?,
            close: table.close,
            destroy: table.destroy,
        };
        let channel = Channel::open_with(config, |inner| {
            bind(driver.ctx.ptr(), own_sink(inner));
            Ok(Box::new(driver))
        })?;
        // SAFETY: the output was validated before binding.
        unsafe { output(out_ch, Box::into_raw(Box::new(ChannelHandle::new(channel)))) }
    })
}

fn own_sink(inner: Arc<dyn InboundSink>) -> *mut allblue_custom_sink_t {
    Box::into_raw(Box::new(Sink {
        prefix: allblue_custom_sink_t {
            struct_size: size_of::<allblue_custom_sink_t>() as u32,
        },
        inner,
    }))
    .cast()
}

unsafe fn sink(p: *const allblue_custom_sink_t) -> Result<Arc<dyn InboundSink>> {
    // SAFETY: the caller holds the live prefix of the repr(C) Sink allocated at bind.
    Ok(unsafe { handle(p.cast::<Sink>())? }.inner.clone())
}
#[no_mangle]
pub unsafe extern "C" fn allblue_custom_sink_push_data(
    p: *const allblue_custom_sink_t,
    data: *const u8,
    len: usize,
) {
    guard((), || {
        let _batch = allblue_core::CallbackBatch::begin();
        // SAFETY: caller owns the live sink and the input is borrowed for this call.
        unsafe { sink(p)?.push_data(input(data, len)?) };
        Ok(())
    });
}
#[no_mangle]
pub unsafe extern "C" fn allblue_custom_sink_push_flow_control(
    p: *const allblue_custom_sink_t,
    data: *const u8,
    len: usize,
) {
    guard((), || {
        let _batch = allblue_core::CallbackBatch::begin();
        // SAFETY: caller owns the live sink and the input is borrowed for this call.
        unsafe { sink(p)?.push_flow_control(input(data, len)?) };
        Ok(())
    });
}
#[no_mangle]
pub unsafe extern "C" fn allblue_custom_sink_notify_write_ready(p: *const allblue_custom_sink_t) {
    guard((), || {
        // SAFETY: caller holds a live bound sink.
        unsafe { sink(p)? }.notify_write_ready();
        Ok(())
    });
}
/// Report the observed terminal event. Further reports and local close preserve the first cause.
#[no_mangle]
pub unsafe extern "C" fn allblue_custom_sink_disconnect(
    p: *const allblue_custom_sink_t,
    kind: i32,
) -> allblue_status_t {
    use allblue_core::{DisconnectKind, DisconnectReason};
    status(|| {
        let kind = match kind {
            1 => DisconnectKind::LocalClose,
            2 => DisconnectKind::DeviceRemoved,
            3 => DisconnectKind::BluetoothLinkLost,
            4 => DisconnectKind::NetworkLost,
            5 => DisconnectKind::PeerClosed,
            6 => DisconnectKind::TransportError,
            7 => DisconnectKind::Unknown,
            _ => return Err(invalid("Unknown disconnect kind")),
        };
        // SAFETY: caller holds a live bound sink.
        unsafe { sink(p)? }.disconnect(DisconnectReason::new(kind));
        Ok(())
    })
}
#[no_mangle]
pub unsafe extern "C" fn allblue_custom_sink_notify_state(
    p: *const allblue_custom_sink_t,
    state: i32,
) {
    guard((), || {
        let next = match state {
            0 => ConnectionState::Connecting,
            1 => ConnectionState::Connected,
            2 => ConnectionState::Disconnecting,
            3 => ConnectionState::Disconnected,
            _ => return Err(invalid("Unknown connection state")),
        };
        // SAFETY: caller holds a live bound sink.
        unsafe { sink(p)? }.notify_state_changed(next);
        Ok(())
    });
}
#[no_mangle]
pub unsafe extern "C" fn allblue_custom_sink_free(p: *mut allblue_custom_sink_t) {
    if !p.is_null() {
        crate::boundary::guard((), || {
            // SAFETY: caller relinquishes the unique allocation once, after all sink calls finish.
            drop(unsafe { Box::from_raw(p.cast::<Sink>()) });
            Ok(())
        });
    }
}

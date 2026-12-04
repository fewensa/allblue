use super::{driver_result, own_sink};
use crate::abi::*;
use crate::boundary::{invalid, mode, output, status, versioned, Context};
use crate::channel::ChannelHandle;
use allblue_core::{
    ChannelConfig, CustomDriver, CustomEndpoint, DriverOwnership, InboundSink, RawDriver, Result,
    Transport, WriteCancellation, WriteCapabilities, WriteConfirmation,
};
use std::any::Any;
use std::ffi::c_void;
use std::sync::{Arc, Mutex, PoisonError};

mod gatt;

pub(crate) struct Driver {
    gatt: Option<gatt::Gatt>,
    ctx: Context,
    bound: Mutex<Option<Context>>,
    attach: extern "C" fn(*mut c_void, *mut allblue_custom_sink_t) -> i32,
    detach: extern "C" fn(*mut c_void, *mut allblue_custom_sink_t),
    mtu: extern "C" fn(*mut c_void) -> usize,
    ready: extern "C" fn(*mut c_void) -> u8,
    write: allblue_custom_packet_write_fn,
    close: Option<extern "C" fn(*mut c_void) -> i32>,
    destroy: Option<extern "C" fn(*mut c_void)>,
    capabilities: WriteCapabilities,
}

impl CustomDriver for Driver {
    fn attach(&self, sink: Arc<dyn InboundSink>) -> Result<()> {
        let handle = own_sink(sink);
        *self.bound.lock().unwrap_or_else(PoisonError::into_inner) = Some(Context(handle.cast()));
        driver_result((self.attach)(self.ctx.ptr(), handle))
    }
    fn detach(&self, _: &Arc<dyn InboundSink>) {
        let handle = self
            .bound
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .take();
        if let Some(handle) = handle {
            (self.detach)(self.ctx.ptr(), handle.ptr().cast());
        }
    }
}

struct WriteScope<'a> {
    cancel: &'a WriteCancellation,
    submitted: &'a (dyn Fn() + Sync),
}

extern "C" fn is_cancelled(ctx: *mut c_void) -> u8 {
    // SAFETY: this callback takes the context borrowed for the pending write only.
    let scope = unsafe { &*ctx.cast::<WriteScope<'_>>() };
    scope.cancel.check().is_err().into()
}
extern "C" fn notify_submitted(ctx: *mut c_void) {
    // SAFETY: the foreign writer drains all uses of this context before return.
    let scope = unsafe { &*ctx.cast::<WriteScope<'_>>() };
    (scope.submitted)();
}

impl RawDriver for Driver {
    fn ble_capability(&self) -> Option<&dyn allblue_core::RawBleCapability> {
        self.gatt
            .as_ref()
            .map(|g| g as &dyn allblue_core::RawBleCapability)
    }
    fn transport(&self) -> Option<Transport> {
        None
    }
    fn max_packet_size(&self) -> usize {
        (self.mtu)(self.ctx.ptr())
    }
    fn is_write_ready(&self) -> bool {
        (self.ready)(self.ctx.ptr()) != 0
    }
    fn write_capabilities(&self) -> WriteCapabilities {
        self.capabilities
    }
    fn write_packet(&self, bytes: &[u8]) -> Result<usize> {
        self.write_packet_tracked(bytes, &WriteCancellation::default(), &|| {})
    }
    fn write_packet_tracked(
        &self,
        bytes: &[u8],
        cancel: &WriteCancellation,
        submitted: &(dyn Fn() + Sync),
    ) -> Result<usize> {
        cancel.check()?;
        let mut scope = WriteScope { cancel, submitted };
        let request = allblue_custom_write_t {
            struct_size: size_of::<allblue_custom_write_t>() as u32,
            context: (&raw mut scope).cast(),
            is_cancelled: Some(is_cancelled),
            submitted: self
                .capabilities
                .observes_submission
                .then_some(notify_submitted),
        };
        let mut written = 0;
        let mut uncertain = 0;
        let status = (self.write)(
            self.ctx.ptr(),
            bytes.as_ptr(),
            bytes.len(),
            &request,
            &mut written,
            &mut uncertain,
        );
        driver_result(status).map_err(|e| {
            let e = e.with_bytes_written(written.min(bytes.len()));
            if uncertain != 0 {
                e.with_delivery_unknown()
            } else {
                e
            }
        })?;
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
        if let Some(destroy) = self.destroy {
            destroy(self.ctx.ptr());
        }
    }
}

/// Open an externally managed driver. All validation precedes ownership acceptance.
/// From attach onward, detach runs exactly once (including partial failure). The
/// driver owns the sink until callback drain and frees it with allblue_custom_sink_free.
/// Transferred ownership also calls close once. Destroy releases the bridge context.
#[no_mangle]
pub unsafe extern "C" fn allblue_open_custom_v2(
    vtable: *const allblue_custom_driver_v2_t,
    ownership: i32,
    ring_capacity: usize,
    write_mode: i32,
    out_ch: *mut *mut allblue_channel_t,
) -> allblue_status_t {
    status(|| {
        // SAFETY: the caller supplies writable handle storage and a readable versioned table.
        let table = unsafe {
            output(out_ch, std::ptr::null_mut())?;
            versioned(vtable)?
        };
        let config = ChannelConfig {
            ring_capacity,
            write_mode: mode(write_mode)?,
            ..Default::default()
        };
        let ownership = match ownership {
            0 => DriverOwnership::Borrowed,
            1 if table.close.is_some() => DriverOwnership::Transferred,
            1 => return Err(invalid("Transferred driver requires close")),
            _ => return Err(invalid("Unknown custom driver ownership")),
        };
        let capabilities = WriteCapabilities {
            confirmation: match table.confirmation {
                0 => WriteConfirmation::DriverAccepted,
                1 => WriteConfirmation::OsAccepted,
                2 => WriteConfirmation::PeerAcknowledged,
                _ => return Err(invalid("Unknown write confirmation")),
            },
            observes_submission: table.observes_submission != 0,
            datagram: match table.framing {
                0 => false,
                1 => true,
                _ => return Err(invalid("Unknown driver framing")),
            },
        };
        let prefix = std::mem::offset_of!(allblue_custom_driver_v2_t, gatt);
        let size = table.struct_size as usize;
        if size > prefix && size < size_of::<allblue_custom_driver_v2_t>() {
            return Err(invalid("Partial custom GATT pointer"));
        }
        let gatt = if table.gatt.is_null() {
            None
        } else {
            // SAFETY: a non-null extension points to a readable versioned GATT table.
            Some(gatt::Gatt::new(Context(table.driver_ctx), unsafe {
                versioned(table.gatt)?
            })?)
        };
        let driver = Driver {
            gatt,
            ctx: Context(table.driver_ctx),
            bound: Mutex::default(),
            attach: table
                .attach
                .ok_or_else(|| invalid("Missing attach callback"))?,
            detach: table
                .detach
                .ok_or_else(|| invalid("Missing detach callback"))?,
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
            capabilities,
        };
        let channel = CustomEndpoint::new(Arc::new(driver))
            .with_ownership(ownership)
            .open(config)?;
        // SAFETY: output was validated before attach.
        unsafe { output(out_ch, Box::into_raw(Box::new(ChannelHandle::new(channel)))) }
    })
}

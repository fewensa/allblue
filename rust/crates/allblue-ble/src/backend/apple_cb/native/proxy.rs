use super::delegate::Delegate;
use allblue_pal::objc_ext::RetainedObjcPtr as Retained;
use objc2::{
    define_class, msg_send,
    runtime::{AnyObject, Sel},
    AnyThread, DefinedClass, Message,
};
use objc2_foundation::{NSInvocation, NSMethodSignature, NSObject, NSObjectProtocol};
use std::cell::{Cell, RefCell};

pub(super) struct Fields {
    original: Option<Retained<AnyObject>>,
    listeners: RefCell<Vec<Retained<Delegate>>>,
    scans: Cell<usize>,
    started_scan: Cell<bool>,
}

define_class!(
    // SAFETY: all ivars and forwarding operations are confined to the manager's delegate queue.
    #[unsafe(super(NSObject))]
    #[name = "ALLBlueBluetoothDelegateProxy"]
    #[ivars = Fields]
    pub(super) struct Proxy;

    // SAFETY: inherits NSObject's base protocol implementation.
    unsafe impl NSObjectProtocol for Proxy {}
    impl Proxy {
        #[unsafe(method(respondsToSelector:))]
        fn responds(&self, sel: Sel) -> bool {
            // SAFETY: NSObject implements respondsToSelector: with this signature.
            let inherited: bool = unsafe { msg_send![super(self), respondsToSelector: sel] };
            inherited || self.targets().iter().any(|o| responds(o, sel))
        }

        #[unsafe(method_id(methodSignatureForSelector:))]
        fn signature(&self, sel: Sel) -> Option<Retained<NSMethodSignature>> {
            // SAFETY: a responding target supplies the signature of its implemented selector.
            unsafe {
                let base: Option<Retained<NSMethodSignature>> = msg_send![super(self), methodSignatureForSelector: sel];
                base.or_else(|| self.targets().iter().find(|o| responds(o, sel)).and_then(|o| msg_send![&**o, methodSignatureForSelector: sel]))
            }
        }

        #[unsafe(method(forwardInvocation:))]
        fn forward(&self, call: &NSInvocation) {
            // SAFETY: CoreBluetooth delegate methods return void. Invoke the original invocation
            // only on targets that implement its selector. The snapshot permits reentrant removal.
            unsafe {
                for o in self.targets() {
                    if responds(&o, call.selector()) { call.invokeWithTarget(&o); }
                }
            }
        }
    }
);

fn responds(object: &AnyObject, sel: Sel) -> bool {
    // SAFETY: the retained targets are Objective-C delegates implementing NSObjectProtocol.
    unsafe { msg_send![object, respondsToSelector: sel] }
}

impl Proxy {
    fn targets(&self) -> Vec<Retained<AnyObject>> {
        self.ivars()
            .listeners
            .borrow()
            .iter()
            .map(|d| d.clone().into_super().into_super())
            .chain(self.ivars().original.iter().cloned())
            .collect()
    }
    pub(super) fn attach(owner: &AnyObject, listener: &Delegate) -> Retained<Self> {
        // SAFETY: owner is a manager or peripheral with a weak delegate property, accessed on its queue.
        unsafe {
            let current: Option<Retained<AnyObject>> = msg_send![owner, delegate];
            let proxy = current
                .as_deref()
                .and_then(|o| o.downcast_ref::<Self>())
                .map(Message::retain)
                .unwrap_or_else(|| {
                    let obj = Self::alloc().set_ivars(Fields {
                        original: current,
                        listeners: Default::default(),
                        scans: Cell::new(0),
                        started_scan: Cell::new(false),
                    });
                    let proxy: Retained<Self> = msg_send![super(obj), init];
                    proxy
                });
            proxy.ivars().listeners.borrow_mut().push(listener.retain());
            let (): () = msg_send![owner, setDelegate: &*proxy];
            proxy
        }
    }
    pub(super) fn detach(&self, owner: &AnyObject, listener: &Delegate) {
        self.ivars()
            .listeners
            .borrow_mut()
            .retain(|d| !std::ptr::eq(&**d, listener));
        if self.ivars().listeners.borrow().is_empty() {
            // SAFETY: restore only if the host still has this proxy installed.
            unsafe {
                let current: Option<Retained<AnyObject>> = msg_send![owner, delegate];
                if current
                    .as_deref()
                    .is_some_and(|o| std::ptr::eq(o, self.as_ref()))
                {
                    let (): () = msg_send![owner, setDelegate: self.ivars().original.as_deref()];
                }
            }
        }
    }

    pub(super) fn begin_scan(&self, active: bool) -> bool {
        let f = self.ivars();
        f.scans.set(f.scans.get() + 1);
        if !active {
            f.started_scan.set(true);
        }
        !active
    }
    pub(super) fn end_scan(&self) -> bool {
        let f = self.ivars();
        f.scans.set(f.scans.get().saturating_sub(1));
        f.scans.get() == 0 && f.started_scan.replace(false)
    }
}

use super::*;

pub(super) enum Observe {
    Accessories(mpsc::Sender<Option<crate::accessory::AccessoryEvent>>),
    Scan(Arc<dyn ScanSink>),
    Session(usize, Arc<Control>),
}
define_class!(
    // SAFETY: NSObject has no subclassing requirements and the ivars are initialized before use.
    #[unsafe(super(NSObject))]
    #[name = "ALLBlueAccessoryObserver"]
    #[ivars = Observe]
    struct Observer;
    impl Observer {
        #[unsafe(method(accessoryChanged:))]
        fn changed(&self, note: &NSNotification) {
            // SAFETY: the key is the framework constant for an EAAccessory notification payload.
            let key = unsafe { EAAccessoryKey };
            let Some(obj) = note.userInfo().and_then(|info| info.objectForKey(key)) else {
                return;
            };
            let Some(a) = obj.downcast_ref::<EAAccessory>() else {
                return;
            };
            match self.ivars() {
                Observe::Accessories(send) => {
                    // SAFETY: the two registered notification names are immutable EA constants.
                    let attached = *note.name() == *unsafe { EAAccessoryDidConnectNotification };
                    let _ = send.send(Some(crate::accessory::AccessoryEvent { attached, device: accessory(a).into() }));
                }
                Observe::Scan(sink) => {
                    // A scan reports available devices. Disconnects have no removal event in ScanSink.
                    // SAFETY: the notification name is an immutable framework constant.
                    if *note.name() == *unsafe { EAAccessoryDidConnectNotification } {
                        sink.found(accessory(a));
                    }
                }
                Observe::Session(id, control) => {
                    // SAFETY: a is the live accessory carried by this disconnect notification.
                    if unsafe { a.connectionID() } == *id {
                        control.stop();
                    }
                }
            }
        }
    }
);
static REGISTRATIONS: Mutex<usize> = Mutex::new(0);
pub(crate) struct Notifications(Retained<Observer>);
impl Notifications {
    pub(crate) fn scan(sink: Arc<dyn ScanSink>) -> Self {
        Self::new(Observe::Scan(sink))
    }
    pub(super) fn new(observe: Observe) -> Self {
        let arrivals = !matches!(observe, Observe::Session(..));
        let obj = Observer::alloc().set_ivars(observe);
        // SAFETY: init completes the allocated observer; its selector accepts one notification.
        unsafe {
            let obj: Retained<Observer> = msg_send![super(obj), init];
            let center = NSNotificationCenter::defaultCenter();
            let selector = objc2::sel!(accessoryChanged:);
            let register =
                |name| center.addObserver_selector_name_object(&obj, selector, Some(name), None);
            if arrivals {
                register(EAAccessoryDidConnectNotification);
            }
            register(EAAccessoryDidDisconnectNotification);
            let mut count = REGISTRATIONS.lock().unwrap_or_else(|e| e.into_inner());
            if *count == 0 {
                EAAccessoryManager::sharedAccessoryManager().registerForLocalNotifications();
            }
            *count += 1;
            Self(obj)
        }
    }
}
impl Drop for Notifications {
    fn drop(&mut self) {
        // SAFETY: remove the same live observer from the same center before releasing it.
        unsafe {
            NSNotificationCenter::defaultCenter().removeObserver(&self.0);
            let mut count = REGISTRATIONS.lock().unwrap_or_else(|e| e.into_inner());
            *count -= 1;
            if *count == 0 {
                EAAccessoryManager::sharedAccessoryManager().unregisterForLocalNotifications();
            }
        }
    }
}

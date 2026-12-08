use super::*;

type Convert = Box<dyn Fn(Event<'_>) -> Option<packets::Frame> + Send + Sync>;

impl WatchHub {
    pub(super) fn callback_subscription(
        &self,
        callback: PacketDetailCallback,
        complete: Option<Doorbell>,
    ) -> Result<u64> {
        self.worker(
            false,
            Box::new(|event| match event {
                Event::Data(bytes, meta) => Some(packets::Frame::new(bytes, meta)),
                _ => None,
            }),
            callback,
            complete,
        )
    }

    #[cfg(target_family = "wasm")]
    pub(super) fn worker(
        &self,
        block: bool,
        convert: Convert,
        callback: PacketDetailCallback,
        complete: Option<Doorbell>,
    ) -> Result<u64> {
        self.0
            .add(
                block,
                false,
                Box::new(move |event| {
                    if let Some(frame) = convert(event) {
                        callback(&frame.bytes, frame.meta);
                    }
                    if let Event::End {
                        disconnected: true, ..
                    } = event
                    {
                        if let Some(complete) = &complete {
                            complete();
                        }
                    }
                }),
            )
            .map(|entry| entry.id)
    }

    #[cfg(not(target_family = "wasm"))]
    pub(super) fn worker(
        &self,
        block: bool,
        convert: Convert,
        callback: PacketDetailCallback,
        complete: Option<Doorbell>,
    ) -> Result<u64> {
        let mailbox = Queue::new(WatcherOptions::default());
        let sender = Sender(mailbox.clone());
        let entry = self.0.add(
            block,
            true,
            Box::new(move |event| {
                let mut item = convert(event);
                if let Some(frame) = &mut item {
                    frame.completion = super::batch::ticket();
                }
                let terminal = match event {
                    Event::End { error, .. } => Some(error.clone()),
                    _ => None,
                };
                if item.is_some() || terminal.is_some() {
                    sender.post(item, terminal);
                }
            }),
        )?;
        let worker = Worker {
            shared: Arc::downgrade(&self.0),
            entry: Arc::downgrade(&entry),
        };
        let id = entry.id;
        let result = crate::spawn_worker(
            None,
            Box::new(move || worker.run(&mailbox, callback, complete)),
        );
        if let Err(e) = result {
            let _ = self.unwatch(id);
            return Err(Error::new(ErrorCode::Io, e.to_string()));
        }
        Ok(id)
    }
}

#[cfg(not(target_family = "wasm"))]
struct Sender(Arc<Queue<packets::Frame>>);
#[cfg(not(target_family = "wasm"))]
impl Sender {
    fn post(&self, item: Option<packets::Frame>, terminal: Option<Error>) {
        self.0.update(item, terminal);
    }
}
#[cfg(not(target_family = "wasm"))]
impl Drop for Sender {
    fn drop(&mut self) {
        self.post(None, Some(Error::disconnected()));
    }
}

// One reservation covers the worker lifetime. On channel termination, drain
// queued frames before external close returns. Unwatch cancels pending calls.
#[cfg(not(target_family = "wasm"))]
struct Worker {
    shared: std::sync::Weak<Shared>,
    entry: std::sync::Weak<Entry>,
}
#[cfg(not(target_family = "wasm"))]
impl Worker {
    fn run(
        &self,
        mailbox: &Queue<packets::Frame>,
        callback: PacketDetailCallback,
        complete: Option<Doorbell>,
    ) {
        while let Some(frame) = mailbox.next() {
            if !self.invoke(|| callback(&frame.bytes, frame.meta)) {
                return;
            }
        }
        if let Some(complete) = complete {
            self.invoke(complete);
        }
    }

    fn invoke(&self, callback: impl FnOnce()) -> bool {
        let (Some(hub), Some(entry)) = (self.shared.upgrade(), self.entry.upgrade()) else {
            return false;
        };
        if entry.cancelled.load(Ordering::Acquire) {
            return false;
        }
        entry.in_flight.fetch_add(1, Ordering::Relaxed);
        let _invocation = hub.enter(&entry);
        callback();
        true
    }
}
#[cfg(not(target_family = "wasm"))]
impl Drop for Worker {
    fn drop(&mut self) {
        if let (Some(hub), Some(entry)) = (self.shared.upgrade(), self.entry.upgrade()) {
            hub.release(&entry);
        }
    }
}

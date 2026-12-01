//! Shared VM registration and scoped thread attachment for native callbacks.
use crate::PalError;
use jni::JavaVM;
pub use jni::{objects::GlobalRef, AttachGuard};
use std::sync::OnceLock;

#[derive(Default)]
pub struct JavaVmSlot(OnceLock<JavaVM>);

impl JavaVmSlot {
    pub const fn new() -> Self {
        Self(OnceLock::new())
    }

    /// Register the VM once. Repeating registration of the same VM is harmless.
    pub fn install(&self, vm: JavaVM) -> Result<(), PalError> {
        let pointer = vm.get_java_vm_pointer();
        if self.0.get_or_init(|| vm).get_java_vm_pointer() == pointer {
            Ok(())
        } else {
            Err(PalError::new("a different Java VM is already registered"))
        }
    }

    /// Only threads attached by this call are detached when the guard drops.
    pub fn attach(&self) -> Result<AttachGuard<'_>, PalError> {
        self.0
            .get()
            .ok_or_else(|| PalError::new("Java VM is not registered"))?
            .attach_current_thread()
            .map_err(|_| PalError::new("attach native thread to Java VM"))
    }
}

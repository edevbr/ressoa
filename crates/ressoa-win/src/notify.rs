//! Notification of default-device changes (`IMMNotificationClient`). The callback runs on a Windows RPC thread
//! and only raises a flag; the engine thread reads it on its next tick and does the work (spec CA1).
use crate::devices::enumerator;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::Arc;
use windows::core::{implement, PCWSTR};
use windows::Win32::Foundation::PROPERTYKEY;
use windows::Win32::Media::Audio::{
    EDataFlow, ERole, IMMDeviceEnumerator, IMMNotificationClient, IMMNotificationClient_Impl,
    DEVICE_STATE,
};

#[implement(IMMNotificationClient)]
struct Client(Arc<AtomicBool>);

impl IMMNotificationClient_Impl for Client_Impl {
    fn OnDeviceStateChanged(&self, _: &PCWSTR, _: DEVICE_STATE) -> windows::core::Result<()> {
        Ok(())
    }

    fn OnDeviceAdded(&self, _: &PCWSTR) -> windows::core::Result<()> {
        Ok(())
    }

    fn OnDeviceRemoved(&self, _: &PCWSTR) -> windows::core::Result<()> {
        Ok(())
    }

    fn OnDefaultDeviceChanged(
        &self,
        _: EDataFlow,
        _: ERole,
        _: &PCWSTR,
    ) -> windows::core::Result<()> {
        self.0.store(true, Ordering::Release);
        Ok(())
    }

    fn OnPropertyValueChanged(&self, _: &PCWSTR, _: &PROPERTYKEY) -> windows::core::Result<()> {
        Ok(())
    }
}

/// Registered for the lifetime of the value. Raised by Windows when a default device changes and by [`raise`]
/// on request; [`take`] reads and lowers it.
///
/// [`raise`]: DefaultWatcher::raise
/// [`take`]: DefaultWatcher::take
pub struct DefaultWatcher {
    enumerator: IMMDeviceEnumerator,
    client: IMMNotificationClient,
    changed: Arc<AtomicBool>,
}

impl DefaultWatcher {
    pub fn start() -> crate::Result<DefaultWatcher> {
        let changed = Arc::new(AtomicBool::new(false));
        let client: IMMNotificationClient = Client(changed.clone()).into();
        let enumerator = enumerator()?;
        // SAFETY: `client` is a valid COM object; the registration is removed in `Drop` before it is released.
        unsafe { enumerator.RegisterEndpointNotificationCallback(&client)? };
        Ok(DefaultWatcher {
            enumerator,
            client,
            changed,
        })
    }

    /// Ask for a check as if a default had changed (the engine does it after pointing the defaults of a graph).
    pub fn raise(&self) {
        self.changed.store(true, Ordering::Release);
    }

    /// True when a default device changed since the last call (a burst of changes counts once).
    pub fn take(&self) -> bool {
        self.changed.swap(false, Ordering::AcqRel)
    }
}

impl Drop for DefaultWatcher {
    fn drop(&mut self) {
        // SAFETY: unregisters the client registered in `start`; a failure leaves nothing to clean up.
        let _ = unsafe {
            self.enumerator
                .UnregisterEndpointNotificationCallback(&self.client)
        };
    }
}

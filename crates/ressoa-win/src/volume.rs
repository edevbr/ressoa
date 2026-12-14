//! Endpoint volume, mute and peak meter (`IAudioEndpointVolume`, `IAudioMeterInformation`).
use windows::Win32::Media::Audio::Endpoints::{IAudioEndpointVolume, IAudioMeterInformation};
use windows::Win32::System::Com::CLSCTX_ALL;

fn endpoint_volume(id: &str) -> crate::Result<IAudioEndpointVolume> {
    // SAFETY: activation of a documented interface on a live device.
    unsafe { crate::devices::device(id)?.Activate(CLSCTX_ALL, None) }
}

/// (scalar 0..1, muted)
pub fn get(id: &str) -> crate::Result<(f32, bool)> {
    let v = endpoint_volume(id)?;
    // SAFETY: documented getters.
    unsafe { Ok((v.GetMasterVolumeLevelScalar()?, v.GetMute()?.as_bool())) }
}

pub fn set(id: &str, scalar: f32) -> crate::Result<()> {
    let v = endpoint_volume(id)?;
    // SAFETY: documented setter; scalar clamped to the valid range.
    unsafe { v.SetMasterVolumeLevelScalar(scalar.clamp(0.0, 1.0), std::ptr::null()) }
}

pub fn set_mute(id: &str, mute: bool) -> crate::Result<()> {
    let v = endpoint_volume(id)?;
    // SAFETY: documented setter.
    unsafe { v.SetMute(mute, std::ptr::null()) }
}

/// True when the device applies volume in hardware (exclusive-mode streams still follow the volume keys).
pub fn has_hardware_volume(id: &str) -> crate::Result<bool> {
    let v = endpoint_volume(id)?;
    // SAFETY: documented getter. ENDPOINT_HARDWARE_SUPPORT_VOLUME = 1.
    unsafe { Ok(v.QueryHardwareSupport()? & 1 != 0) }
}

/// Peak meter of an endpoint (0..1). Cheap; meant for UI polling at ~30 Hz while a window is open.
pub struct Meter(IAudioMeterInformation);

impl Meter {
    pub fn open(id: &str) -> crate::Result<Meter> {
        // SAFETY: activation of a documented interface on a live device.
        unsafe { Ok(Meter(crate::devices::device(id)?.Activate(CLSCTX_ALL, None)?)) }
    }

    pub fn peak(&self) -> f32 {
        // SAFETY: documented getter.
        unsafe { self.0.GetPeakValue().unwrap_or(0.0) }
    }
}

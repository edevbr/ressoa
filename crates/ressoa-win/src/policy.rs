//! Default audio endpoints through the undocumented `IPolicyConfig` (stable since Windows 7; same interface
//! the SteelSeries Sonar backend uses). Only `SetDefaultEndpoint` is called; read-back goes through the
//! documented `IMMDeviceEnumerator::GetDefaultAudioEndpoint`.
use crate::devices::{default_id, Flow, Role};
use windows::core::{interface, IUnknown, IUnknown_Vtbl, GUID, HRESULT, HSTRING, PCWSTR};
use windows::Win32::System::Com::{CoCreateInstance, CLSCTX_ALL};

const CLSID_POLICY_CONFIG_CLIENT: GUID = GUID::from_u128(0x870af99c_171d_4f9e_af0d_e63df40c2bc9);

#[interface("f8679f50-850a-41cf-9c72-430f290290c8")]
unsafe trait IPolicyConfig: IUnknown {
    fn get_mix_format(&self, id: PCWSTR, fmt: *mut *mut u8) -> HRESULT;
    fn get_device_format(&self, id: PCWSTR, default: i32, fmt: *mut *mut u8) -> HRESULT;
    fn reset_device_format(&self, id: PCWSTR) -> HRESULT;
    fn set_device_format(&self, id: PCWSTR, endpoint: *const u8, mix: *const u8) -> HRESULT;
    fn get_processing_period(&self, id: PCWSTR, default: i32, def: *mut i64, min: *mut i64) -> HRESULT;
    fn set_processing_period(&self, id: PCWSTR, period: *const i64) -> HRESULT;
    fn get_share_mode(&self, id: PCWSTR, mode: *mut u8) -> HRESULT;
    fn set_share_mode(&self, id: PCWSTR, mode: *const u8) -> HRESULT;
    fn get_property_value(&self, id: PCWSTR, fx_store: i32, key: *const u8, value: *mut u8) -> HRESULT;
    fn set_property_value(&self, id: PCWSTR, fx_store: i32, key: *const u8, value: *const u8) -> HRESULT;
    fn set_default_endpoint(&self, id: PCWSTR, role: i32) -> HRESULT;
}

/// Make `id` the default endpoint for `role`, then read it back.
pub fn set_default(id: &str, flow: Flow, role: Role) -> crate::Result<()> {
    // SAFETY: undocumented but stable COM interface; vtable layout matches Windows 7..11 (Sonar and
    // EarTrumpet use the same). Only `set_default_endpoint` is invoked.
    unsafe {
        let pc: IPolicyConfig = CoCreateInstance(&CLSID_POLICY_CONFIG_CLIENT, None, CLSCTX_ALL)?;
        let wid = HSTRING::from(id);
        pc.set_default_endpoint(PCWSTR(wid.as_ptr()), role.raw().0).ok()?;
    }
    if default_id(flow, role)? == id {
        Ok(())
    } else {
        Err(windows::core::Error::new(HRESULT(0x8000_4005u32 as i32), "default endpoint read-back mismatch"))
    }
}

/// Snapshot of the three default render roles and the capture defaults.
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct Defaults {
    pub render_console: String,
    pub render_multimedia: String,
    pub render_communications: String,
    pub capture_console: String,
    pub capture_communications: String,
}

pub fn read_defaults() -> crate::Result<Defaults> {
    Ok(Defaults {
        render_console: default_id(Flow::Render, Role::Console)?,
        render_multimedia: default_id(Flow::Render, Role::Multimedia)?,
        render_communications: default_id(Flow::Render, Role::Communications)?,
        capture_console: default_id(Flow::Capture, Role::Console)?,
        capture_communications: default_id(Flow::Capture, Role::Communications)?,
    })
}

/// Apply a full snapshot (used to restore the physical defaults on exit or crash).
pub fn apply_defaults(d: &Defaults) -> crate::Result<()> {
    set_default(&d.render_console, Flow::Render, Role::Console)?;
    set_default(&d.render_multimedia, Flow::Render, Role::Multimedia)?;
    set_default(&d.render_communications, Flow::Render, Role::Communications)?;
    set_default(&d.capture_console, Flow::Capture, Role::Console)?;
    set_default(&d.capture_communications, Flow::Capture, Role::Communications)?;
    Ok(())
}

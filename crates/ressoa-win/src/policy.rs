//! Default audio endpoints, endpoint visibility and endpoint names through the undocumented `IPolicyConfig`
//! (stable since Windows 7; same interface the SteelSeries Sonar backend uses). Only `SetDefaultEndpoint`,
//! `SetEndpointVisibility` and `SetPropertyValue` (the endpoint description) are called; read-back goes through
//! the documented `IMMDeviceEnumerator`.
use crate::devices::{default_id, Flow, Role};
use windows::core::{interface, IUnknown, IUnknown_Vtbl, GUID, HRESULT, HSTRING, PCWSTR};
use windows::Win32::Devices::FunctionDiscovery::PKEY_Device_DeviceDesc;
use windows::Win32::Foundation::PROPERTYKEY;
use windows::Win32::System::Com::StructuredStorage::PROPVARIANT;
use windows::Win32::System::Com::{CoCreateInstance, CLSCTX_ALL};
use windows::Win32::System::Variant::VT_LPWSTR;
use windows::Win32::UI::Shell::SHStrDupW;

const CLSID_POLICY_CONFIG_CLIENT: GUID = GUID::from_u128(0x870af99c_171d_4f9e_af0d_e63df40c2bc9);

#[interface("f8679f50-850a-41cf-9c72-430f290290c8")]
unsafe trait IPolicyConfig: IUnknown {
    fn get_mix_format(&self, id: PCWSTR, fmt: *mut *mut u8) -> HRESULT;
    fn get_device_format(&self, id: PCWSTR, default: i32, fmt: *mut *mut u8) -> HRESULT;
    fn reset_device_format(&self, id: PCWSTR) -> HRESULT;
    fn set_device_format(&self, id: PCWSTR, endpoint: *const u8, mix: *const u8) -> HRESULT;
    fn get_processing_period(
        &self,
        id: PCWSTR,
        default: i32,
        def: *mut i64,
        min: *mut i64,
    ) -> HRESULT;
    fn set_processing_period(&self, id: PCWSTR, period: *const i64) -> HRESULT;
    fn get_share_mode(&self, id: PCWSTR, mode: *mut u8) -> HRESULT;
    fn set_share_mode(&self, id: PCWSTR, mode: *const u8) -> HRESULT;
    fn get_property_value(
        &self,
        id: PCWSTR,
        fx_store: i32,
        key: *const u8,
        value: *mut u8,
    ) -> HRESULT;
    fn set_property_value(
        &self,
        id: PCWSTR,
        fx_store: i32,
        key: *const u8,
        value: *const u8,
    ) -> HRESULT;
    fn set_default_endpoint(&self, id: PCWSTR, role: i32) -> HRESULT;
    fn set_endpoint_visibility(&self, id: PCWSTR, visible: i32) -> HRESULT;
}

fn policy() -> crate::Result<IPolicyConfig> {
    // SAFETY: standard COM activation of the policy client.
    unsafe { CoCreateInstance(&CLSID_POLICY_CONFIG_CLIENT, None, CLSCTX_ALL) }
}

/// Show (`visible`) the disabled, or hide the active, SteelSeries virtual endpoints whose role is in `roles`
/// (render and capture). Returns how many changed. Sonar hides them all on a clean exit and hides the
/// Media and Aux endpoints while those channels are off.
pub fn set_virtual_visible(roles: &[u32], visible: bool) -> crate::Result<usize> {
    let list = if visible {
        crate::devices::list_disabled
    } else {
        crate::devices::list
    };
    let mut eps = list(Flow::Render)?;
    eps.extend(list(Flow::Capture)?);
    let pc = policy()?;
    let mut n = 0;
    for ep in eps
        .iter()
        .filter(|e| e.vad_role.is_some_and(|r| roles.contains(&r)))
    {
        let wid = HSTRING::from(ep.id.as_str());
        // SAFETY: same interface as below; `SetEndpointVisibility` follows `SetDefaultEndpoint` in the vtable.
        unsafe {
            pc.set_endpoint_visibility(PCWSTR(wid.as_ptr()), visible as i32)
                .ok()?
        };
        n += 1;
    }
    Ok(n)
}

/// Make `id` the default endpoint for `role`, then read it back.
pub fn set_default(id: &str, flow: Flow, role: Role) -> crate::Result<()> {
    // SAFETY: undocumented but stable COM interface; vtable layout matches Windows 7..11 (Sonar and
    // EarTrumpet use the same). Only `set_default_endpoint` and `set_endpoint_visibility` are invoked.
    unsafe {
        let pc = policy()?;
        let wid = HSTRING::from(id);
        pc.set_default_endpoint(PCWSTR(wid.as_ptr()), role.raw().0)
            .ok()?;
    }
    if default_id(flow, role)? == id {
        Ok(())
    } else {
        Err(windows::core::Error::new(
            HRESULT(0x8000_4005u32 as i32),
            "default endpoint read-back mismatch",
        ))
    }
}

/// Rename an endpoint: sets `PKEY_Device_DeviceDesc`, the part of the friendly name before the adapter name.
/// Works without administrator rights; `name` must not be empty.
pub fn set_device_desc(id: &str, name: &str) -> crate::Result<()> {
    let (wid, wname) = (HSTRING::from(id), HSTRING::from(name));
    // SAFETY: same interface as above. The PROPVARIANT owns a CoTaskMem copy of the name (VT_LPWSTR) that
    // `PropVariantClear` frees when it drops; the key and the variant outlive the call.
    unsafe {
        let mut value = PROPVARIANT::default();
        let raw = &mut *value.Anonymous.Anonymous;
        raw.vt = VT_LPWSTR;
        raw.Anonymous.pwszVal = SHStrDupW(&wname)?;
        let key: *const PROPERTYKEY = &PKEY_Device_DeviceDesc;
        policy()?
            .set_property_value(
                PCWSTR(wid.as_ptr()),
                0,
                key.cast(),
                std::ptr::from_ref(&value).cast(),
            )
            .ok()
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

//! Audio endpoint enumeration and lookup (by id, by the role of the Ressoa virtual devices, defaults).
use crate::com::take_pwstr;
use crate::role;
use windows::core::{GUID, HSTRING};
use windows::Win32::Devices::FunctionDiscovery::{
    PKEY_Device_DeviceDesc, PKEY_Device_FriendlyName,
};
use windows::Win32::Foundation::PROPERTYKEY;
use windows::Win32::Media::Audio::{
    eCapture, eCommunications, eConsole, eMultimedia, eRender, EDataFlow, ERole, IMMDevice,
    IMMDeviceEnumerator, MMDeviceEnumerator, DEVICE_STATE, DEVICE_STATE_ACTIVE,
    DEVICE_STATE_DISABLED,
};
use windows::Win32::System::Com::StructuredStorage::{
    PropVariantClear, PropVariantToStringAlloc, PropVariantToUInt32, PROPVARIANT,
};
use windows::Win32::System::Com::{CoCreateInstance, CLSCTX_ALL, STGM_READ};

/// `PKEY_Ressoa_Role` written by the RessoaAudio INF on each virtual endpoint (VT_UI4: chat 1, game 2,
/// microphone 3, media 5, aux 6). Same key as in `driver/README.md`.
pub const PKEY_RESSOA_ROLE: PROPERTYKEY = PROPERTYKEY {
    fmtid: GUID::from_u128(0x8bb51d52_cdc3_49f2_b5c0_f005db629f79),
    pid: 1,
};
/// What Windows shows in parentheses after the endpoint name: the device name of the driver (`Ressoa Audio` in
/// its INF). Only endpoints with it are looked up in the registry when the property store has no role.
const ADAPTER_SUFFIX: &str = "(Ressoa Audio)";
/// Microphone loop endpoint (render side and capture side share this role).
pub const ROLE_MIC: u32 = 3;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Flow {
    Render,
    Capture,
}

impl Flow {
    pub(crate) fn raw(self) -> EDataFlow {
        match self {
            Flow::Render => eRender,
            Flow::Capture => eCapture,
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Role {
    Console,
    Multimedia,
    Communications,
}

impl Role {
    pub(crate) fn raw(self) -> ERole {
        match self {
            Role::Console => eConsole,
            Role::Multimedia => eMultimedia,
            Role::Communications => eCommunications,
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Endpoint {
    pub id: String,
    pub name: String,
    pub flow: Flow,
    /// `Some(role)` for the Ressoa virtual endpoints, `None` for physical devices.
    pub role: Option<u32>,
}

impl Endpoint {
    pub fn is_virtual(&self) -> bool {
        self.role.is_some()
    }
}

pub fn enumerator() -> crate::Result<IMMDeviceEnumerator> {
    // SAFETY: standard COM activation; caller initialized COM on this thread.
    unsafe { CoCreateInstance(&MMDeviceEnumerator, None, CLSCTX_ALL) }
}

pub fn device(id: &str) -> crate::Result<IMMDevice> {
    // SAFETY: COM call with a valid HSTRING.
    unsafe { enumerator()?.GetDevice(&HSTRING::from(id)) }
}

/// `PKEY_Device_DeviceDesc` of an endpoint: its own name, the part of the friendly name before the adapter name
/// ("Speakers" in "Speakers (PRO X 2 LIGHTSPEED)"). Works for hidden endpoints too.
pub fn device_desc(id: &str) -> crate::Result<String> {
    // SAFETY: COM calls on a live IMMDevice; the PROPVARIANT is cleared when it drops, the string freed here.
    unsafe {
        let store = device(id)?.OpenPropertyStore(STGM_READ)?;
        let desc: PROPVARIANT = store.GetValue(&PKEY_Device_DeviceDesc)?;
        Ok(PropVariantToStringAlloc(&desc)
            .map(take_pwstr)
            .unwrap_or_default())
    }
}

fn read_endpoint(dev: &IMMDevice, flow: Flow) -> crate::Result<Endpoint> {
    // SAFETY: COM calls on a live IMMDevice; PROPVARIANTs are cleared and strings freed after use.
    unsafe {
        let id = take_pwstr(dev.GetId()?);
        let store = dev.OpenPropertyStore(STGM_READ)?;
        let mut name: PROPVARIANT = store.GetValue(&PKEY_Device_FriendlyName)?;
        let text = PropVariantToStringAlloc(&name)
            .map(take_pwstr)
            .unwrap_or_default();
        let _ = PropVariantClear(&mut name);
        let mut prop: PROPVARIANT = store.GetValue(&PKEY_RESSOA_ROLE)?;
        let stored = PropVariantToUInt32(&prop).ok().filter(|r| *r != 0);
        let _ = PropVariantClear(&mut prop);
        let role = stored.or_else(|| {
            text.ends_with(ADAPTER_SUFFIX)
                .then(|| role::from_topology(dev))
                .flatten()
        });
        Ok(Endpoint {
            id,
            name: text,
            flow,
            role,
        })
    }
}

fn list_state(flow: Flow, state: DEVICE_STATE) -> crate::Result<Vec<Endpoint>> {
    // SAFETY: COM enumeration; each item is read through `read_endpoint`.
    unsafe {
        let coll = enumerator()?.EnumAudioEndpoints(flow.raw(), state)?;
        let mut out = Vec::new();
        for i in 0..coll.GetCount()? {
            if let Ok(ep) = read_endpoint(&coll.Item(i)?, flow) {
                out.push(ep);
            }
        }
        Ok(out)
    }
}

/// Active endpoints of one flow, in system order.
pub fn list(flow: Flow) -> crate::Result<Vec<Endpoint>> {
    list_state(flow, DEVICE_STATE_ACTIVE)
}

/// Disabled endpoints of one flow (a virtual endpoint the user or `policy::set_virtual_visible` turned off).
pub fn list_disabled(flow: Flow) -> crate::Result<Vec<Endpoint>> {
    list_state(flow, DEVICE_STATE_DISABLED)
}

/// Active Ressoa virtual endpoint with the given role.
pub fn find_virtual(flow: Flow, role: u32) -> crate::Result<Option<Endpoint>> {
    Ok(list(flow)?.into_iter().find(|e| e.role == Some(role)))
}

/// First active physical endpoint from `priority`; falls back to the first active physical endpoint.
pub fn pick_physical(flow: Flow, priority: &[String]) -> crate::Result<Option<Endpoint>> {
    let all: Vec<Endpoint> = list(flow)?
        .into_iter()
        .filter(|e| !e.is_virtual())
        .collect();
    let preferred = priority
        .iter()
        .find_map(|id| all.iter().find(|e| &e.id == id).cloned());
    Ok(preferred.or_else(|| all.into_iter().next()))
}

/// Id of the current default endpoint for `flow`/`role`.
pub fn default_id(flow: Flow, role: Role) -> crate::Result<String> {
    // SAFETY: COM call; string freed by `take_pwstr`.
    unsafe {
        Ok(take_pwstr(
            enumerator()?
                .GetDefaultAudioEndpoint(flow.raw(), role.raw())?
                .GetId()?,
        ))
    }
}

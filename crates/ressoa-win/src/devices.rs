//! Audio endpoint enumeration and lookup (by id, by SteelSeries virtual-device role, defaults).
use crate::com::take_pwstr;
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

/// `PKEY_SS_VAD_ROLE` written by the SteelSeries Sonar VAD INF on each virtual endpoint (chat 1, game 2,
/// chat capture 3, stream 4, media 5, aux 6).
pub const PKEY_SS_VAD_ROLE: PROPERTYKEY = PROPERTYKEY {
    fmtid: GUID::from_u128(0xf141e7cc_921b_466d_802f_879d6d4aec17),
    pid: 0,
};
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
    /// `Some(role)` for SteelSeries virtual endpoints, `None` for physical devices.
    pub vad_role: Option<u32>,
}

impl Endpoint {
    pub fn is_virtual(&self) -> bool {
        self.vad_role.is_some()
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
        let mut role: PROPVARIANT = store.GetValue(&PKEY_SS_VAD_ROLE)?;
        let vad_role = PropVariantToUInt32(&role).ok().filter(|r| *r != 0);
        let _ = PropVariantClear(&mut role);
        Ok(Endpoint {
            id,
            name: text,
            flow,
            vad_role,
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

/// Disabled endpoints of one flow (Sonar disables its virtual endpoints when it shuts down cleanly).
pub fn list_disabled(flow: Flow) -> crate::Result<Vec<Endpoint>> {
    list_state(flow, DEVICE_STATE_DISABLED)
}

/// Active SteelSeries virtual endpoint with the given role.
pub fn find_virtual(flow: Flow, role: u32) -> crate::Result<Option<Endpoint>> {
    Ok(list(flow)?.into_iter().find(|e| e.vad_role == Some(role)))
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

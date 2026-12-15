//! Role of a Ressoa endpoint read from the registry key of its topology interface (`EP\0`), the fallback for when
//! Windows does not copy the INF property into the property store of the endpoint (`driver/README.md`).
use crate::com::take_pwstr;
use windows::core::{Interface, HSTRING};
use windows::Win32::Devices::DeviceAndDriverInstallation::{
    SetupDiCreateDeviceInfoList, SetupDiDestroyDeviceInfoList, SetupDiOpenDeviceInterfaceRegKey,
    SetupDiOpenDeviceInterfaceW, HDEVINFO, SP_DEVICE_INTERFACE_DATA,
};
use windows::Win32::Foundation::ERROR_SUCCESS;
use windows::Win32::Media::Audio::{IDeviceTopology, IMMDevice, IPart};
use windows::Win32::System::Com::CLSCTX_ALL;
use windows::Win32::System::Registry::{RegCloseKey, RegGetValueW, KEY_READ, RRF_RT_REG_DWORD};

/// Subkey of the interface key where the INF writes the endpoint properties.
const EP_KEY: &str = r"EP\0";
/// Name of the value: the property key `{fmtid},pid` as text (`PKEY_Ressoa_Role` in the INF).
const ROLE_VALUE: &str = "{8BB51D52-CDC3-49F2-B5C0-F005DB629F79},1";

/// The role stored for `dev`: the endpoint is connected to the adapter's topology filter, whose interface key
/// holds `EP\0`.
pub(crate) fn from_topology(dev: &IMMDevice) -> Option<u32> {
    let path = adapter_interface(dev)?;
    // SAFETY: SetupAPI calls on a device info set made here and destroyed before returning.
    unsafe {
        let set = SetupDiCreateDeviceInfoList(None, None).ok()?;
        let role = read_role(set, &path);
        let _ = SetupDiDestroyDeviceInfoList(set);
        role
    }
}

/// Device interface path of the adapter filter behind the endpoint.
fn adapter_interface(dev: &IMMDevice) -> Option<String> {
    // SAFETY: COM calls on live objects; the returned string is freed by `take_pwstr`.
    unsafe {
        let endpoint: IDeviceTopology = dev.Activate(CLSCTX_ALL, None).ok()?;
        let part: IPart = endpoint
            .GetConnector(0)
            .ok()?
            .GetConnectedTo()
            .ok()?
            .cast()
            .ok()?;
        Some(take_pwstr(
            part.GetTopologyObject().ok()?.GetDeviceId().ok()?,
        ))
    }
}

/// # Safety
/// `set` is a live device info set.
unsafe fn read_role(set: HDEVINFO, path: &str) -> Option<u32> {
    let mut iface = SP_DEVICE_INTERFACE_DATA {
        cbSize: size_of::<SP_DEVICE_INTERFACE_DATA>() as u32,
        ..Default::default()
    };
    // SAFETY: `iface` is initialized with its size; the key is closed right after the read.
    unsafe {
        SetupDiOpenDeviceInterfaceW(set, &HSTRING::from(path), 0, Some(&mut iface)).ok()?;
        let key = SetupDiOpenDeviceInterfaceRegKey(set, &iface, None, KEY_READ.0).ok()?;
        let mut value = 0u32;
        let mut len = size_of::<u32>() as u32;
        let rc = RegGetValueW(
            key,
            &HSTRING::from(EP_KEY),
            &HSTRING::from(ROLE_VALUE),
            RRF_RT_REG_DWORD,
            None,
            Some((&raw mut value).cast()),
            Some(&mut len),
        );
        let _ = RegCloseKey(key);
        (rc == ERROR_SUCCESS).then_some(value).filter(|r| *r != 0)
    }
}

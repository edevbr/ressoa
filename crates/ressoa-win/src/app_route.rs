//! Output device of one program, through the call the Windows volume mixer ("App volume and device preferences")
//! makes. Windows 11 (21H2 and later) exposes it in the undocumented WinRT factory
//! `Windows.Media.Internal.AudioPolicyConfig`, interface `IAudioPolicyConfigFactory`. Windows keeps the choice
//! per executable and applies it to the streams the program opens later; the streams it has open now move too.
//!
//! The interface id, the vtable order (the 3 `IInspectable` slots and 19 more methods before
//! `SetPersistedDefaultAudioEndpoint`)
//! and the shape of the device id come from EarTrumpet (MIT, <https://github.com/File-New-Project/EarTrumpet>):
//! `EarTrumpet/Interop/MMDeviceAPI/IAudioPolicyConfigFactoryVariantFor21H2.cs`,
//! `EarTrumpet/Interop/Helpers/AudioPolicyConfigFactoryImplFor21H2.cs` and
//! `EarTrumpet/DataModel/WindowsAudio/Internal/AudioPolicyConfigService.cs`.
use core::ffi::c_void;
use windows::core::{interface, IUnknown, IUnknown_Vtbl, HRESULT, HSTRING};
use windows::Win32::Media::Audio::{eConsole, eMultimedia, eRender, EDataFlow, ERole};
use windows::Win32::System::WinRT::RoGetActivationFactory;

const FACTORY: &str = "Windows.Media.Internal.AudioPolicyConfig";

#[interface("ab3d4648-e242-459f-b02f-541c70306324")]
unsafe trait IAudioPolicyConfigFactory: IUnknown {
    // WinRT factories start with the three `IInspectable` slots (`GetIids`, `GetRuntimeClassName`,
    // `GetTrustLevel`) and then come 19 methods before the one used here (volume groups, ringer vibrate, preferred
    // chat application): vtable padding only, never called. The parent is `IUnknown` because the macro has no
    // `IInspectable`; EarTrumpet pads the vtable the same way.
    fn pad_iids(&self) -> HRESULT;
    fn pad_class_name(&self) -> HRESULT;
    fn pad_trust_level(&self) -> HRESULT;
    fn pad00(&self) -> HRESULT;
    fn pad01(&self) -> HRESULT;
    fn pad02(&self) -> HRESULT;
    fn pad03(&self) -> HRESULT;
    fn pad04(&self) -> HRESULT;
    fn pad05(&self) -> HRESULT;
    fn pad06(&self) -> HRESULT;
    fn pad07(&self) -> HRESULT;
    fn pad08(&self) -> HRESULT;
    fn pad09(&self) -> HRESULT;
    fn pad10(&self) -> HRESULT;
    fn pad11(&self) -> HRESULT;
    fn pad12(&self) -> HRESULT;
    fn pad13(&self) -> HRESULT;
    fn pad14(&self) -> HRESULT;
    fn pad15(&self) -> HRESULT;
    fn pad16(&self) -> HRESULT;
    fn pad17(&self) -> HRESULT;
    fn pad18(&self) -> HRESULT;
    /// `device` is an `HSTRING` (null clears the choice of the program).
    fn set_persisted_default_audio_endpoint(
        &self,
        pid: u32,
        flow: EDataFlow,
        role: ERole,
        device: *mut c_void,
    ) -> HRESULT;
}

/// Device id the policy call takes for a render endpoint: `\\?\SWD#MMDEVAPI#<endpoint id>#{e6327cad-...}`
/// (the last part is the render audio device interface class). An empty id stays empty: it means "no choice".
pub fn persisted_id(endpoint_id: &str) -> String {
    if endpoint_id.is_empty() {
        return String::new();
    }
    format!(r"\\?\SWD#MMDEVAPI#{endpoint_id}#{{e6327cad-dcec-4949-ae8a-991e976a79d2}}")
}

/// Plays program `pid` on render endpoint `endpoint_id` (Console and Multimedia roles), now and in later runs of
/// the same executable. An empty `endpoint_id` removes the choice: the program goes back to the Windows default.
/// Needs COM initialized on the calling thread.
pub fn set_output(pid: u32, endpoint_id: &str) -> crate::Result<()> {
    let device = HSTRING::from(persisted_id(endpoint_id));
    // SAFETY: the factory is activated by name with the interface id above and called in the vtable order verified
    // against EarTrumpet; `device` is a valid (or null) HSTRING that outlives both calls, and the callee only reads it.
    unsafe {
        let factory: IAudioPolicyConfigFactory = RoGetActivationFactory(&HSTRING::from(FACTORY))?;
        for role in [eConsole, eMultimedia] {
            factory
                .set_persisted_default_audio_endpoint(
                    pid,
                    eRender,
                    role,
                    core::mem::transmute_copy::<HSTRING, *mut c_void>(&device),
                )
                .ok()?;
        }
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn render_endpoint_id_is_wrapped_in_the_device_interface_path() {
        assert_eq!(
            persisted_id("{0.0.0.00000000}.{2f3c1a3e-9b0d-4d57-8d51-3c0a77f1b2aa}"),
            r"\\?\SWD#MMDEVAPI#{0.0.0.00000000}.{2f3c1a3e-9b0d-4d57-8d51-3c0a77f1b2aa}#{e6327cad-dcec-4949-ae8a-991e976a79d2}"
        );
    }

    #[test]
    fn an_empty_id_means_no_choice() {
        assert_eq!(persisted_id(""), "");
    }
}

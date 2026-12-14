//! Audio sessions of an endpoint and real-time thread registration.
use windows::core::w;
use windows::Win32::Media::Audio::{AudioSessionStateActive, IAudioSessionManager2};
use windows::Win32::System::Com::CLSCTX_ALL;
use windows::Win32::System::Threading::AvSetMmThreadCharacteristicsW;

/// Number of active sessions on endpoint `id` (for a capture endpoint: apps recording from it now).
pub fn active_sessions(id: &str) -> crate::Result<usize> {
    // SAFETY: documented COM calls on a live device; the enumerator is a snapshot.
    unsafe {
        let mgr: IAudioSessionManager2 = crate::devices::device(id)?.Activate(CLSCTX_ALL, None)?;
        let list = mgr.GetSessionEnumerator()?;
        let mut n = 0;
        for i in 0..list.GetCount()? {
            if list.GetSession(i)?.GetState()? == AudioSessionStateActive {
                n += 1;
            }
        }
        Ok(n)
    }
}

/// Register the calling thread with MMCSS as "Pro Audio" (best effort; the handle lives as long as the thread).
pub fn pro_audio_thread() {
    let mut index = 0u32;
    // SAFETY: registers the current thread; on failure the thread simply keeps its normal priority.
    unsafe {
        let _ = AvSetMmThreadCharacteristicsW(w!("Pro Audio"), &mut index);
    }
}

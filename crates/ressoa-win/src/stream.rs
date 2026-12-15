//! WASAPI streams used by the engine: physical render (exclusive or shared), endpoint loopback of the
//! virtual channels, physical capture (mic) and silent keep-alive streams. All I/O methods are allocation-free
//! and meant for the real-time thread; construction and teardown happen on the control thread.
use std::ptr;
use windows::core::Interface;
use windows::Win32::Foundation::{CloseHandle, HANDLE, WAIT_OBJECT_0};
use windows::Win32::Media::Audio::{
    AudioCategory_Other, AudioClientProperties, IAudioCaptureClient, IAudioClient, IAudioClient2,
    IAudioClient3, IAudioRenderClient, AUDCLNT_BUFFERFLAGS_DATA_DISCONTINUITY,
    AUDCLNT_BUFFERFLAGS_SILENT, AUDCLNT_SHAREMODE_EXCLUSIVE, AUDCLNT_SHAREMODE_SHARED,
    AUDCLNT_STREAMFLAGS_AUTOCONVERTPCM, AUDCLNT_STREAMFLAGS_EVENTCALLBACK,
    AUDCLNT_STREAMFLAGS_LOOPBACK, AUDCLNT_STREAMFLAGS_SRC_DEFAULT_QUALITY,
    AUDCLNT_STREAMOPTIONS_RAW, WAVEFORMATEX, WAVEFORMATEXTENSIBLE, WAVEFORMATEXTENSIBLE_0,
};
use windows::Win32::Media::KernelStreaming::{KSDATAFORMAT_SUBTYPE_PCM, WAVE_FORMAT_EXTENSIBLE};
use windows::Win32::Media::Multimedia::KSDATAFORMAT_SUBTYPE_IEEE_FLOAT;
use windows::Win32::System::Com::{CoTaskMemFree, CLSCTX_ALL};
use windows::Win32::System::Threading::{CreateEventW, WaitForSingleObject};

pub const AUDCLNT_E_DEVICE_INVALIDATED: i32 = 0x8889_0004u32 as i32;
pub const AUDCLNT_E_DEVICE_IN_USE: i32 = 0x8889_000Au32 as i32;
const AUDCLNT_E_BUFFER_SIZE_NOT_ALIGNED: i32 = 0x8889_0019u32 as i32;

/// PCM sample encoding of a stream.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Sample {
    F32,
    /// 32-bit container, `valid` significant bits (24 or 32).
    I32 {
        valid: u16,
    },
    I24Packed,
    I16,
}

impl Sample {
    pub fn bytes(self) -> usize {
        match self {
            Sample::F32 | Sample::I32 { .. } => 4,
            Sample::I24Packed => 3,
            Sample::I16 => 2,
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Format {
    pub rate: u32,
    pub channels: u16,
    pub sample: Sample,
    /// Speaker mask (`SPEAKER_FRONT_LEFT` = 1, ...).
    pub mask: u32,
}

impl Format {
    pub fn frame_bytes(&self) -> usize {
        self.sample.bytes() * self.channels as usize
    }

    pub fn to_wfx(self) -> WAVEFORMATEXTENSIBLE {
        let (bits, valid, sub) = match self.sample {
            Sample::F32 => (32, 32, KSDATAFORMAT_SUBTYPE_IEEE_FLOAT),
            Sample::I32 { valid } => (32, valid, KSDATAFORMAT_SUBTYPE_PCM),
            Sample::I24Packed => (24, 24, KSDATAFORMAT_SUBTYPE_PCM),
            Sample::I16 => (16, 16, KSDATAFORMAT_SUBTYPE_PCM),
        };
        let block = (bits / 8) * self.channels;
        WAVEFORMATEXTENSIBLE {
            Format: WAVEFORMATEX {
                wFormatTag: WAVE_FORMAT_EXTENSIBLE as u16,
                nChannels: self.channels,
                nSamplesPerSec: self.rate,
                nAvgBytesPerSec: self.rate * block as u32,
                nBlockAlign: block,
                wBitsPerSample: bits,
                cbSize: 22,
            },
            Samples: WAVEFORMATEXTENSIBLE_0 {
                wValidBitsPerSample: valid,
            },
            dwChannelMask: self.mask,
            SubFormat: sub,
        }
    }

    /// Parse a mix format returned by WASAPI.
    ///
    /// # Safety
    /// `p` must point to a valid WAVEFORMATEX (or WAVEFORMATEXTENSIBLE when `cbSize >= 22`).
    pub unsafe fn from_ptr(p: *const WAVEFORMATEX) -> Format {
        let w = ptr::read_unaligned(p);
        let ext = (w.wFormatTag == WAVE_FORMAT_EXTENSIBLE as u16 && w.cbSize >= 22)
            .then(|| ptr::read_unaligned(p as *const WAVEFORMATEXTENSIBLE));
        let float = ext.map_or(w.wFormatTag == 3, |e| {
            let sub = e.SubFormat;
            sub == KSDATAFORMAT_SUBTYPE_IEEE_FLOAT
        });
        let valid = ext.map_or(w.wBitsPerSample, |e| e.Samples.wValidBitsPerSample);
        let sample = match (float, w.wBitsPerSample) {
            (true, _) => Sample::F32,
            (false, 32) => Sample::I32 { valid },
            (false, 24) => Sample::I24Packed,
            _ => Sample::I16,
        };
        let mask = ext.map_or(default_mask(w.nChannels), |e| e.dwChannelMask);
        Format {
            rate: w.nSamplesPerSec,
            channels: w.nChannels,
            sample,
            mask,
        }
    }
}

pub fn default_mask(channels: u16) -> u32 {
    match channels {
        1 => 0x4,
        2 => 0x3,
        6 => 0x3F,
        8 => 0x63F,
        _ => (1u32 << channels) - 1,
    }
}

fn client(id: &str) -> crate::Result<IAudioClient> {
    // SAFETY: activation of a documented interface on a live device.
    unsafe { crate::devices::device(id)?.Activate(CLSCTX_ALL, None) }
}

/// Mix format of an endpoint (shared-mode engine format).
pub fn mix_format(id: &str) -> crate::Result<Format> {
    let c = client(id)?;
    // SAFETY: GetMixFormat returns a CoTaskMem block we parse and free.
    unsafe {
        let p = c.GetMixFormat()?;
        let f = Format::from_ptr(p);
        CoTaskMemFree(Some(p as _));
        Ok(f)
    }
}

/// (default, minimum) device period in 100-ns units.
pub fn device_period(id: &str) -> crate::Result<(i64, i64)> {
    let c = client(id)?;
    let (mut d, mut m) = (0i64, 0i64);
    // SAFETY: out-params are valid locals.
    unsafe { c.GetDevicePeriod(Some(&mut d), Some(&mut m))? };
    Ok((d, m))
}

/// Shared-mode engine periods in frames: (default, fundamental, min, max), Windows 10+.
pub fn shared_engine_period(id: &str) -> crate::Result<(u32, u32, u32, u32)> {
    let c: IAudioClient3 = client(id)?.cast()?;
    // SAFETY: mix format pointer is valid for the call and freed after it.
    unsafe {
        let p = c.GetMixFormat()?;
        let (mut a, mut b, mut cc, mut d) = (0u32, 0u32, 0u32, 0u32);
        let r = c.GetSharedModeEnginePeriod(p, &mut a, &mut b, &mut cc, &mut d);
        CoTaskMemFree(Some(p as _));
        r?;
        Ok((a, b, cc, d))
    }
}

/// The engine's processing rate. Exclusive output is opened at this rate; shared output asks Windows to
/// convert from it, so a device whose mix rate differs still works (in shared mode).
pub const RATE: u32 = 48_000;

/// Exclusive formats to try at 48 kHz, best first: stereo (the engine's mix is stereo, and fewer channels mean
/// less data per period), then the device's own channel count.
fn exclusive_candidates(mix: Format) -> Vec<Format> {
    let mut out = Vec::new();
    for ch in [2, mix.channels] {
        for s in [
            Sample::F32,
            Sample::I32 { valid: 24 },
            Sample::I32 { valid: 32 },
            Sample::I24Packed,
            Sample::I16,
        ] {
            let f = Format {
                rate: RATE,
                channels: ch,
                sample: s,
                mask: default_mask(ch),
            };
            if !out.contains(&f) {
                out.push(f);
            }
        }
    }
    out
}

/// First exclusive-mode format the device accepts.
pub fn exclusive_format(id: &str) -> crate::Result<Option<Format>> {
    let c = client(id)?;
    let mix = mix_format(id)?;
    for f in exclusive_candidates(mix) {
        let w = f.to_wfx();
        // SAFETY: valid WAVEFORMATEXTENSIBLE on the stack.
        let hr = unsafe { c.IsFormatSupported(AUDCLNT_SHAREMODE_EXCLUSIVE, &w.Format, None) };
        if hr.is_ok() && hr.0 == 0 {
            return Ok(Some(f));
        }
    }
    Ok(None)
}

fn new_event() -> crate::Result<HANDLE> {
    // SAFETY: unnamed auto-reset event.
    unsafe { CreateEventW(None, false, false, None) }
}

fn set_raw(c: &IAudioClient) -> crate::Result<()> {
    let c2: IAudioClient2 = c.cast()?;
    let props = AudioClientProperties {
        cbSize: std::mem::size_of::<AudioClientProperties>() as u32,
        bIsOffload: false.into(),
        eCategory: AudioCategory_Other,
        Options: AUDCLNT_STREAMOPTIONS_RAW,
    };
    // SAFETY: documented call before Initialize.
    unsafe { c2.SetClientProperties(&props) }
}

/// How a render stream was opened.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Mode {
    Exclusive,
    Shared,
}

/// Event-driven render stream on a physical (or virtual) endpoint.
pub struct Render {
    client: IAudioClient,
    render: IAudioRenderClient,
    pub event: HANDLE,
    pub format: Format,
    pub buffer_frames: u32,
    pub mode: Mode,
}

// SAFETY: the COM objects live in the MTA; the stream is used by one thread at a time.
unsafe impl Send for Render {}

impl Render {
    /// Exclusive, event-driven, period >= device minimum. Retries once with an aligned period.
    pub fn open_exclusive(id: &str, format: Format, period_hns: i64) -> crate::Result<Render> {
        let (_, min) = device_period(id)?;
        let period = period_hns.max(min);
        match Self::try_exclusive(id, format, period) {
            Err(e) if e.code().0 == AUDCLNT_E_BUFFER_SIZE_NOT_ALIGNED => {
                Self::try_exclusive_aligned(id, format, period)
            }
            other => other,
        }
    }

    fn try_exclusive(id: &str, format: Format, period: i64) -> crate::Result<Render> {
        let c = client(id)?;
        let w = format.to_wfx();
        // SAFETY: exclusive event-driven init: buffer duration == periodicity (documented requirement).
        unsafe {
            c.Initialize(
                AUDCLNT_SHAREMODE_EXCLUSIVE,
                AUDCLNT_STREAMFLAGS_EVENTCALLBACK,
                period,
                period,
                &w.Format,
                None,
            )?;
        }
        Self::finish(c, format, Mode::Exclusive)
    }

    fn try_exclusive_aligned(id: &str, format: Format, period: i64) -> crate::Result<Render> {
        // Documented recovery: query the aligned buffer size from a failed client, release it, and open a
        // new client with the recomputed period.
        let c = client(id)?;
        let w = format.to_wfx();
        // SAFETY: same as try_exclusive; the failed Initialize still reports the aligned size.
        let frames = unsafe {
            let _ = c.Initialize(
                AUDCLNT_SHAREMODE_EXCLUSIVE,
                AUDCLNT_STREAMFLAGS_EVENTCALLBACK,
                period,
                period,
                &w.Format,
                None,
            );
            c.GetBufferSize()?
        };
        drop(c);
        let aligned = (10_000_000f64 * frames as f64 / format.rate as f64 + 0.5) as i64;
        Self::try_exclusive(id, format, aligned)
    }

    /// Shared, event-driven, 48 kHz stereo float converted by Windows to the device format; optional RAW
    /// (bypasses the device's stream effects).
    pub fn open_shared(id: &str, raw: bool, buffer_hns: i64) -> crate::Result<Render> {
        let c = client(id)?;
        if raw {
            let _ = set_raw(&c);
        }
        let format = Format {
            rate: RATE,
            channels: 2,
            sample: Sample::F32,
            mask: default_mask(2),
        };
        let w = format.to_wfx();
        let flags = AUDCLNT_STREAMFLAGS_EVENTCALLBACK
            | AUDCLNT_STREAMFLAGS_AUTOCONVERTPCM
            | AUDCLNT_STREAMFLAGS_SRC_DEFAULT_QUALITY;
        // SAFETY: explicit float format on the stack; AUTOCONVERTPCM lets the engine convert rate and layout.
        unsafe {
            c.Initialize(
                AUDCLNT_SHAREMODE_SHARED,
                flags,
                buffer_hns,
                0,
                &w.Format,
                None,
            )?
        };
        Self::finish(c, format, Mode::Shared)
    }

    fn finish(c: IAudioClient, format: Format, mode: Mode) -> crate::Result<Render> {
        let event = new_event()?;
        // SAFETY: client initialized; event owned by the stream.
        unsafe {
            c.SetEventHandle(event)?;
            let buffer_frames = c.GetBufferSize()?;
            let render: IAudioRenderClient = c.GetService()?;
            Ok(Render {
                client: c,
                render,
                event,
                format,
                buffer_frames,
                mode,
            })
        }
    }

    pub fn start(&self) -> crate::Result<()> {
        // SAFETY: initialized client.
        unsafe { self.client.Start() }
    }

    pub fn stop(&self) {
        // SAFETY: initialized client; errors on stop are irrelevant.
        unsafe {
            let _ = self.client.Stop();
        }
    }

    /// Frames that can be written now (exclusive event mode: always the full buffer after each event).
    pub fn writable(&self) -> crate::Result<u32> {
        if self.mode == Mode::Exclusive {
            return Ok(self.buffer_frames);
        }
        // SAFETY: initialized client.
        let pad = unsafe { self.client.GetCurrentPadding()? };
        Ok(self.buffer_frames.saturating_sub(pad))
    }

    /// Write `frames` interleaved f32 frames (`src.len() == frames * channels`), converting to the device format.
    pub fn write(&self, src: &[f32], frames: u32) -> crate::Result<()> {
        // SAFETY: GetBuffer returns `frames * frame_bytes` writable bytes until ReleaseBuffer.
        unsafe {
            let p = self.render.GetBuffer(frames)?;
            let n = frames as usize * self.format.channels as usize;
            convert_out(&src[..n], self.format.sample, p);
            self.render.ReleaseBuffer(frames, 0)
        }
    }

    /// Write silence (used to prime and to keep a stream alive).
    pub fn write_silence(&self, frames: u32) -> crate::Result<()> {
        // SAFETY: as in `write`; the SILENT flag tells the engine to ignore the content.
        unsafe {
            self.render.GetBuffer(frames)?;
            self.render
                .ReleaseBuffer(frames, AUDCLNT_BUFFERFLAGS_SILENT.0 as u32)
        }
    }

    pub fn wait(&self, ms: u32) -> bool {
        // SAFETY: valid event handle.
        unsafe { WaitForSingleObject(self.event, ms) == WAIT_OBJECT_0 }
    }
}

impl Drop for Render {
    fn drop(&mut self) {
        self.stop();
        // SAFETY: closing our own event.
        unsafe {
            let _ = CloseHandle(self.event);
        }
    }
}

/// Convert interleaved f32 to the device sample format.
///
/// # Safety
/// `dst` must have room for `src.len()` samples of `sample`.
unsafe fn convert_out(src: &[f32], sample: Sample, dst: *mut u8) {
    match sample {
        Sample::F32 => ptr::copy_nonoverlapping(src.as_ptr(), dst as *mut f32, src.len()),
        Sample::I32 { .. } => {
            let d = dst as *mut i32;
            for (i, &x) in src.iter().enumerate() {
                *d.add(i) = (x.clamp(-1.0, 1.0) as f64 * 2_147_483_647.0) as i32;
            }
        }
        Sample::I24Packed => {
            for (i, &x) in src.iter().enumerate() {
                let v = (x.clamp(-1.0, 1.0) as f64 * 8_388_607.0) as i32;
                let b = v.to_le_bytes();
                ptr::copy_nonoverlapping(b.as_ptr(), dst.add(i * 3), 3);
            }
        }
        Sample::I16 => {
            let d = dst as *mut i16;
            for (i, &x) in src.iter().enumerate() {
                *d.add(i) = (x.clamp(-1.0, 1.0) * 32767.0) as i16;
            }
        }
    }
}

/// One captured packet.
#[derive(Debug, Clone, Copy, Default)]
pub struct Packet {
    pub frames: u32,
    pub silent: bool,
    pub discontinuity: bool,
    pub qpc: u64,
}

/// Shared, polled capture: endpoint loopback of a render device, or a capture device (mic). The engine reads
/// it on the render stream's clock, so no capture event is needed.
pub struct Capture {
    client: IAudioClient,
    capture: IAudioCaptureClient,
    pub format: Format,
}

// SAFETY: see Render.
unsafe impl Send for Capture {}

impl Capture {
    /// Loopback of render endpoint `id`, converted by the engine to float `rate`/`channels`. For more than
    /// two channels Windows normalizes its downmix (stereo content in a 7.1 endpoint loses 13.5 dB); the
    /// engine uses [`Capture::open_loopback_native`] instead and downmixes itself.
    pub fn open_loopback(
        id: &str,
        rate: u32,
        channels: u16,
        buffer_hns: i64,
    ) -> crate::Result<Capture> {
        Self::open_loopback_layout(id, rate, channels, default_mask(channels), buffer_hns)
    }

    /// Loopback of render endpoint `id` in the endpoint's own channel layout, resampled by Windows to
    /// float `rate` (no channel conversion).
    pub fn open_loopback_native(id: &str, rate: u32, buffer_hns: i64) -> crate::Result<Capture> {
        let mix = mix_format(id)?;
        Self::open_loopback_layout(id, rate, mix.channels, mix.mask, buffer_hns)
    }

    fn open_loopback_layout(
        id: &str,
        rate: u32,
        channels: u16,
        mask: u32,
        buffer_hns: i64,
    ) -> crate::Result<Capture> {
        let format = Format {
            rate,
            channels,
            sample: Sample::F32,
            mask,
        };
        let flags = AUDCLNT_STREAMFLAGS_LOOPBACK
            | AUDCLNT_STREAMFLAGS_AUTOCONVERTPCM
            | AUDCLNT_STREAMFLAGS_SRC_DEFAULT_QUALITY;
        Self::open(id, format, flags, buffer_hns, false)
    }

    /// Capture of a physical input, converted to float `rate`/`channels`; RAW when available.
    pub fn open_input(
        id: &str,
        rate: u32,
        channels: u16,
        buffer_hns: i64,
        raw: bool,
    ) -> crate::Result<Capture> {
        let format = Format {
            rate,
            channels,
            sample: Sample::F32,
            mask: default_mask(channels),
        };
        let flags = AUDCLNT_STREAMFLAGS_AUTOCONVERTPCM | AUDCLNT_STREAMFLAGS_SRC_DEFAULT_QUALITY;
        Self::open(id, format, flags, buffer_hns, raw)
    }

    fn open(
        id: &str,
        format: Format,
        flags: u32,
        buffer_hns: i64,
        raw: bool,
    ) -> crate::Result<Capture> {
        let c = client(id)?;
        if raw {
            let _ = set_raw(&c);
        }
        let w = format.to_wfx();
        // SAFETY: shared init with an explicit float format (AUTOCONVERTPCM lets the engine convert).
        unsafe {
            c.Initialize(
                AUDCLNT_SHAREMODE_SHARED,
                flags,
                buffer_hns,
                0,
                &w.Format,
                None,
            )?
        };
        // SAFETY: initialized client.
        let capture: IAudioCaptureClient = unsafe { c.GetService()? };
        Ok(Capture {
            client: c,
            capture,
            format,
        })
    }

    pub fn start(&self) -> crate::Result<()> {
        // SAFETY: initialized client.
        unsafe { self.client.Start() }
    }

    pub fn stop(&self) {
        // SAFETY: initialized client.
        unsafe {
            let _ = self.client.Stop();
        }
    }

    /// Copy the next packet (if any) into `dst` (interleaved f32). Returns `None` when no packet is ready.
    /// A packet larger than `dst` is truncated (the caller sizes `dst` for the stream's buffer).
    pub fn read(&self, dst: &mut [f32]) -> crate::Result<Option<Packet>> {
        // SAFETY: GetBuffer gives `frames` readable frames until ReleaseBuffer; we copy then release.
        unsafe {
            if self.capture.GetNextPacketSize()? == 0 {
                return Ok(None);
            }
            let mut data = ptr::null_mut();
            let (mut frames, mut flags, mut pos, mut qpc) = (0u32, 0u32, 0u64, 0u64);
            self.capture.GetBuffer(
                &mut data,
                &mut frames,
                &mut flags,
                Some(&mut pos),
                Some(&mut qpc),
            )?;
            let ch = self.format.channels as usize;
            let n = (frames as usize * ch).min(dst.len());
            let silent = flags & AUDCLNT_BUFFERFLAGS_SILENT.0 as u32 != 0;
            if silent {
                dst[..n].fill(0.0);
            } else {
                ptr::copy_nonoverlapping(data as *const f32, dst.as_mut_ptr(), n);
            }
            self.capture.ReleaseBuffer(frames)?;
            let discontinuity = flags & AUDCLNT_BUFFERFLAGS_DATA_DISCONTINUITY.0 as u32 != 0;
            Ok(Some(Packet {
                frames: (n / ch) as u32,
                silent,
                discontinuity,
                qpc,
            }))
        }
    }
}

impl Drop for Capture {
    fn drop(&mut self) {
        self.stop();
    }
}

/// Silent shared render stream that keeps a virtual endpoint's engine running, so its loopback delivers
/// packets on a steady clock (without it, an idle endpoint delivers no packets at all).
pub struct KeepAlive {
    client: IAudioClient,
}

// SAFETY: see Render.
unsafe impl Send for KeepAlive {}

impl KeepAlive {
    pub fn open(id: &str) -> crate::Result<KeepAlive> {
        Self::open_with(id, None)
    }

    /// Like [`KeepAlive::open`], but asks the shared engine for a period of `frames` (`IAudioClient3`). The first
    /// stream of an endpoint sets its engine period; a later one asking for another gets
    /// `AUDCLNT_E_ENGINE_PERIODICITY_LOCKED`, and one that does not ask follows the period already set.
    pub fn open_period(id: &str, frames: u32) -> crate::Result<KeepAlive> {
        Self::open_with(id, Some(frames))
    }

    fn open_with(id: &str, period: Option<u32>) -> crate::Result<KeepAlive> {
        let c = client(id)?;
        // SAFETY: mix format valid during init; the whole buffer is filled with silence once and the stream
        // is started. It is never fed again: an underrun of silence is harmless and keeps the engine pumping.
        unsafe {
            let p = c.GetMixFormat()?;
            let r = match period {
                None => c.Initialize(AUDCLNT_SHAREMODE_SHARED, 0, 1_000_000, 0, p, None),
                Some(frames) => c
                    .cast::<IAudioClient3>()
                    .and_then(|c3| c3.InitializeSharedAudioStream(0, frames, p, None)),
            };
            CoTaskMemFree(Some(p as _));
            r?;
            // A capture endpoint (the microphone) has no buffer to fill: starting the stream is enough to set its
            // engine period.
            if let Ok(render) = c.GetService::<IAudioRenderClient>() {
                let n = c.GetBufferSize()?;
                render.GetBuffer(n)?;
                render.ReleaseBuffer(n, AUDCLNT_BUFFERFLAGS_SILENT.0 as u32)?;
            }
            c.Start()?;
        }
        Ok(KeepAlive { client: c })
    }
}

impl Drop for KeepAlive {
    fn drop(&mut self) {
        // SAFETY: initialized client.
        unsafe {
            let _ = self.client.Stop();
        }
    }
}

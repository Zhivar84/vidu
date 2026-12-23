//! Pure-Rust Windows WASAPI shared-mode audio output using verified COM vtables.
//!
//! Provides real audio playback with heard-sample clock reporting minus device
//! buffer latency so A/V synchronization stays tight without `libmpv`.

#[cfg(target_os = "windows")]
mod imp {
    use crate::error::{Result, ViduError};
    use std::ffi::c_void;
    use std::ptr;

    #[repr(C)]
    #[derive(Clone, Copy)]
    struct Guid {
        data1: u32,
        data2: u16,
        data3: u16,
        data4: [u8; 8],
    }

    const CLSID_MM_DEVICE_ENUMERATOR: Guid = Guid {
        data1: 0xBCDE_0395,
        data2: 0xE52F,
        data3: 0x467C,
        data4: [0x8E, 0x3D, 0xC4, 0x57, 0x92, 0x91, 0x69, 0x2E],
    };
    const IID_IMM_DEVICE_ENUMERATOR: Guid = Guid {
        data1: 0xA956_64D2,
        data2: 0x9614,
        data3: 0x4F35,
        data4: [0xA7, 0x46, 0xDE, 0x8D, 0xB6, 0x36, 0x17, 0xE6],
    };
    const IID_IAUDIO_CLIENT: Guid = Guid {
        data1: 0x1CB9_AD4C,
        data2: 0xDBFA,
        data3: 0x4C32,
        data4: [0xB1, 0x78, 0xC2, 0xF5, 0x68, 0xA7, 0x03, 0xB2],
    };
    const IID_IAUDIO_RENDER_CLIENT: Guid = Guid {
        data1: 0xF294_ACFC,
        data2: 0x3146,
        data3: 0x4483,
        data4: [0xA7, 0xBF, 0xAD, 0xDC, 0xA7, 0xC2, 0x60, 0xE2],
    };
    const IID_IAUDIO_CLOCK: Guid = Guid {
        data1: 0xCD63_314F,
        data2: 0x3FBA,
        data3: 0x4A1B,
        data4: [0x81, 0x2C, 0xEF, 0x96, 0x35, 0x87, 0x28, 0xE7],
    };
    const KSDATAFORMAT_SUBTYPE_IEEE_FLOAT: Guid = Guid {
        data1: 0x0000_0003,
        data2: 0x0000,
        data3: 0x0010,
        data4: [0x80, 0x00, 0x00, 0xAA, 0x00, 0x38, 0x9B, 0x71],
    };

    const CLSCTX_ALL: u32 = 23;
    const COINIT_MULTITHREADED: u32 = 0;
    const E_RENDER: u32 = 0;
    const E_CONSOLE: u32 = 0;
    const AUDCLNT_SHAREMODE_SHARED: u32 = 0;
    const AUDCLNT_STREAMFLAGS_AUTOCONVERTPCM: u32 = 0x8000_0000;
    const AUDCLNT_STREAMFLAGS_SRC_DEFAULT_QUALITY: u32 = 0x0800_0000;
    const WAVE_FORMAT_EXTENSIBLE: u16 = 0xFFFE;
    const WAVE_FORMAT_IEEE_FLOAT: u16 = 3;

    #[repr(C, packed(1))]
    struct WaveFormatExtensible {
        w_format_tag: u16,
        n_channels: u16,
        n_samples_per_sec: u32,
        n_avg_bytes_per_sec: u32,
        n_block_align: u16,
        w_bits_per_sample: u16,
        cb_size: u16,
        w_valid_bits_per_sample: u16,
        dw_channel_mask: u32,
        sub_format: Guid,
    }

    #[link(name = "ole32")]
    unsafe extern "system" {
        fn CoInitializeEx(pv_reserved: *mut c_void, dw_co_init: u32) -> i32;
        fn CoUninitialize();
        fn CoCreateInstance(
            rclsid: *const Guid,
            p_unk_outer: *mut c_void,
            dw_cls_context: u32,
            riid: *const Guid,
            ppv: *mut *mut c_void,
        ) -> i32;
        fn CoTaskMemFree(pv: *mut c_void);
    }

    // SAFETY: helper fetches a COM vtable slot verified against Windows SDK 10.0.26100.0.
    #[inline]
    unsafe fn vtbl(obj: *mut c_void, slot: usize) -> *const c_void {
        let vtable = unsafe { *(obj as *const *const *const c_void) };
        unsafe { *vtable.add(slot) }
    }

    unsafe fn com_release(obj: *mut c_void) {
        if !obj.is_null() {
            let f: unsafe extern "system" fn(*mut c_void) -> u32 =
                unsafe { std::mem::transmute(vtbl(obj, 2)) };
            unsafe { f(obj) };
        }
    }

    pub struct WasapiOutput {
        com_inited: bool,
        client: *mut c_void,
        render: *mut c_void,
        clock: *mut c_void,
        sample_rate: u32,
        buffer_frames: u32,
        clock_freq: u64,
        submitted_frames: u64,
        stream_latency_secs: f64,
        started: bool,
    }

    unsafe impl Send for WasapiOutput {}

    impl WasapiOutput {
        /// Opens the default Windows audio endpoint in shared mode expecting stereo `f32` PCM.
        pub fn open_stereo_f32(sample_rate: u32) -> Result<Self> {
            let hr_co = unsafe { CoInitializeEx(ptr::null_mut(), COINIT_MULTITHREADED) };
            let com_inited = hr_co >= 0;

            let mut enumerator: *mut c_void = ptr::null_mut();
            let hr = unsafe {
                CoCreateInstance(
                    &CLSID_MM_DEVICE_ENUMERATOR,
                    ptr::null_mut(),
                    CLSCTX_ALL,
                    &IID_IMM_DEVICE_ENUMERATOR,
                    &mut enumerator,
                )
            };
            if hr < 0 || enumerator.is_null() {
                if com_inited {
                    unsafe { CoUninitialize() };
                }
                return Err(ViduError::Output(format!("WASAPI enumerator failed (0x{hr:08x})")));
            }

            // Slot 4: IMMDeviceEnumerator::GetDefaultAudioEndpoint
            let mut device: *mut c_void = ptr::null_mut();
            let get_ep: unsafe extern "system" fn(*mut c_void, u32, u32, *mut *mut c_void) -> i32 =
                unsafe { std::mem::transmute(vtbl(enumerator, 4)) };
            let hr_ep = unsafe { get_ep(enumerator, E_RENDER, E_CONSOLE, &mut device) };
            unsafe { com_release(enumerator) };
            if hr_ep < 0 || device.is_null() {
                if com_inited {
                    unsafe { CoUninitialize() };
                }
                return Err(ViduError::Output(format!("No default audio output device (0x{hr_ep:08x})")));
            }

            // Slot 3: IMMDevice::Activate
            let mut client: *mut c_void = ptr::null_mut();
            let activate: unsafe extern "system" fn(
                *mut c_void,
                *const Guid,
                u32,
                *mut c_void,
                *mut *mut c_void,
            ) -> i32 = unsafe { std::mem::transmute(vtbl(device, 3)) };
            let hr_act = unsafe { activate(device, &IID_IAUDIO_CLIENT, CLSCTX_ALL, ptr::null_mut(), &mut client) };
            unsafe { com_release(device) };
            if hr_act < 0 || client.is_null() {
                if com_inited {
                    unsafe { CoUninitialize() };
                }
                return Err(ViduError::Output(format!("IAudioClient::Activate failed (0x{hr_act:08x})")));
            }

            let target_rate = if sample_rate == 0 {
                // Slot 8: IAudioClient::GetMixFormat
                let mut mix_fmt: *mut WaveFormatExtensible = ptr::null_mut();
                let get_mix: unsafe extern "system" fn(*mut c_void, *mut *mut WaveFormatExtensible) -> i32 =
                    unsafe { std::mem::transmute(vtbl(client, 8)) };
                if unsafe { get_mix(client, &mut mix_fmt) } >= 0 && !mix_fmt.is_null() {
                    let sr = unsafe { (*mix_fmt).n_samples_per_sec };
                    unsafe { CoTaskMemFree(mix_fmt as *mut c_void) };
                    sr.max(44_100)
                } else {
                    48_000
                }
            } else {
                sample_rate
            };

            let wfx = WaveFormatExtensible {
                w_format_tag: WAVE_FORMAT_EXTENSIBLE,
                n_channels: 2,
                n_samples_per_sec: target_rate,
                n_avg_bytes_per_sec: target_rate * 8,
                n_block_align: 8,
                w_bits_per_sample: 32,
                cb_size: 22,
                w_valid_bits_per_sample: 32,
                dw_channel_mask: 0x3, // FRONT_LEFT | FRONT_RIGHT
                sub_format: KSDATAFORMAT_SUBTYPE_IEEE_FLOAT,
            };

            // 100 ms shared-mode buffer (units of 100 ns).
            let buf_duration_100ns: i64 = 1_000_000;
            // Slot 3: IAudioClient::Initialize
            let init_fn: unsafe extern "system" fn(
                *mut c_void,
                u32,
                u32,
                i64,
                i64,
                *const WaveFormatExtensible,
                *const Guid,
            ) -> i32 = unsafe { std::mem::transmute(vtbl(client, 3)) };
            let flags = AUDCLNT_STREAMFLAGS_AUTOCONVERTPCM | AUDCLNT_STREAMFLAGS_SRC_DEFAULT_QUALITY;
            let mut hr_init = unsafe {
                init_fn(client, AUDCLNT_SHAREMODE_SHARED, flags, buf_duration_100ns, 0, &wfx, ptr::null())
            };
            if hr_init < 0 {
                let simple_wfx = WaveFormatExtensible {
                    w_format_tag: WAVE_FORMAT_IEEE_FLOAT,
                    cb_size: 0,
                    ..wfx
                };
                hr_init = unsafe {
                    init_fn(client, AUDCLNT_SHAREMODE_SHARED, flags, buf_duration_100ns, 0, &simple_wfx, ptr::null())
                };
            }
            if hr_init < 0 {
                unsafe { com_release(client) };
                if com_inited {
                    unsafe { CoUninitialize() };
                }
                return Err(ViduError::Output(format!("IAudioClient::Initialize failed (0x{hr_init:08x})")));
            }

            // Slot 4: GetBufferSize
            let mut buffer_frames: u32 = 0;
            let get_buf_sz: unsafe extern "system" fn(*mut c_void, *mut u32) -> i32 =
                unsafe { std::mem::transmute(vtbl(client, 4)) };
            let _ = unsafe { get_buf_sz(client, &mut buffer_frames) };

            // Slot 5: GetStreamLatency (100 ns units)
            let mut latency_100ns: i64 = 0;
            let get_lat: unsafe extern "system" fn(*mut c_void, *mut i64) -> i32 =
                unsafe { std::mem::transmute(vtbl(client, 5)) };
            let _ = unsafe { get_lat(client, &mut latency_100ns) };
            let stream_latency_secs = (latency_100ns.max(0) as f64) * 1e-7;

            // Slot 14: GetService -> IAudioRenderClient
            let mut render: *mut c_void = ptr::null_mut();
            let get_svc: unsafe extern "system" fn(*mut c_void, *const Guid, *mut *mut c_void) -> i32 =
                unsafe { std::mem::transmute(vtbl(client, 14)) };
            let hr_ren = unsafe { get_svc(client, &IID_IAUDIO_RENDER_CLIENT, &mut render) };
            if hr_ren < 0 || render.is_null() {
                unsafe { com_release(client) };
                if com_inited {
                    unsafe { CoUninitialize() };
                }
                return Err(ViduError::Output(format!("IAudioRenderClient unavailable (0x{hr_ren:08x})")));
            }

            // Slot 14: GetService -> IAudioClock (optional fallback if unavailable)
            let mut clock: *mut c_void = ptr::null_mut();
            let _ = unsafe { get_svc(client, &IID_IAUDIO_CLOCK, &mut clock) };
            let mut clock_freq: u64 = 0;
            if !clock.is_null() {
                let get_freq: unsafe extern "system" fn(*mut c_void, *mut u64) -> i32 =
                    unsafe { std::mem::transmute(vtbl(clock, 3)) };
                let _ = unsafe { get_freq(clock, &mut clock_freq) };
            }

            Ok(Self {
                com_inited,
                client,
                render,
                clock,
                sample_rate: target_rate,
                buffer_frames,
                clock_freq,
                submitted_frames: 0,
                stream_latency_secs,
                started: false,
            })
        }

        pub fn sample_rate(&self) -> u32 {
            self.sample_rate
        }

        pub fn start(&mut self) -> Result<()> {
            if self.started {
                return Ok(());
            }
            let start_fn: unsafe extern "system" fn(*mut c_void) -> i32 =
                unsafe { std::mem::transmute(vtbl(self.client, 10)) };
            let hr = unsafe { start_fn(self.client) };
            if hr < 0 {
                return Err(ViduError::Output(format!("IAudioClient::Start failed (0x{hr:08x})")));
            }
            self.started = true;
            Ok(())
        }

        pub fn stop(&mut self) {
            if !self.started {
                return;
            }
            let stop_fn: unsafe extern "system" fn(*mut c_void) -> i32 =
                unsafe { std::mem::transmute(vtbl(self.client, 11)) };
            unsafe { stop_fn(self.client) };
            self.started = false;
        }

        pub fn flush(&mut self) {
            self.stop();
            let reset_fn: unsafe extern "system" fn(*mut c_void) -> i32 =
                unsafe { std::mem::transmute(vtbl(self.client, 12)) };
            unsafe { reset_fn(self.client) };
            self.submitted_frames = 0;
        }

        pub fn available_frames(&self) -> Result<usize> {
            let mut padding: u32 = 0;
            let get_pad: unsafe extern "system" fn(*mut c_void, *mut u32) -> i32 =
                unsafe { std::mem::transmute(vtbl(self.client, 6)) };
            let hr = unsafe { get_pad(self.client, &mut padding) };
            if hr < 0 {
                return Err(ViduError::Output(format!("GetCurrentPadding failed (0x{hr:08x})")));
            }
            Ok(self.buffer_frames.saturating_sub(padding) as usize)
        }

        /// Writes up to `available_frames()` interleaved stereo `f32` samples with gain applied.
        /// Returns the number of **stereo frames** actually written.
        pub fn write_stereo_f32(&mut self, samples: &[f32], gain: f32) -> Result<usize> {
            let total_frames = samples.len() / 2;
            if total_frames == 0 {
                return Ok(0);
            }
            let avail = self.available_frames()?;
            let to_write = avail.min(total_frames);
            if to_write == 0 {
                return Ok(0);
            }
            let mut dst_ptr: *mut u8 = ptr::null_mut();
            let get_buf: unsafe extern "system" fn(*mut c_void, u32, *mut *mut u8) -> i32 =
                unsafe { std::mem::transmute(vtbl(self.render, 3)) };
            let hr = unsafe { get_buf(self.render, to_write as u32, &mut dst_ptr) };
            if hr < 0 || dst_ptr.is_null() {
                return Err(ViduError::Output(format!("IAudioRenderClient::GetBuffer failed (0x{hr:08x})")));
            }
            let out_slice = unsafe { std::slice::from_raw_parts_mut(dst_ptr as *mut f32, to_write * 2) };
            for (dst, &src) in out_slice.iter_mut().zip(&samples[..to_write * 2]) {
                *dst = (src * gain).clamp(-1.0, 1.0);
            }
            let rel_buf: unsafe extern "system" fn(*mut c_void, u32, u32) -> i32 =
                unsafe { std::mem::transmute(vtbl(self.render, 4)) };
            let hr_rel = unsafe { rel_buf(self.render, to_write as u32, 0) };
            if hr_rel < 0 {
                return Err(ViduError::Output(format!("ReleaseBuffer failed (0x{hr_rel:08x})")));
            }
            self.submitted_frames += to_write as u64;
            if !self.started {
                self.start()?;
            }
            Ok(to_write)
        }

        /// Returns the device's buffered latency in seconds (padding + stream latency).
        pub fn buffered_latency_secs(&self) -> f64 {
            let mut padding: u32 = 0;
            let get_pad: unsafe extern "system" fn(*mut c_void, *mut u32) -> i32 =
                unsafe { std::mem::transmute(vtbl(self.client, 6)) };
            let _ = unsafe { get_pad(self.client, &mut padding) };
            padding as f64 / self.sample_rate.max(1) as f64 + self.stream_latency_secs
        }

        /// Returns the real heard-sample playback position in seconds (hardware clock when available).
        pub fn heard_secs_since_flush(&self) -> f64 {
            if !self.clock.is_null() && self.clock_freq > 0 {
                let mut pos: u64 = 0;
                let mut qpc: u64 = 0;
                let get_pos: unsafe extern "system" fn(*mut c_void, *mut u64, *mut u64) -> i32 =
                    unsafe { std::mem::transmute(vtbl(self.clock, 4)) };
                if unsafe { get_pos(self.clock, &mut pos, &mut qpc) } >= 0 {
                    return (pos as f64 / self.clock_freq as f64 - self.stream_latency_secs).max(0.0);
                }
            }
            let queued = self.buffered_latency_secs();
            let submitted = self.submitted_frames as f64 / self.sample_rate.max(1) as f64;
            (submitted - queued).max(0.0)
        }

        pub fn submitted_frames(&self) -> u64 {
            self.submitted_frames
        }

        pub fn is_started(&self) -> bool {
            self.started
        }
    }

    impl Drop for WasapiOutput {
        fn drop(&mut self) {
            self.stop();
            unsafe {
                com_release(self.clock);
                com_release(self.render);
                com_release(self.client);
                if self.com_inited {
                    CoUninitialize();
                }
            }
        }
    }
}

#[cfg(target_os = "windows")]
pub use imp::WasapiOutput;

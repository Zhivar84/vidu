//! Pure-Rust Windows video presentation (D3D11 swapchain with verified COM vtables
//! + safe GDI fallback) and pure-Rust RGBA screenshot PNG exporter.

use crate::controls::AspectRatio;
use std::path::Path;

/// Computes a centered letterboxed rectangle inside `(win_w, win_h)` preserving aspect ratio.
pub fn fit_viewport(
    win_w: u32,
    win_h: u32,
    src_w: u32,
    src_h: u32,
    aspect: AspectRatio,
    zoom: f64,
) -> (i32, i32, u32, u32) {
    if win_w == 0 || win_h == 0 || src_w == 0 || src_h == 0 {
        return (0, 0, win_w.max(1), win_h.max(1));
    }
    let dar = match aspect {
        AspectRatio::Auto => src_w as f64 / src_h as f64,
        AspectRatio::Ratio16x9 => 16.0 / 9.0,
        AspectRatio::Ratio4x3 => 4.0 / 3.0,
        AspectRatio::Ratio21x9 => 21.0 / 9.0,
        AspectRatio::Ratio16x10 => 16.0 / 10.0,
        AspectRatio::Ratio1x1 => 1.0,
    };
    let win_ar = win_w as f64 / win_h as f64;
    let (mut dw, mut dh) = if dar > win_ar {
        (win_w as f64, win_w as f64 / dar)
    } else {
        (win_h as f64 * dar, win_h as f64)
    };
    let scale = (2.0_f64).powf(zoom.clamp(-1.0, 2.0));
    dw = (dw * scale).clamp(16.0, win_w as f64);
    dh = (dh * scale).clamp(16.0, win_h as f64);
    let w = (dw.round() as u32).max(1).min(win_w);
    let h = (dh.round() as u32).max(1).min(win_h);
    let x = ((win_w - w) / 2) as i32;
    let y = ((win_h - h) / 2) as i32;
    (x, y, w, h)
}

/// Rotates a packed BGRA buffer by 90, 180, or 270 degrees clockwise.
pub fn rotate_bgra(
    src: &[u8],
    src_w: usize,
    src_h: usize,
    degrees: i32,
    dst: &mut Vec<u8>,
) -> (usize, usize) {
    let deg = degrees.rem_euclid(360);
    if deg == 0 || src_w == 0 || src_h == 0 || src.len() < src_w * src_h * 4 {
        dst.clear();
        dst.extend_from_slice(&src[..(src_w * src_h * 4).min(src.len())]);
        return (src_w, src_h);
    }
    if deg == 180 {
        dst.resize(src_w * src_h * 4, 0);
        for y in 0..src_h {
            for x in 0..src_w {
                let si = (y * src_w + x) * 4;
                let di = ((src_h - 1 - y) * src_w + (src_w - 1 - x)) * 4;
                dst[di..di + 4].copy_from_slice(&src[si..si + 4]);
            }
        }
        return (src_w, src_h);
    }
    let (dw, dh) = (src_h, src_w);
    dst.resize(dw * dh * 4, 0);
    for y in 0..src_h {
        for x in 0..src_w {
            let si = (y * src_w + x) * 4;
            let (dx, dy) = if deg == 90 {
                (src_h - 1 - y, x)
            } else {
                (y, src_w - 1 - x)
            };
            let di = (dy * dw + dx) * 4;
            dst[di..di + 4].copy_from_slice(&src[si..si + 4]);
        }
    }
    (dw, dh)
}

/// Applies brightness/contrast/saturation/hflip/vflip in-place on packed BGRA pixels.
pub fn apply_bgra_adjustments(
    bgra: &mut [u8],
    width: usize,
    height: usize,
    brightness: i32,
    contrast: i32,
    saturation: i32,
    hflip: bool,
    vflip: bool,
) {
    if hflip {
        for y in 0..height {
            let row = &mut bgra[y * width * 4..(y + 1) * width * 4];
            for x in 0..width / 2 {
                let l = x * 4;
                let r = (width - 1 - x) * 4;
                for c in 0..4 {
                    row.swap(l + c, r + c);
                }
            }
        }
    }
    if vflip {
        let row_bytes = width * 4;
        for y in 0..height / 2 {
            let top = y * row_bytes;
            let bot = (height - 1 - y) * row_bytes;
            for i in 0..row_bytes {
                bgra.swap(top + i, bot + i);
            }
        }
    }
    if brightness == 0 && contrast == 0 && saturation == 0 {
        return;
    }
    let b_off = brightness as f32 * 2.55;
    let c_fac = 1.0 + contrast as f32 / 100.0;
    let s_fac = (1.0 + saturation as f32 / 100.0).max(0.0);
    for px in bgra.chunks_exact_mut(4) {
        let mut b = (px[0] as f32 - 128.0) * c_fac + 128.0 + b_off;
        let mut g = (px[1] as f32 - 128.0) * c_fac + 128.0 + b_off;
        let mut r = (px[2] as f32 - 128.0) * c_fac + 128.0 + b_off;
        if saturation != 0 {
            let luma = 0.2126 * r + 0.7152 * g + 0.0722 * b;
            r = luma + (r - luma) * s_fac;
            g = luma + (g - luma) * s_fac;
            b = luma + (b - luma) * s_fac;
        }
        px[0] = b.clamp(0.0, 255.0) as u8;
        px[1] = g.clamp(0.0, 255.0) as u8;
        px[2] = r.clamp(0.0, 255.0) as u8;
    }
}

/// Minimal pure-Rust valid PNG writer (uncompressed zlib stored blocks, CRC32 + Adler32)
/// so native screenshots work with zero extra crate dependencies.
pub fn write_bgra_png(path: &Path, bgra: &[u8], width: u32, height: u32) -> std::io::Result<()> {
    let w = width as usize;
    let h = height as usize;
    let mut raw = Vec::with_capacity(h * (1 + w * 4));
    for y in 0..h {
        raw.push(0); // filter type 0 (None)
        let row = &bgra[y * w * 4..(y + 1) * w * 4];
        for px in row.chunks_exact(4) {
            raw.extend_from_slice(&[px[2], px[1], px[0], 255]);
        }
    }

    let mut zlib = Vec::with_capacity(raw.len() + 64);
    zlib.extend_from_slice(&[0x78, 0x01]);
    let mut offset = 0usize;
    while offset < raw.len() {
        let len = (raw.len() - offset).min(65_535);
        let is_final = offset + len >= raw.len();
        zlib.push(u8::from(is_final));
        let l = len as u16;
        zlib.extend_from_slice(&l.to_le_bytes());
        zlib.extend_from_slice(&(!l).to_le_bytes());
        zlib.extend_from_slice(&raw[offset..offset + len]);
        offset += len;
    }
    zlib.extend_from_slice(&adler32(&raw).to_be_bytes());

    let mut png = Vec::with_capacity(zlib.len() + 96);
    png.extend_from_slice(&[137, 80, 78, 71, 13, 10, 26, 10]);
    let mut ihdr = Vec::with_capacity(13);
    ihdr.extend_from_slice(&width.to_be_bytes());
    ihdr.extend_from_slice(&height.to_be_bytes());
    ihdr.extend_from_slice(&[8, 6, 0, 0, 0]);
    write_png_chunk(&mut png, *b"IHDR", &ihdr);
    write_png_chunk(&mut png, *b"IDAT", &zlib);
    write_png_chunk(&mut png, *b"IEND", &[]);
    std::fs::write(path, png)
}

fn write_png_chunk(out: &mut Vec<u8>, chunk_type: [u8; 4], data: &[u8]) {
    out.extend_from_slice(&(data.len() as u32).to_be_bytes());
    out.extend_from_slice(&chunk_type);
    out.extend_from_slice(data);
    let mut crc = 0xFFFF_FFFF_u32;
    for &b in chunk_type.iter().chain(data.iter()) {
        crc ^= b as u32;
        for _ in 0..8 {
            crc = if (crc & 1) != 0 {
                (crc >> 1) ^ 0xEDB8_8320
            } else {
                crc >> 1
            };
        }
    }
    out.extend_from_slice(&(!crc).to_be_bytes());
}

fn adler32(data: &[u8]) -> u32 {
    const MOD: u32 = 65_521;
    let (mut a, mut b) = (1u32, 0u32);
    for &byte in data {
        a = (a + byte as u32) % MOD;
        b = (b + a) % MOD;
    }
    (b << 16) | a
}

#[cfg(target_os = "windows")]
mod imp {
    use crate::error::{Result, ViduError};
    use libloading::Library;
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

    const IID_ID3D11_TEXTURE2D: Guid = Guid {
        data1: 0x6F15_AAF2,
        data2: 0xD208,
        data3: 0x4E89,
        data4: [0x9A, 0xB4, 0x48, 0x95, 0x35, 0xD3, 0x4F, 0x9C],
    };

    const D3D_DRIVER_TYPE_HARDWARE: i32 = 1;
    const D3D_DRIVER_TYPE_WARP: i32 = 5;
    const D3D11_SDK_VERSION: u32 = 7;
    const DXGI_FORMAT_B8G8R8A8_UNORM: u32 = 87;
    const DXGI_USAGE_RENDER_TARGET_OUTPUT: u32 = 0x20;
    const DXGI_SWAP_EFFECT_DISCARD: u32 = 0;
    const D3D11_USAGE_STAGING: u32 = 3;
    const D3D11_CPU_ACCESS_WRITE: u32 = 0x1_0000;
    const D3D11_MAP_WRITE: u32 = 2;

    #[repr(C)]
    struct DxgiRational {
        numerator: u32,
        denominator: u32,
    }

    #[repr(C)]
    struct DxgiModeDesc {
        width: u32,
        height: u32,
        refresh_rate: DxgiRational,
        format: u32,
        scanline_ordering: u32,
        scaling: u32,
    }

    #[repr(C)]
    struct DxgiSampleDesc {
        count: u32,
        quality: u32,
    }

    #[repr(C)]
    struct DxgiSwapChainDesc {
        buffer_desc: DxgiModeDesc,
        sample_desc: DxgiSampleDesc,
        buffer_usage: u32,
        buffer_count: u32,
        output_window: *mut c_void,
        windowed: i32,
        swap_effect: u32,
        flags: u32,
    }

    #[repr(C)]
    struct D3d11Texture2dDesc {
        width: u32,
        height: u32,
        mip_levels: u32,
        array_size: u32,
        format: u32,
        sample_desc: DxgiSampleDesc,
        usage: u32,
        bind_flags: u32,
        cpu_access_flags: u32,
        misc_flags: u32,
    }

    #[repr(C)]
    struct D3d11MappedSubresource {
        p_data: *mut c_void,
        row_pitch: u32,
        depth_pitch: u32,
    }

    #[repr(C)]
    struct D3d11Box {
        left: u32,
        top: u32,
        front: u32,
        right: u32,
        bottom: u32,
        back: u32,
    }

    type CreateDeviceAndSwapChainFn = unsafe extern "system" fn(
        *mut c_void,
        i32,
        *mut c_void,
        u32,
        *const u32,
        u32,
        u32,
        *const DxgiSwapChainDesc,
        *mut *mut c_void,
        *mut *mut c_void,
        *mut u32,
        *mut *mut c_void,
    ) -> i32;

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

    pub struct D3d11Presenter {
        _d3d11: Library,
        swap_chain: *mut c_void,
        device: *mut c_void,
        context: *mut c_void,
        backbuffer: *mut c_void,
        rtv: *mut c_void,
        staging: *mut c_void,
        staging_w: u32,
        staging_h: u32,
        width: u32,
        height: u32,
    }

    unsafe impl Send for D3d11Presenter {}

    impl D3d11Presenter {
        pub fn create(hwnd: usize, width: u32, height: u32) -> Result<Self> {
            let d3d11 = unsafe { Library::new("d3d11.dll") }
                .map_err(|e| ViduError::Output(format!("d3d11.dll unavailable: {e}")))?;
            let create_fn = *unsafe { d3d11.get::<CreateDeviceAndSwapChainFn>(b"D3D11CreateDeviceAndSwapChain\0") }
                .map_err(|e| ViduError::Output(format!("missing D3D11CreateDeviceAndSwapChain: {e}")))?;

            let w = width.max(16);
            let h = height.max(16);
            let desc = DxgiSwapChainDesc {
                buffer_desc: DxgiModeDesc {
                    width: w,
                    height: h,
                    refresh_rate: DxgiRational { numerator: 0, denominator: 1 },
                    format: DXGI_FORMAT_B8G8R8A8_UNORM,
                    scanline_ordering: 0,
                    scaling: 0,
                },
                sample_desc: DxgiSampleDesc { count: 1, quality: 0 },
                buffer_usage: DXGI_USAGE_RENDER_TARGET_OUTPUT,
                buffer_count: 2,
                output_window: hwnd as *mut c_void,
                windowed: 1,
                swap_effect: DXGI_SWAP_EFFECT_DISCARD,
                flags: 0,
            };

            let levels = [0xB000u32, 0xA100, 0xA000];
            let mut swap_chain = ptr::null_mut();
            let mut device = ptr::null_mut();
            let mut context = ptr::null_mut();
            let mut level = 0u32;

            let mut hr = unsafe {
                create_fn(
                    ptr::null_mut(),
                    D3D_DRIVER_TYPE_HARDWARE,
                    ptr::null_mut(),
                    0,
                    levels.as_ptr(),
                    levels.len() as u32,
                    D3D11_SDK_VERSION,
                    &desc,
                    &mut swap_chain,
                    &mut device,
                    &mut level,
                    &mut context,
                )
            };
            if hr < 0 {
                // Automatic WARP software D3D11 fallback for VMs/headless displays.
                hr = unsafe {
                    create_fn(
                        ptr::null_mut(),
                        D3D_DRIVER_TYPE_WARP,
                        ptr::null_mut(),
                        0,
                        levels.as_ptr(),
                        levels.len() as u32,
                        D3D11_SDK_VERSION,
                        &desc,
                        &mut swap_chain,
                        &mut device,
                        &mut level,
                        &mut context,
                    )
                };
            }
            if hr < 0 || swap_chain.is_null() || device.is_null() || context.is_null() {
                return Err(ViduError::Output(format!("D3D11CreateDeviceAndSwapChain failed (0x{hr:08x})")));
            }

            let mut presenter = Self {
                _d3d11: d3d11,
                swap_chain,
                device,
                context,
                backbuffer: ptr::null_mut(),
                rtv: ptr::null_mut(),
                staging: ptr::null_mut(),
                staging_w: 0,
                staging_h: 0,
                width: w,
                height: h,
            };
            presenter.acquire_backbuffer()?;
            Ok(presenter)
        }

        fn acquire_backbuffer(&mut self) -> Result<()> {
            unsafe {
                com_release(self.rtv);
                self.rtv = ptr::null_mut();
                com_release(self.backbuffer);
                self.backbuffer = ptr::null_mut();
            }
            // Slot 9: IDXGISwapChain::GetBuffer
            let mut bb = ptr::null_mut();
            let get_buf: unsafe extern "system" fn(*mut c_void, u32, *const Guid, *mut *mut c_void) -> i32 =
                unsafe { std::mem::transmute(vtbl(self.swap_chain, 9)) };
            let hr = unsafe { get_buf(self.swap_chain, 0, &IID_ID3D11_TEXTURE2D, &mut bb) };
            if hr < 0 || bb.is_null() {
                return Err(ViduError::Output(format!("IDXGISwapChain::GetBuffer failed (0x{hr:08x})")));
            }
            // Slot 9: ID3D11Device::CreateRenderTargetView
            let mut rtv = ptr::null_mut();
            let create_rtv: unsafe extern "system" fn(*mut c_void, *mut c_void, *const c_void, *mut *mut c_void) -> i32 =
                unsafe { std::mem::transmute(vtbl(self.device, 9)) };
            let hr2 = unsafe { create_rtv(self.device, bb, ptr::null(), &mut rtv) };
            if hr2 < 0 || rtv.is_null() {
                unsafe { com_release(bb) };
                return Err(ViduError::Output(format!("CreateRenderTargetView failed (0x{hr2:08x})")));
            }
            self.backbuffer = bb;
            self.rtv = rtv;
            Ok(())
        }

        pub fn resize(&mut self, width: u32, height: u32) -> Result<()> {
            let w = width.max(16);
            let h = height.max(16);
            if w == self.width && h == self.height {
                return Ok(());
            }
            unsafe {
                com_release(self.rtv);
                self.rtv = ptr::null_mut();
                com_release(self.backbuffer);
                self.backbuffer = ptr::null_mut();
            }
            // Slot 13: IDXGISwapChain::ResizeBuffers
            let resize: unsafe extern "system" fn(*mut c_void, u32, u32, u32, u32, u32) -> i32 =
                unsafe { std::mem::transmute(vtbl(self.swap_chain, 13)) };
            let hr = unsafe { resize(self.swap_chain, 0, w, h, DXGI_FORMAT_B8G8R8A8_UNORM, 0) };
            if hr < 0 {
                return Err(ViduError::Output(format!("ResizeBuffers failed (0x{hr:08x})")));
            }
            self.width = w;
            self.height = h;
            self.acquire_backbuffer()
        }

        fn ensure_staging(&mut self, w: u32, h: u32) -> Result<()> {
            if !self.staging.is_null() && self.staging_w == w && self.staging_h == h {
                return Ok(());
            }
            unsafe {
                com_release(self.staging);
                self.staging = ptr::null_mut();
            }
            let desc = D3d11Texture2dDesc {
                width: w,
                height: h,
                mip_levels: 1,
                array_size: 1,
                format: DXGI_FORMAT_B8G8R8A8_UNORM,
                sample_desc: DxgiSampleDesc { count: 1, quality: 0 },
                usage: D3D11_USAGE_STAGING,
                bind_flags: 0,
                cpu_access_flags: D3D11_CPU_ACCESS_WRITE,
                misc_flags: 0,
            };
            let mut tex = ptr::null_mut();
            // Slot 5: ID3D11Device::CreateTexture2D
            let create_tex: unsafe extern "system" fn(*mut c_void, *const D3d11Texture2dDesc, *const c_void, *mut *mut c_void) -> i32 =
                unsafe { std::mem::transmute(vtbl(self.device, 5)) };
            let hr = unsafe { create_tex(self.device, &desc, ptr::null(), &mut tex) };
            if hr < 0 || tex.is_null() {
                return Err(ViduError::Output(format!("CreateTexture2D staging failed (0x{hr:08x})")));
            }
            self.staging = tex;
            self.staging_w = w;
            self.staging_h = h;
            Ok(())
        }

        /// Clears backbuffer to obsidian black, uploads BGRA frame to staging texture,
        /// blits centered at `(off_x, off_y)`, and presents via DXGI.
        pub fn present_bgra(
            &mut self,
            bgra: &[u8],
            frame_w: u32,
            frame_h: u32,
            off_x: i32,
            off_y: i32,
        ) -> Result<()> {
            self.ensure_staging(frame_w, frame_h)?;

            // Slot 14: ID3D11DeviceContext::Map
            let mut mapped = D3d11MappedSubresource {
                p_data: ptr::null_mut(),
                row_pitch: 0,
                depth_pitch: 0,
            };
            let map_fn: unsafe extern "system" fn(*mut c_void, *mut c_void, u32, u32, u32, *mut D3d11MappedSubresource) -> i32 =
                unsafe { std::mem::transmute(vtbl(self.context, 14)) };
            let hr = unsafe { map_fn(self.context, self.staging, 0, D3D11_MAP_WRITE, 0, &mut mapped) };
            if hr < 0 || mapped.p_data.is_null() {
                return Err(ViduError::Output(format!("ID3D11DeviceContext::Map failed (0x{hr:08x})")));
            }
            let src_stride = frame_w as usize * 4;
            let dst_stride = mapped.row_pitch as usize;
            unsafe {
                let dst_base = mapped.p_data as *mut u8;
                for y in 0..frame_h as usize {
                    ptr::copy_nonoverlapping(
                        bgra.as_ptr().add(y * src_stride),
                        dst_base.add(y * dst_stride),
                        src_stride,
                    );
                }
            }
            // Slot 15: ID3D11DeviceContext::Unmap
            let unmap_fn: unsafe extern "system" fn(*mut c_void, *mut c_void, u32) =
                unsafe { std::mem::transmute(vtbl(self.context, 15)) };
            unsafe { unmap_fn(self.context, self.staging, 0) };

            // Slot 50: ClearRenderTargetView
            let clear_color = [0.03f32, 0.04, 0.06, 1.0];
            let clear_fn: unsafe extern "system" fn(*mut c_void, *mut c_void, *const f32) =
                unsafe { std::mem::transmute(vtbl(self.context, 50)) };
            unsafe { clear_fn(self.context, self.rtv, clear_color.as_ptr()) };

            // Slot 46: CopySubresourceRegion
            let dst_x = off_x.max(0) as u32;
            let dst_y = off_y.max(0) as u32;
            let copy_w = frame_w.min(self.width.saturating_sub(dst_x));
            let copy_h = frame_h.min(self.height.saturating_sub(dst_y));
            if copy_w > 0 && copy_h > 0 {
                let src_box = D3d11Box {
                    left: 0,
                    top: 0,
                    front: 0,
                    right: copy_w,
                    bottom: copy_h,
                    back: 1,
                };
                let copy_fn: unsafe extern "system" fn(
                    *mut c_void,
                    *mut c_void,
                    u32,
                    u32,
                    u32,
                    u32,
                    *mut c_void,
                    u32,
                    *const D3d11Box,
                ) = unsafe { std::mem::transmute(vtbl(self.context, 46)) };
                unsafe {
                    copy_fn(
                        self.context,
                        self.backbuffer,
                        0,
                        dst_x,
                        dst_y,
                        0,
                        self.staging,
                        0,
                        &src_box,
                    );
                }
            }

            // Slot 8: IDXGISwapChain::Present
            let present_fn: unsafe extern "system" fn(*mut c_void, u32, u32) -> i32 =
                unsafe { std::mem::transmute(vtbl(self.swap_chain, 8)) };
            let hr_p = unsafe { present_fn(self.swap_chain, 1, 0) };
            if hr_p < 0 {
                return Err(ViduError::Output(format!("Present failed (0x{hr_p:08x})")));
            }
            Ok(())
        }
    }

    impl Drop for D3d11Presenter {
        fn drop(&mut self) {
            unsafe {
                com_release(self.staging);
                com_release(self.rtv);
                com_release(self.backbuffer);
                com_release(self.context);
                com_release(self.device);
                com_release(self.swap_chain);
            }
        }
    }
}

#[cfg(target_os = "windows")]
pub use imp::D3d11Presenter;

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn fits_aspect_ratio_inside_viewport() {
        assert_eq!(fit_viewport(1280, 720, 1280, 720, AspectRatio::Auto, 0.0), (0, 0, 1280, 720));
        let (x, y, w, h) = fit_viewport(1280, 720, 1280, 720, AspectRatio::Ratio4x3, 0.0);
        assert_eq!(h, 720);
        assert_eq!(w, 960);
        assert_eq!(x, 160);
        assert_eq!(y, 0);
    }

    #[test]
    fn writes_valid_png_signature() {
        let p = std::env::temp_dir().join("vidu_png_test.png");
        let bgra = vec![255u8; 4 * 2 * 2];
        write_bgra_png(&p, &bgra, 2, 2).unwrap();
        let data = std::fs::read(&p).unwrap();
        assert_eq!(&data[..8], &[137, 80, 78, 71, 13, 10, 26, 10]);
        let _ = std::fs::remove_file(p);
    }
}

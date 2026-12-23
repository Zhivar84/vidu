//! Platform hooks: native child window (`wid`) for zero-copy libmpv rendering,
//! native Open File dialog, and clipboard paste without heavy UI frameworks.

use std::cell::Cell;
use std::path::PathBuf;
use winit::window::Window;

/// Optional native child surface embedded inside the viewport rectangle.
pub struct VideoHost {
    #[cfg(target_os = "windows")]
    hwnd: isize,
    #[cfg(target_os = "linux")]
    x11_window: Option<usize>,
    #[cfg(not(any(target_os = "windows", target_os = "linux")))]
    _placeholder: (),
    last_bounds: Cell<Option<(i32, i32, i32, i32, bool)>>,
}

impl VideoHost {
    pub fn create(parent: &Window) -> Option<Self> {
        #[cfg(target_os = "windows")]
        {
            use raw_window_handle::{HasWindowHandle, RawWindowHandle};
            let handle = parent.window_handle().ok()?;
            let RawWindowHandle::Win32(win32) = handle.as_raw() else {
                return None;
            };
            let parent_hwnd = win32.hwnd.get() as windows_sys::Win32::Foundation::HWND;
            let hwnd = unsafe { create_win32_child(parent_hwnd) }?;
            Some(Self {
                hwnd: hwnd as isize,
                last_bounds: Cell::new(None),
            })
        }

        #[cfg(target_os = "linux")]
        {
            use raw_window_handle::{HasWindowHandle, RawWindowHandle};
            let handle = parent.window_handle().ok()?;
            let x11_window = match handle.as_raw() {
                RawWindowHandle::Xlib(x) => Some(x.window as usize),
                RawWindowHandle::Xcb(x) => Some(x.window.get() as usize),
                _ => None,
            };
            x11_window.map(|w| Self {
                x11_window: Some(w),
                last_bounds: Cell::new(None),
            })
        }

        #[cfg(not(any(target_os = "windows", target_os = "linux")))]
        {
            let _ = parent;
            None
        }
    }

    pub fn raw_handle(&self) -> Option<usize> {
        #[cfg(target_os = "windows")]
        {
            Some(self.hwnd as usize)
        }
        #[cfg(target_os = "linux")]
        {
            self.x11_window
        }
        #[cfg(not(any(target_os = "windows", target_os = "linux")))]
        {
            None
        }
    }

    pub fn set_bounds(&self, x: i32, y: i32, width: i32, height: i32, visible: bool) {
        let next = (x, y, width, height, visible);
        if self.last_bounds.get() == Some(next) {
            return;
        }
        self.last_bounds.set(Some(next));

        #[cfg(target_os = "windows")]
        unsafe {
            use windows_sys::Win32::UI::WindowsAndMessaging::{
                SetWindowPos, ShowWindow, SWP_NOACTIVATE, SWP_NOZORDER, SW_HIDE, SW_SHOWNA,
            };
            let hwnd = self.hwnd as windows_sys::Win32::Foundation::HWND;
            if visible && width > 4 && height > 4 {
                SetWindowPos(
                    hwnd,
                    std::ptr::null_mut(),
                    x,
                    y,
                    width,
                    height,
                    SWP_NOZORDER | SWP_NOACTIVATE,
                );
                ShowWindow(hwnd, SW_SHOWNA);
            } else {
                ShowWindow(hwnd, SW_HIDE);
            }
        }
        #[cfg(not(target_os = "windows"))]
        {
            let _ = (x, y, width, height, visible);
        }
    }
}

impl Drop for VideoHost {
    fn drop(&mut self) {
        #[cfg(target_os = "windows")]
        unsafe {
            let hwnd = self.hwnd as windows_sys::Win32::Foundation::HWND;
            windows_sys::Win32::UI::WindowsAndMessaging::DestroyWindow(hwnd);
        }
    }
}

#[cfg(target_os = "windows")]
unsafe fn create_win32_child(
    parent: windows_sys::Win32::Foundation::HWND,
) -> Option<windows_sys::Win32::Foundation::HWND> {
    use std::ffi::OsStr;
    use std::os::windows::ffi::OsStrExt;
    use windows_sys::Win32::Graphics::Gdi::CreateSolidBrush;
    use windows_sys::Win32::System::LibraryLoader::GetModuleHandleW;
    use windows_sys::Win32::UI::Input::KeyboardAndMouse::EnableWindow;
    use windows_sys::Win32::UI::WindowsAndMessaging::{
        CreateWindowExW, DefWindowProcW, GetWindowLongPtrW, LoadCursorW, RegisterClassW,
        SetWindowLongPtrW, SetWindowPos, CS_HREDRAW, CS_OWNDC, CS_VREDRAW, GWL_STYLE, IDC_ARROW,
        SWP_FRAMECHANGED, SWP_NOACTIVATE, SWP_NOMOVE, SWP_NOSIZE, SWP_NOZORDER, WNDCLASSW,
        WS_CHILD, WS_CLIPCHILDREN, WS_CLIPSIBLINGS,
    };

    // CRITICAL: Ensure the parent winit window has WS_CLIPCHILDREN so softbuffer GDI BitBlt
    // never paints over the hardware-accelerated libmpv child HWND!
    let style = unsafe { GetWindowLongPtrW(parent, GWL_STYLE) };
    if (style & WS_CLIPCHILDREN as isize) == 0 {
        unsafe {
            SetWindowLongPtrW(parent, GWL_STYLE, style | WS_CLIPCHILDREN as isize);
            SetWindowPos(
                parent,
                std::ptr::null_mut(),
                0,
                0,
                0,
                0,
                SWP_NOMOVE | SWP_NOSIZE | SWP_NOZORDER | SWP_NOACTIVATE | SWP_FRAMECHANGED,
            );
        }
    }

    let class_name: Vec<u16> = OsStr::new("ViduVideoSurface")
        .encode_wide()
        .chain(Some(0))
        .collect();
    let hinstance = unsafe { GetModuleHandleW(std::ptr::null()) };

    let wc = WNDCLASSW {
        style: CS_HREDRAW | CS_VREDRAW | CS_OWNDC,
        lpfnWndProc: Some(DefWindowProcW),
        cbClsExtra: 0,
        cbWndExtra: 0,
        hInstance: hinstance,
        hIcon: std::ptr::null_mut(),
        hCursor: unsafe { LoadCursorW(std::ptr::null_mut(), IDC_ARROW) },
        hbrBackground: unsafe { CreateSolidBrush(0x000F_0A08) },
        lpszMenuName: std::ptr::null(),
        lpszClassName: class_name.as_ptr(),
    };
    let _ = unsafe { RegisterClassW(&wc) };

    let hwnd = unsafe {
        CreateWindowExW(
            0,
            class_name.as_ptr(),
            std::ptr::null(),
            WS_CHILD | WS_CLIPSIBLINGS | WS_CLIPCHILDREN,
            0,
            0,
            1,
            1,
            parent,
            std::ptr::null_mut(),
            hinstance,
            std::ptr::null(),
        )
    };
    if hwnd.is_null() {
        return None;
    }
    // Pass mouse clicks, double-clicks, hover, and scroll wheel straight through to Vidu's parent window.
    unsafe { EnableWindow(hwnd, 0) };
    Some(hwnd)
}

/// Per-pixel alpha-blended Win32 owned popup overlay rendered via `UpdateLayeredWindow`.
/// Allows floating semi-transparent OSC controls, Persian subtitles, menus, and stats
/// directly over a playing D3D11/libmpv video HWND without resizing or blacking out video.
pub struct OverlayHost {
    #[cfg(target_os = "windows")]
    hwnd: isize,
    #[cfg(target_os = "windows")]
    parent_hwnd: isize,
    #[cfg(target_os = "windows")]
    visible: Cell<bool>,
    #[cfg(not(target_os = "windows"))]
    _placeholder: (),
}

impl OverlayHost {
    pub fn create(parent: &Window) -> Option<Self> {
        #[cfg(target_os = "windows")]
        {
            use raw_window_handle::{HasWindowHandle, RawWindowHandle};
            let handle = parent.window_handle().ok()?;
            let RawWindowHandle::Win32(win32) = handle.as_raw() else {
                return None;
            };
            let parent_hwnd = win32.hwnd.get() as windows_sys::Win32::Foundation::HWND;
            let hwnd = unsafe { create_layered_overlay(parent_hwnd) }?;
            Some(Self {
                hwnd: hwnd as isize,
                parent_hwnd: parent_hwnd as isize,
                visible: Cell::new(false),
            })
        }
        #[cfg(not(target_os = "windows"))]
        {
            let _ = parent;
            None
        }
    }

    pub fn hide(&self) {
        #[cfg(target_os = "windows")]
        if self.visible.get() {
            unsafe {
                windows_sys::Win32::UI::WindowsAndMessaging::ShowWindow(
                    self.hwnd as windows_sys::Win32::Foundation::HWND,
                    windows_sys::Win32::UI::WindowsAndMessaging::SW_HIDE,
                );
            }
            self.visible.set(false);
        }
    }

    /// Uploads a premultiplied ARGB (`0xAARRGGBB`) buffer aligned to the parent client area.
    pub fn present_argb(&self, argb: &[u32], width: u32, height: u32) {
        #[cfg(target_os = "windows")]
        unsafe {
            use windows_sys::Win32::Foundation::{POINT, SIZE};
            use windows_sys::Win32::Graphics::Gdi::{
                ClientToScreen, CreateCompatibleDC, CreateDIBSection, DeleteDC, DeleteObject,
                GetDC, ReleaseDC, SelectObject, AC_SRC_ALPHA, AC_SRC_OVER, BITMAPINFO,
                BITMAPINFOHEADER, BI_RGB, BLENDFUNCTION, DIB_RGB_COLORS,
            };
            use windows_sys::Win32::UI::WindowsAndMessaging::{
                ShowWindow, UpdateLayeredWindow, SW_SHOWNOACTIVATE, ULW_ALPHA,
            };
            if width < 4 || height < 4 || argb.len() < (width as usize * height as usize) {
                self.hide();
                return;
            }
            let parent = self.parent_hwnd as windows_sys::Win32::Foundation::HWND;
            let hwnd = self.hwnd as windows_sys::Win32::Foundation::HWND;
            let mut origin = POINT { x: 0, y: 0 };
            if ClientToScreen(parent, &mut origin) == 0 {
                return;
            }

            let screen_dc = GetDC(std::ptr::null_mut());
            let mem_dc = CreateCompatibleDC(screen_dc);
            let bmi = BITMAPINFO {
                bmiHeader: BITMAPINFOHEADER {
                    biSize: std::mem::size_of::<BITMAPINFOHEADER>() as u32,
                    biWidth: width as i32,
                    biHeight: -(height as i32), // top-down DIB
                    biPlanes: 1,
                    biBitCount: 32,
                    biCompression: BI_RGB,
                    biSizeImage: 0,
                    biXPelsPerMeter: 0,
                    biYPelsPerMeter: 0,
                    biClrUsed: 0,
                    biClrImportant: 0,
                },
                bmiColors: [std::mem::zeroed()],
            };
            let mut bits: *mut std::ffi::c_void = std::ptr::null_mut();
            let dib = CreateDIBSection(mem_dc, &bmi, DIB_RGB_COLORS, &mut bits, std::ptr::null_mut(), 0);
            if !dib.is_null() && !bits.is_null() {
                std::ptr::copy_nonoverlapping(
                    argb.as_ptr() as *const u8,
                    bits as *mut u8,
                    width as usize * height as usize * 4,
                );
                let old = SelectObject(mem_dc, dib);
                let dst_pos = POINT { x: origin.x, y: origin.y };
                let src_pos = POINT { x: 0, y: 0 };
                let size = SIZE {
                    cx: width as i32,
                    cy: height as i32,
                };
                let blend = BLENDFUNCTION {
                    BlendOp: AC_SRC_OVER as u8,
                    BlendFlags: 0,
                    SourceConstantAlpha: 255,
                    AlphaFormat: AC_SRC_ALPHA as u8,
                };
                let _ = UpdateLayeredWindow(
                    hwnd,
                    screen_dc,
                    &dst_pos,
                    &size,
                    mem_dc,
                    &src_pos,
                    0,
                    &blend,
                    ULW_ALPHA,
                );
                if !self.visible.get() {
                    ShowWindow(hwnd, SW_SHOWNOACTIVATE);
                    self.visible.set(true);
                }
                SelectObject(mem_dc, old);
                DeleteObject(dib);
            }
            DeleteDC(mem_dc);
            ReleaseDC(std::ptr::null_mut(), screen_dc);
        }
        #[cfg(not(target_os = "windows"))]
        {
            let _ = (argb, width, height);
        }
    }

    pub fn sync_position(&self) {
        #[cfg(target_os = "windows")]
        if self.visible.get() {
            unsafe {
                use windows_sys::Win32::Foundation::POINT;
                use windows_sys::Win32::Graphics::Gdi::ClientToScreen;
                use windows_sys::Win32::UI::WindowsAndMessaging::{
                    SetWindowPos, SWP_NOACTIVATE, SWP_NOSIZE, SWP_NOZORDER,
                };
                let mut origin = POINT { x: 0, y: 0 };
                if ClientToScreen(
                    self.parent_hwnd as windows_sys::Win32::Foundation::HWND,
                    &mut origin,
                ) != 0
                {
                    SetWindowPos(
                        self.hwnd as windows_sys::Win32::Foundation::HWND,
                        std::ptr::null_mut(),
                        origin.x,
                        origin.y,
                        0,
                        0,
                        SWP_NOSIZE | SWP_NOZORDER | SWP_NOACTIVATE,
                    );
                }
            }
        }
    }
}

impl Drop for OverlayHost {
    fn drop(&mut self) {
        #[cfg(target_os = "windows")]
        unsafe {
            windows_sys::Win32::UI::WindowsAndMessaging::DestroyWindow(
                self.hwnd as windows_sys::Win32::Foundation::HWND,
            );
        }
    }
}

#[cfg(target_os = "windows")]
unsafe fn create_layered_overlay(
    owner: windows_sys::Win32::Foundation::HWND,
) -> Option<windows_sys::Win32::Foundation::HWND> {
    use std::ffi::OsStr;
    use std::os::windows::ffi::OsStrExt;
    use windows_sys::Win32::System::LibraryLoader::GetModuleHandleW;
    use windows_sys::Win32::UI::WindowsAndMessaging::{
        CreateWindowExW, DefWindowProcW, RegisterClassW, WNDCLASSW, WS_EX_LAYERED,
        WS_EX_NOACTIVATE, WS_EX_TOOLWINDOW, WS_EX_TRANSPARENT, WS_POPUP,
    };

    let class_name: Vec<u16> = OsStr::new("ViduLayeredOverlay")
        .encode_wide()
        .chain(Some(0))
        .collect();
    let hinstance = unsafe { GetModuleHandleW(std::ptr::null()) };
    let wc = WNDCLASSW {
        style: 0,
        lpfnWndProc: Some(DefWindowProcW),
        cbClsExtra: 0,
        cbWndExtra: 0,
        hInstance: hinstance,
        hIcon: std::ptr::null_mut(),
        hCursor: std::ptr::null_mut(),
        hbrBackground: std::ptr::null_mut(),
        lpszMenuName: std::ptr::null(),
        lpszClassName: class_name.as_ptr(),
    };
    let _ = unsafe { RegisterClassW(&wc) };
    let hwnd = unsafe {
        CreateWindowExW(
            WS_EX_LAYERED | WS_EX_TRANSPARENT | WS_EX_NOACTIVATE | WS_EX_TOOLWINDOW,
            class_name.as_ptr(),
            std::ptr::null(),
            WS_POPUP,
            0,
            0,
            1,
            1,
            owner,
            std::ptr::null_mut(),
            hinstance,
            std::ptr::null(),
        )
    };
    (!hwnd.is_null()).then_some(hwnd)
}

/// Opens a native file dialog accepting all video, audio, subtitle, and playlist formats.
pub fn open_media_dialog() -> Option<PathBuf> {
    #[cfg(target_os = "windows")]
    {
        use std::ffi::OsString;
        use std::os::windows::ffi::OsStringExt;
        use windows_sys::Win32::UI::Controls::Dialogs::{
            GetOpenFileNameW, OFN_FILEMUSTEXIST, OFN_NOCHANGEDIR, OFN_PATHMUSTEXIST, OPENFILENAMEW,
        };

        let filter: Vec<u16> = "All Media\0*.mp4;*.mkv;*.webm;*.avi;*.mov;*.wmv;*.flv;*.ts;*.m2ts;*.mts;*.mpg;*.mpeg;*.m4v;*.3gp;*.ogv;*.hevc;*.av1;*.mp3;*.flac;*.opus;*.ogg;*.wav;*.aac;*.m4a;*.alac;*.ac3;*.eac3;*.dts;*.wma;*.ape;*.wv;*.aiff;*.m3u;*.m3u8;*.srt;*.ass;*.ssa;*.vtt\0Video Files\0*.mp4;*.mkv;*.webm;*.avi;*.mov;*.wmv;*.flv;*.ts;*.m2ts;*.mts;*.mpg;*.mpeg;*.m4v;*.3gp;*.ogv\0Audio Files\0*.mp3;*.flac;*.opus;*.ogg;*.wav;*.aac;*.m4a;*.alac;*.ac3;*.eac3;*.dts;*.wma;*.ape;*.wv;*.aiff\0Subtitles\0*.srt;*.ass;*.ssa;*.vtt;*.sub;*.idx;*.sup\0All Files (*.*)\0*.*\0\0"
            .encode_utf16()
            .collect();

        let mut file_buf = vec![0u16; 1024];
        let mut ofn: OPENFILENAMEW = unsafe { std::mem::zeroed() };
        ofn.lStructSize = std::mem::size_of::<OPENFILENAMEW>() as u32;
        ofn.lpstrFilter = filter.as_ptr();
        ofn.lpstrFile = file_buf.as_mut_ptr();
        ofn.nMaxFile = file_buf.len() as u32;
        ofn.Flags = OFN_FILEMUSTEXIST | OFN_PATHMUSTEXIST | OFN_NOCHANGEDIR;

        let ok = unsafe { GetOpenFileNameW(&mut ofn) };
        if ok == 0 {
            return None;
        }
        let len = file_buf.iter().position(|&c| c == 0).unwrap_or(file_buf.len());
        let path = OsString::from_wide(&file_buf[..len]);
        Some(PathBuf::from(path))
    }

    #[cfg(target_os = "linux")]
    {
        let output = std::process::Command::new("zenity").arg("--file-selection").output().ok()?;
        output.status.success().then(|| PathBuf::from(String::from_utf8_lossy(&output.stdout).trim_end()))
    }
    #[cfg(not(any(target_os = "windows", target_os = "linux")))]
    {
        None
    }
}

/// Reads plain UTF-16 text from the OS clipboard (used for `Ctrl+V` stream URLs).
pub fn read_clipboard_text() -> Option<String> {
    #[cfg(target_os = "windows")]
    unsafe {
        use windows_sys::Win32::System::DataExchange::{
            CloseClipboard, GetClipboardData, OpenClipboard,
        };
        use windows_sys::Win32::System::Memory::{GlobalLock, GlobalUnlock};

        const CF_UNICODETEXT: u32 = 13;
        if OpenClipboard(std::ptr::null_mut()) == 0 {
            return None;
        }
        let result = (|| {
            let handle = GetClipboardData(CF_UNICODETEXT);
            if handle.is_null() {
                return None;
            }
            let ptr = GlobalLock(handle) as *const u16;
            if ptr.is_null() {
                return None;
            }
            let mut len = 0usize;
            while len < 4096 && *ptr.add(len) != 0 {
                len += 1;
            }
            let slice = std::slice::from_raw_parts(ptr, len);
            let text = String::from_utf16_lossy(slice);
            let _ = GlobalUnlock(handle);
            Some(text)
        })();
        CloseClipboard();
        result
    }

    #[cfg(not(target_os = "windows"))]
    {
        None
    }
}

/// Only the Windows settings UI can authorize a default application change.
#[cfg(windows)]
pub fn open_default_apps(installed: bool) -> std::io::Result<()> {
    let uri = if installed {
        "ms-settings:defaultapps?registeredAppUser=Vidu"
    } else {
        "ms-settings:defaultapps"
    };
    let explorer = std::env::var_os("SystemRoot")
        .map(PathBuf::from)
        .ok_or_else(|| std::io::Error::other("SystemRoot missing"))?
        .join("explorer.exe");
    std::process::Command::new(explorer).arg(uri).spawn()?;
    Ok(())
}

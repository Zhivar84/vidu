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

    #[cfg(not(target_os = "windows"))]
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

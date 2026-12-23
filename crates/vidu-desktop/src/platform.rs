//! Platform hooks: native child window (`wid`) for zero-copy libmpv rendering
//! and native Open File dialog without heavy external UI frameworks.

use std::path::PathBuf;
use winit::window::Window;

/// Optional native child surface embedded inside the viewport rectangle.
pub struct VideoHost {
    #[cfg(target_os = "windows")]
    hwnd: isize,
    #[cfg(not(target_os = "windows"))]
    _placeholder: (),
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
            Some(Self { hwnd: hwnd as isize })
        }

        #[cfg(not(target_os = "windows"))]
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
        #[cfg(not(target_os = "windows"))]
        {
            None
        }
    }

    pub fn set_bounds(&self, x: i32, y: i32, width: i32, height: i32, visible: bool) {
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
    use windows_sys::Win32::UI::WindowsAndMessaging::{
        CreateWindowExW, DefWindowProcW, LoadCursorW, RegisterClassW, CS_HREDRAW, CS_OWNDC,
        CS_VREDRAW, IDC_ARROW, WNDCLASSW, WS_CHILD, WS_CLIPCHILDREN, WS_CLIPSIBLINGS,
    };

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

    #[cfg(not(target_os = "windows"))]
    {
        None
    }
}

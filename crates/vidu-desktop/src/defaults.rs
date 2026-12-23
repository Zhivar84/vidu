//! Register Vidu as a candidate. Only Windows can approve a default handler.
const EXTENSIONS: &str = ".mp4 .mkv .m4v .mov .webm .avi .wmv .flv .mpg .mpeg .3gp .ogv .mts .m2ts .vob .ts .mp3 .m4a .aac .flac .opus .wav .ogg .wma .aiff .ac3 .dts .m3u .m3u8";
const REGISTERED: &str = r"Software\RegisteredApplications";
const GENERAL: &str = "ms-settings:defaultapps";

struct Player(&'static str);
const INSTALLED: Player = Player("Vidu");
const PORTABLE: Player = Player("ViduPortable");

impl Player {
    fn uri(&self) -> String {
        format!("{GENERAL}?registeredAppUser={}", self.0)
    }
    fn caps(&self) -> String {
        format!(r"Software\{}\Capabilities", self.0)
    }
    fn class(&self) -> String {
        format!(r"Software\Classes\{}.Media", self.0)
    }
    fn entries(&self, exe: &str) -> Vec<(String, String, String)> {
        let caps = self.caps();
        let class = self.class();
        let name = if self.0 == PORTABLE.0 {
            "Vidu Portable"
        } else {
            "Vidu"
        };
        let icon = format!(r#""{exe}",0"#);
        let mut values = vec![
            (class.clone(), String::new(), format!("{name} Media")),
            (format!(r"{class}\DefaultIcon"), String::new(), icon.clone()),
            (
                format!(r"{class}\shell\open\command"),
                String::new(),
                format!(r#""{exe}" "%1""#),
            ),
            (caps.clone(), "ApplicationName".into(), name.into()),
            (
                caps.clone(),
                "ApplicationDescription".into(),
                "Play video, music and playlists".into(),
            ),
            (caps.clone(), "ApplicationIcon".into(), icon),
        ];
        for ext in EXTENSIONS.split_whitespace() {
            values.push((
                format!(r"{caps}\FileAssociations"),
                ext.into(),
                format!("{}.Media", self.0),
            ));
        }
        // Expose the registration only after all of its backing keys exist.
        values.push((REGISTERED.into(), self.0.into(), caps));
        values
    }
}

#[cfg(windows)]
pub use win::{choose, Outcome};

#[cfg(windows)]
mod win {
    use super::*;
    use raw_window_handle::{HasWindowHandle, RawWindowHandle};
    use std::{io, ptr::null};
    use windows_sys::Win32::{
        Foundation::{ERROR_FILE_NOT_FOUND, ERROR_PATH_NOT_FOUND, HWND},
        System::Registry::*,
        UI::{Shell::*, WindowsAndMessaging::*},
    };

    pub enum Outcome {
        Opened,
        Removed,
        Cancelled,
    }

    fn wide(s: &str) -> Vec<u16> {
        s.encode_utf16().chain([0]).collect()
    }
    fn check(code: u32) -> io::Result<()> {
        if code == 0 {
            Ok(())
        } else {
            Err(io::Error::from_raw_os_error(code as i32))
        }
    }
    fn register(root: HKEY, player: &Player, exe: &str) -> io::Result<()> {
        for (key, name, value) in player.entries(exe) {
            let data = wide(&value);
            check(unsafe {
                RegSetKeyValueW(
                    root,
                    wide(&key).as_ptr(),
                    wide(&name).as_ptr(),
                    REG_SZ,
                    data.as_ptr().cast(),
                    (data.len() * 2) as u32,
                )
            })?;
        }
        Ok(())
    }
    fn remove_portable(root: HKEY) -> io::Result<()> {
        let remove = |code| match code {
            ERROR_FILE_NOT_FOUND | ERROR_PATH_NOT_FOUND => Ok(()),
            _ => check(code),
        };
        unsafe {
            remove(RegDeleteKeyValueW(
                root,
                wide(REGISTERED).as_ptr(),
                wide(PORTABLE.0).as_ptr(),
            ))?;
            for key in [PORTABLE.caps(), PORTABLE.class()] {
                remove(RegDeleteTreeW(root, wide(&key).as_ptr()))?;
            }
        }
        Ok(())
    }
    fn open(owner: HWND, uri: &str) -> bool {
        let result = unsafe {
            ShellExecuteW(
                owner,
                wide("open").as_ptr(),
                wide(uri).as_ptr(),
                null(),
                null(),
                SW_SHOWNORMAL,
            )
        };
        result as isize > 32
    }
    #[test]
    fn repair_and_remove_use_isolated_registry_keys() {
        use std::ptr::null_mut;
        let path = wide(&format!(
            r"Software\ViduTest-{}-{}",
            std::process::id(),
            std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)
                .unwrap()
                .as_nanos()
        ));
        let mut root = null_mut();
        unsafe {
            check(RegCreateKeyExW(
                HKEY_CURRENT_USER,
                path.as_ptr(),
                0,
                null(),
                REG_OPTION_NON_VOLATILE,
                KEY_ALL_ACCESS,
                null(),
                &mut root,
                null_mut(),
            ))
            .unwrap();
        }
        let read = |key: &str, name: &str| {
            let mut data = [0u16; 512];
            let mut len = 1024;
            let status = unsafe {
                RegGetValueW(
                    root,
                    wide(key).as_ptr(),
                    wide(name).as_ptr(),
                    RRF_RT_REG_SZ,
                    null_mut(),
                    data.as_mut_ptr().cast(),
                    &mut len,
                )
            };
            if status != 0 {
                return None;
            }
            Some(String::from_utf16(&data[..len as usize / 2 - 1]).unwrap())
        };
        register(root, &INSTALLED, "old.exe").unwrap();
        register(root, &PORTABLE, "portable.exe").unwrap();
        let exe = r"C:\ویدو تست\vidu-desktop.exe";
        register(root, &INSTALLED, exe).unwrap();
        assert_eq!(read(REGISTERED, PORTABLE.0), Some(PORTABLE.caps()));
        remove_portable(root).unwrap();
        assert_eq!(read(REGISTERED, PORTABLE.0), None);
        for (key, name, value) in INSTALLED.entries(exe) {
            assert_eq!(read(&key, &name), Some(value));
        }
        unsafe {
            RegCloseKey(root);
            check(RegDeleteTreeW(HKEY_CURRENT_USER, path.as_ptr())).unwrap();
        }
    }
    pub fn choose(window: &winit::window::Window, portable: bool) -> io::Result<Outcome> {
        let handle = window.window_handle().map_err(io::Error::other)?;
        let RawWindowHandle::Win32(win) = handle.as_raw() else {
            return Err(io::Error::other("Windows handle unavailable"));
        };
        let owner = win.hwnd.get() as HWND;
        let (player, message, buttons) = if portable {
            (&PORTABLE, "نسخهٔ پرتابل با مسیر فعلی در ویندوز ثبت شود؟\n\nYes — ثبت و باز کردن تنظیمات. در فهرست Vidu Portable را انتخاب کن و برای هر پسوند ذخیره کن.\nNo — حذف ثبت نسخهٔ پرتابل\nCancel — بدون تغییر", MB_YESNOCANCEL)
        } else {
            (&INSTALLED, "ویدو در فهرست پخش‌کننده‌های ویندوز ثبت شود؟\n\nدر صفحهٔ تنظیمات، Vidu را پیدا کن. پسوند دلخواه مثل MP4 یا MKV را بزن، Vidu را انتخاب و تأیید کن. این کار را برای هر پسوند تکرار کن.", MB_OKCANCEL)
        };
        let answer = unsafe {
            MessageBoxW(
                owner,
                wide(message).as_ptr(),
                wide("Vidu").as_ptr(),
                buttons | MB_ICONINFORMATION | MB_RIGHT | MB_RTLREADING,
            )
        };
        if answer == 0 {
            return Err(io::Error::last_os_error());
        }
        let removed = match answer {
            IDNO if portable => {
                // Treat a casual "No" as declining registration unless removal is confirmed.
                let confirm = unsafe {
                    MessageBoxW(
                        owner,
                        wide("ثبت Vidu Portable از فهرست برنامه‌های ویندوز پاک شود؟").as_ptr(),
                        wide("Vidu Portable").as_ptr(),
                        MB_YESNO | MB_DEFBUTTON2 | MB_ICONQUESTION | MB_RIGHT | MB_RTLREADING,
                    )
                };
                if confirm != IDYES {
                    return Ok(Outcome::Cancelled);
                }
                remove_portable(HKEY_CURRENT_USER)?;
                true
            }
            IDOK | IDYES => {
                let exe = std::env::current_exe()?;
                register(
                    HKEY_CURRENT_USER,
                    player,
                    exe.to_str()
                        .ok_or_else(|| io::Error::other("Invalid executable path"))?,
                )?;
                false
            }
            _ => return Ok(Outcome::Cancelled),
        };
        unsafe {
            SHChangeNotify(SHCNE_ASSOCCHANGED as i32, SHCNF_IDLIST, null(), null());
        }
        if removed {
            return Ok(Outcome::Removed);
        }
        if open(owner, &player.uri()) || open(owner, GENERAL) {
            Ok(Outcome::Opened)
        } else {
            Err(io::Error::other("Settings → Apps → Default apps"))
        }
    }
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn registration_matches_installer_and_keeps_paths_quoted() {
        let installer = include_str!("../../../packaging/windows/associations.iss");
        let entries = INSTALLED.entries(r"C:\ویدو تست\vidu-desktop.exe");
        assert_eq!(
            EXTENSIONS.split_whitespace().count(),
            installer.matches("FileAssociations").count()
        );
        for ext in EXTENSIONS.split_whitespace() {
            assert!(installer.contains(&format!("ValueName: \"{ext}\"")));
            assert!(entries
                .iter()
                .any(|(k, n, v)| k.ends_with("FileAssociations") && n == ext && v == "Vidu.Media"));
        }
        assert_eq!(entries[2].2, r#""C:\ویدو تست\vidu-desktop.exe" "%1""#);
        assert_eq!(
            INSTALLED.uri(),
            "ms-settings:defaultapps?registeredAppUser=Vidu"
        );
        assert_ne!(INSTALLED.uri(), PORTABLE.uri());
        for (key, name, _) in PORTABLE.entries("p.exe") {
            assert!(key.contains("ViduPortable") || (key == REGISTERED && name == PORTABLE.0));
        }
    }
}

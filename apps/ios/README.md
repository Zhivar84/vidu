# Vidu for iOS (Native SwiftUI Shell + Rust `vidu-ffi`)

این بخش اسکلت اپلیکیشن iOS است که مستقیم به کتابخانهٔ استاتیک `libvidu_ffi.a` (و `MPVKit` / `libmpv.xcframework` برای دیکد سخت‌افزاری `VideoToolbox` و رندر Metal) متصل می‌شود.

## پیش‌نیازها (روی macOS + Xcode)
1. اضافه کردن تارگت‌های iOS:
   ```bash
   rustup target add aarch64-apple-ios aarch64-apple-ios-sim
   ```
2. بیلد کتابخانهٔ استاتیک `vidu-ffi`:
   ```bash
   cargo build -p vidu-ffi --profile mobile --target aarch64-apple-ios
   cargo build -p vidu-ffi --profile mobile --target aarch64-apple-ios-sim
   ```
3. فایل `crates/vidu-ffi/include/vidu.h` را در **Objective-C Bridging Header** پروژهٔ Xcode وارد کنید (`Vidu-Bridging-Header.h`).
4. کتابخانهٔ `libmpv` (LGPL) را همراه با پروژه لینک کرده و `UIView` لایهٔ ویدیو را به `vidu_set_video_window` بدهید.

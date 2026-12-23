# Vidu for Android (Native Kotlin Shell + Rust `vidu-ffi`)

این بخش اسکلت اپلیکیشن اندروید Vidu است که بدون موتور سنگین Dart/WebView مستقیماً روی UI بومی اندروید (Material 3، پشتیبانی کامل از RTL فارسی و PiP) و هستهٔ مشترک `vidu-core` + `libmpv` اجرا می‌شود.

## پیش‌نیازها
1. Android SDK + NDK (r26+) و JDK 17+
2. `cargo-ndk` و تارگت‌های Rust:
   ```bash
   rustup target add aarch64-linux-android armv7-linux-androideabi x86_64-linux-android
   cargo install cargo-ndk
   ```
3. بیلد کتابخانهٔ مشترک `libvidu_ffi.so`:
   ```bash
   cargo ndk -t arm64-v8a -t armeabi-v7a -o app/src/main/jniLibs build -p vidu-ffi --profile mobile
   ```
4. فایل `libmpv.so` (بیلد اندروید با `hwdec=mediacodec` / LGPL) را در `app/src/main/jniLibs/<abi>/` قرار دهید.
## وضعیت فایل‌ها
- لایهٔ JNI آماده است: `app/src/main/cpp/vidu_jni.c` + `CMakeLists.txt`
- پیکربندی Gradle آماده است: `settings.gradle.kts`، `build.gradle.kts` و `app/build.gradle.kts`
- واسط Kotlin/Compose با `SurfaceHolder.Callback`: `ViduBridge.kt` و `MainActivity.kt`

## مراحل بیلد
1. `libvidu_ffi.so` را با `cargo-ndk` بسازید:
   ```bash
   cargo ndk -t arm64-v8a -t armeabi-v7a -o app/src/main/jniLibs build -p vidu-ffi --profile mobile
   ```
2. فایل `libmpv.so` (بیلد اندروید با `hwdec=mediacodec` / LGPL) را در `app/src/main/jniLibs/<abi>/` قرار دهید.
3. پروژه را در Android Studio باز کنید یا `./gradlew assembleDebug` اجرا کنید.

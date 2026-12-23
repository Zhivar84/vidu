# Vidu — پخش‌کننده سبک و همه‌فرمت (Rust + `libmpv`)

یک پخش‌کنندهٔ ویدیویی و صوتی مدرن و کم‌مصرف (الهام‌گرفته از [mpv](https://github.com/mpv-player/mpv)) با هستهٔ مشترک **Rust** برای **Windows، Linux، Android و iOS**.

## معماری (کمترین مصرف رم + رابط کاربری مدرن)

```text
vidu/
├── crates/
│   ├── vidu-core/     # هسته مشترک Rust: لود داینامیک libmpv، پروفایل‌های رم، لیست پخش، تنظیمات، رویدادهای bounded
│   ├── vidu-ffi/      # پل C ABI بدون panic (+ هدر vidu.h) برای اندروید، آیفون و هر UI دیگر
│   ├── vidu-cli/      # پخش‌کننده سبک خط فرمان شبیه mpv
│   └── vidu-desktop/  # رابط گرافیکی مدرن و فوق‌العاده سبک (winit + softbuffer + cosmic-text با پشتیبانی فارسی/RTL)
├── apps/
│   ├── android/       # اسکلت بومی Kotlin + Material 3 (متصل به libvidu_ffi.so)
│   └── ios/           # اسکلت بومی SwiftUI (متصل به libvidu_ffi.a)
└── .github/workflows/ci.yml
```

### چرا این ترکیب؟
- **پشتیبانی واقعی از همه فرمت‌ها:** `vidu-core` هنگام اجرا کتابخانهٔ `libmpv` (`libmpv-2.dll` / `libmpv.so.2` / `libmpv.dylib`) را به‌صورت داینامیک لود می‌کند (تمام فرمت‌های ویدیویی و صوتی، HDR، زیرنویس ASS/SSA/SRT/VTT، استریم HLS/RTSP و شتاب‌دهندهٔ سخت‌افزاری `D3D11VA`/`VAAPI`/`MediaCodec`/`VideoToolbox`).
- **بدون وابستگی C در زمان کامپایل و سازگار با LGPL-2.1+:** پروژه بدون نیاز به `libclang` یا `pkg-config` کامپایل می‌شود و کاربر می‌تواند `libmpv` را به‌راحتی کنار فایل اجرایی قرار دهد یا آپدیت کند.
- **حافظهٔ متعادل و قابل تنظیم (۳ پروفایل):**
  - `low-ram` (`کم‌مصرف`): کش `16MiB` جلو / `4MiB` عقب، `demuxer-donate-buffer=no`، `cache=no` روی فایل لوکال، ۲ ترد دیکد
  - `balanced` (`متعادل` — پیش‌فرض): کش `48MiB` / `16MiB`، `spline36`، تجربهٔ روان با رم پایین
  - `high-quality` (`کیفیت بالا`): کش `128MiB` / `32MiB`، `ewa_lanczos`، `display-resample`
  - **حالت فقط-صوت (`vid=no`, `vo=null`):** هنگام پخش فایل صوتی (FLAC/MP3/Opus/...)، خروجی ویدیو و منابع GPU آزاد می‌شود.
- **UI مدرن و سبک بدون Dart VM / WebView:** دسکتاپ با `winit` + `softbuffer` + `cosmic-text` (شکل‌دهی واقعی فارسی/RTL و آیکون‌های برداری)، و موبایل با UI بومی سبک (Kotlin / SwiftUI). در آینده هم به‌سادگی می‌توان Flutter یا Slint را به `vidu-ffi` متصل کرد.

## اجرا روی ویندوز / لینوکس

```bash
# اجرای تست‌ها
cargo test --workspace

# اجرای رابط دسکتاپ
cargo run -p vidu-desktop

# اجرای خط فرمان
cargo run -p vidu-cli -- --profile balanced --mock -i sample.mkv
```

> **فعال‌سازی پخش واقعی با `libmpv`:**
> - **Windows:** فایل `libmpv-2.dll` (یا `mpv-2.dll`) را کنار `vidu-desktop.exe` / `vidu-cli.exe` قرار دهید یا متغیر `VIDU_LIBMPV_PATH` را تنظیم کنید.
> - **Linux:** بستهٔ `libmpv2` (مثلاً `sudo apt install libmpv2`) را نصب کنید.
> - اگر `libmpv` موجود نباشد، Vidu به‌صورت خودکار در **حالت پیش‌نمایش (`mock`)** باز می‌شود تا UI و کنترل‌ها قابل بررسی باشند.

## کلیدهای میانبر دسکتاپ
| کلید | عملکرد |
|---|---|
| `Space` / `K` | پخش / توقف |
| `←` / `→` | عقب / جلو (۵ ثانیه) |
| `↑` / `↓` | تغییر صدا |
| `M` | بی‌صدا |
| `O` | باز کردن فایل |
| `S` / `A` | تعویض زیرنویس / ترک صدا |
| `P` | نمایش / پنهان کردن لیست پخش |
| `L` | تعویض پروفایل رم (`کم‌مصرف` / `متعادل` / `کیفیت بالا`) |
| `R` | تغییر حالت تکرار |
| `[` / `]` | کم / زیاد کردن سرعت |
| `F` / `F11` | تمام‌صفحه |

## مجوز (License)
**LGPL-2.1-or-later** — جزئیات در فایل [LICENSE](LICENSE).

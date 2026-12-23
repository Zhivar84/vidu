# Vidu — `v0.2.1`

یه پخش‌کنندهٔ سبک، سریع و همه‌فرمت ویدیو و صوت (مبتنی بر **Rust + `libmpv`**) با رابط **کاملاً راست‌چین (RTL)**، بدون پنجرهٔ کنسول مزاحم، و با **فایل نصبی واقعی** و **نسخهٔ پرتابل تمیز**.

---

## کدوم فایل رو دانلود کنم؟ (نسخهٔ [`v0.2.1`](https://github.com/Zhivar84/vidu/releases/tag/v0.2.1))

> خیلی ساده: برای ویندوز اگه **نصب معمولی** می‌خوای، اولی رو بگیر (مثل بقیه برنامه‌ها نصب می‌شه توی Start Menu و راست‌کلیک «Open with»). اگه **نصب نمی‌خوای**، دومی (Portable) رو بگیر!

| سیستم‌عامل | نوع | فایل دانلودی | توضیح ساده |
|---|---|---|---|
| **Windows (64-bit)** | **نصبی (Setup)** | [Vidu-0.2.1-Setup-x64.exe](https://github.com/Zhivar84/vidu/releases/download/v0.2.1/Vidu-0.2.1-Setup-x64.exe) | دقیقاً مثل بقیه برنامه‌ها: بزن روش، Next بزن، نصب می‌شه (شامل `libmpv-2.dll` + میانبر دسکتاپ/منو + راست‌کلیک Open with + حذف از Settings) |
| **Windows (64-bit)** | **پرتابل (بدون نصب)** | [Vidu-0.2.1-Portable-x64.zip](https://github.com/Zhivar84/vidu/releases/download/v0.2.1/Vidu-0.2.1-Portable-x64.zip) | فقط `vidu-desktop.exe` + `libmpv-2.dll` توشه (هیچ فایل اضافه‌ای نیست). اکسترکت کن و بازش کن! |
| **Linux (amd64)** | **نصبی (`.deb`)** | [vidu-linux-x64.deb](https://github.com/Zhivar84/vidu/releases/download/v0.2.1/vidu-linux-x64.deb) | `sudo apt install ./vidu-linux-x64.deb` |
| **Linux (amd64)** | **پرتابل (`tar.gz`)** | [vidu-linux-x64.tar.gz](https://github.com/Zhivar84/vidu/releases/download/v0.2.1/vidu-linux-x64.tar.gz) | اکسترکت کن و `./vidu-desktop` بزن |
| **Android** | **APK یک‌پارچه** | [vidu-android-universal.apk](https://github.com/Zhivar84/vidu/releases/download/v0.2.1/vidu-android-universal.apk) | مستقیم روی گوشی نصب کن (`libmpv.so` برای `arm64-v8a` و `armeabi-v7a` داخلشه!) |
| **iOS** | **بستهٔ Xcode** | [vidu-ios-staticlib.tar.gz](https://github.com/Zhivar84/vidu/releases/download/v0.2.1/vidu-ios-staticlib.tar.gz) | اپل اجازهٔ نصب `.ipa` بدون امضا نمی‌ده؛ روی مک با Xcode بیلد بگیر |

*(فایل‌های برنامه‌نویسی مثل `vidu-cli.exe` و `vidu_ffi.dll` و `vidu.h` رو جدا گذاشتیم توی `vidu-sdk-windows-x64.zip` تا دیگه پوشهٔ برنامه شلوغ نباشه.)*

---

## توی `v0.2.1` چه باگ‌هایی رفع شد؟

- **حذف کامل پنجرهٔ سیاه PowerShell/CMD روی ویندوز:** قبلاً `windows_subsystem = "windows"` نبود و هر بار برنامه رو باز می‌کردی یه ترمینال هم کنارش باز می‌شد — کاملاً حذف شد!
- **رفع باگ اصلی پخش‌نشدن تصویر ویدیوی واقعی روی ویندوز:**
  1. پنجرهٔ اصلی `winit` فاقد استایل `WS_CLIPCHILDREN` بود و `softbuffer` سی بار در ثانیه روی پنجرهٔ ویدیوی `libmpv` رنگ تیره می‌کشید! الان `WS_CLIPCHILDREN` ست می‌شه تا تصویر سخت‌افزاری `libmpv` کامل و بدون پرش نمایش داده بشه.
  2. هندل پنجره (`wid`) الان **قبل از `mpv_initialize()`** به `libmpv` داده می‌شه (استاندارد خود `libmpv`) با فال‌بک `vo=gpu-next,gpu,direct3d`.
  3. کلیک، دبل‌کلیک و اسکرول ماوس از روی ویدیو مستقیم رد می‌شن به پنجرهٔ اصلی (`EnableWindow(child, FALSE)`).
  4. دیگه `SetWindowPos` الکی ۳۰ بار در ثانیه صدا زده نمی‌شه.
  5. خطاهای واقعی `libmpv` توی فایل `%TEMP%\vidu-mpv.log` ذخیره می‌شن تا هیچ مشکلی بی‌صدا گم نشه.
- **نصب‌کنندهٔ واقعی ویندوز (`Setup.exe`)** و **نسخهٔ پرتابل تمیز (`Portable.zip`)**.

---

## امکانات و کلیدهای میانبر

- پشتیبانی از ۷۸ پسوند ویدیویی/صوتی/لیست پخش (`MKV`, `MP4`, `WebM`, `AVI`, `HEVC`, `AV1`, `FLAC`, `MP3`, `Opus`, `EAC3`, `DTS`, `ASS/SRT/VTT`, `M3U/M3U8`, `HLS/RTSP`)
- ۳ پروفایل رم با کلید `L`: **کم‌مصرف** (`16/4 MiB`)، **متعادل** (`48/16 MiB`)، **کیفیت بالا** (`128/32 MiB`) + حالت فقط-صوت (`vid=no`)
- رابط **راست‌چین (RTL)**، اتصال خودکار زیرنویس فارسی و دوبلهٔ هم‌نام، Resume پخش، تمام‌صفحهٔ خودکار و کنترل‌های کامل `mpv` (اکولایزر، نسبت تصویر، دیکدر، رنگ، چرخش، زوم، آینه افقی، `Deinterlace`، `Deband`، `HDR Tone-map`، حلقهٔ `A–B`، تایمر خواب، فصل‌ها، اسکرین‌شات PNG و آمار زنده)

| کلید | کار |
|---|---|
| `Space` / `K` | پخش / توقف |
| `←` / `→` (`Shift`) | عقب/جلو ۵ ثانیه (۳۰ ثانیه) |
| `↑` / `↓` یا اسکرول | صدا |
| `M` | بی‌صدا |
| `O` یا کلیک روی صفحه خالی | باز کردن فایل |
| `U` / `Ctrl+V` | باز کردن لینک استریم |
| `E` | پنل کنترل‌های پیشرفته |
| `I` | آمار زنده (Stats) |
| `S` / `A` | زیرنویس / ترک صدا |
| `P` | لیست پخش |
| `L` | پروفایل رم |
| `V` (`Shift+V`) | نسبت تصویر (مخفی/نمایش زیرنویس) |
| `H` (`Shift+H`) | دیکدر سخت‌افزاری (آینه افقی) |
| `G` / `C` / `N` | اکولایزر / HDR / Deband |
| `B` / `T` / `D` | حلقه `A–B` / همیشه رو / Deinterlace |
| `F` / `F11` / دبل‌کلیک | تمام‌صفحه |
| `F12` / `Ctrl+S` | اسکرین‌شات PNG |
| `Q` | ذخیره موقعیت و خروج |

---

## لایسنس

کد منبع **Vidu**: **LGPL-2.1-or-later** ([LICENSE](LICENSE)). جزئیات باینری‌های `libmpv`: [THIRD_PARTY_NOTICES.txt](THIRD_PARTY_NOTICES.txt).

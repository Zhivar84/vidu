# Vidu — `v0.3.1`

یه پخش‌کنندهٔ سبک، سریع و همه‌فرمت ویدیو و صوت با رابط **راست‌چین (RTL)**، بدون پنجرهٔ کنسول مزاحم، با **هستهٔ مستقل Rust** روی ویندوز (**بدون `libmpv`**) و **به‌روزرسانی خودکار امضاشده با Ed25519**.

> گزارش کامل بازسازی، آزمایش‌ها و مقایسهٔ رم توی [`docs/rewrite-status.md`](docs/rewrite-status.md) هست. نسخه‌های قبلی (`v0.2.1` مبتنی بر `libmpv` و `v0.3.0`) دست‌نخورده نگه داشته شده‌اند.

---

## کدوم فایل رو دانلود کنم؟ (نسخهٔ [`v0.3.1`](https://github.com/Zhivar84/vidu/releases/tag/v0.3.1))

| سیستم‌عامل | نوع | فایل دانلودی | توضیح |
|---|---|---|---|
| **Windows (64-bit)** | **نصبی (Setup)** | [Vidu-0.3.1-Setup-x64.exe](https://github.com/Zhivar84/vidu/releases/download/v0.3.1/Vidu-0.3.1-Setup-x64.exe) | موتور مستقل Rust + FFmpeg 8.1.4 LGPL (بدون `libmpv`) + کلید عمومی `Ed25519` تعبیه‌شده |
| **Windows (64-bit)** | **پرتابل (بدون نصب)** | [Vidu-0.3.1-Portable-x64.zip](https://github.com/Zhivar84/vidu/releases/download/v0.3.1/Vidu-0.3.1-Portable-x64.zip) | استخراج کن و بازش کن؛ تنظیمات (`config.toml`) کنار برنامه ذخیره می‌شه |
| **Windows (64-bit)** | **چک‌سام و مانیفست** | [SHA256SUMS.txt](https://github.com/Zhivar84/vidu/releases/download/v0.3.1/SHA256SUMS.txt) / [latest.json](https://github.com/Zhivar84/vidu/releases/download/v0.3.1/latest.json) / [latest.json.sig](https://github.com/Zhivar84/vidu/releases/download/v0.3.1/latest.json.sig) | هش `SHA-256` و مانیفست امضاشده با `Ed25519` |
| **Linux (amd64)** | **نصبی (`.deb`)** | [vidu-linux-x64.deb](https://github.com/Zhivar84/vidu/releases/download/v0.3.1/vidu-linux-x64.deb) | `sudo apt install ./vidu-linux-x64.deb` (فعلاً مسیر سازگار `libmpv`) |
| **Linux (amd64)** | **پرتابل (`tar.gz`)** | [vidu-linux-x64.tar.gz](https://github.com/Zhivar84/vidu/releases/download/v0.3.1/vidu-linux-x64.tar.gz) | اکسترکت و `./vidu-desktop` |
| **Android** | **APK یک‌پارچه** | [vidu-android-universal.apk](https://github.com/Zhivar84/vidu/releases/download/v0.3.1/vidu-android-universal.apk) | شامل `libmpv.so` (`arm64-v8a` / `armeabi-v7a`) |
| **iOS** | **بستهٔ Xcode** | [Release v0.3.1](https://github.com/Zhivar84/vidu/releases/tag/v0.3.1) | نیاز به بیلد Xcode روی macOS |

*(ابزارهای برنامه‌نویسی شامل `vidu-cli.exe`، `vidu_ffi.dll` و `vidu.h` جداگانه در `vidu-sdk-windows-x64.zip` داخل همین ریلیز قرار دارند.)*

---

## چی تو `0.3.0` عوض شد؟ (بازسازی هستهٔ ویندوز با Rust)

- **استقلال کامل روی ویندوز (`native`):** دیگه از `libmpv-2.dll`، `mpv.exe` یا `ffmpeg.exe` استفاده نمی‌شه؛ فقط ۵ کتابخانهٔ مشترک **FFmpeg 8.1.4 LGPL** (هش SHA-256 تثبیت‌شده) برای دموکس/دیکد لود می‌شن و **تمام کنترل پخش، صف حافظه، ساعت صوتی، زمان‌بندی فریم، همگام‌سازی، seek دقیق و زیرنویس در Rust** نوشته شده.
- **خروجی واقعی Windows:** صدای **WASAPI** با ساعت نمونه‌های شنیده‌شده + تصویر **D3D11** تمام‌پنجره (با fallback خودکار WARP و دیکد سخت‌افزاری D3D11VA با بازگشت نرم‌افزاری).
- **رابط تمام‌پنجره شبیه `mpv`:** وقتی فیلم باز می‌شه، ویدیو ۱۰۰٪ پنجره رو می‌گیره؛ سربرگ و لیست پخش دائمی حذف شدن. نوار کنترل شناور نیمه‌شفاف پایین (`bottombar`)، زیرنویس فارسی/انگلیسی با حروف‌چینی `cosmic-text` و منوها روی یه لایهٔ شفاف (`OverlayHost`) میان بدون این‌که ویدیو سیاه بشه یا کوچیک بشه! نوار بعد از ۵۰۰ میلی‌ثانیه بی‌حرکتی طی ۲۰۰ میلی‌ثانیه محو می‌شه.
- **کاهش چشم‌گیر مصرف رم نسبت به `libmpv` (روی Windows 11، `i5-12450H`، میانهٔ صدک ۹۵ از ۳ اجرا):**

| سناریو | `libmpv` (Private) | **`native` `0.3.0` (Private)** | کاهش |
|---|---:|---:|---:|
| **بیکاری (Idle)** | `116.14 MiB` | **`24.91 MiB`** | **`−78.6%`** |
| **صوت تنها (`FLAC`)** | `117.96 MiB` | **`30.67 MiB`** | **`−74.0%`** |
| **1080p H.264 (`low-ram`)** | `357.54 MiB` | **`265.85 MiB`** | **`−25.6%`** |
| **1080p H.264 (`balanced`)** | `367.93 MiB` | **`302.73 MiB`** | **`−17.7%`** |

- **حالت پرتابل واقعی:** کنار `vidu-desktop.exe` فایل `vidu.portable` قرار داره، پس تنظیمات (`config.toml`) همون‌جا ذخیره می‌شن و هیچ تغییری توی `%APPDATA%` یا رجیستری نمی‌ده.
- **به‌روزرسانی خودکار امن (`crates/vidu-updater`):** بررسی خودکار در پس‌زمینه از [GitHub Releases](https://api.github.com/repos/Zhivar84/vidu/releases/latest) (هر ۲۴ ساعت + تلاش مجدد بعد از اتصال اینترنت، بدون سرویس دائمی یا WebView)، نوتیفیکیشن غیرمزاحم حین پخش، دانلود با نوار پیشرفت/سرعت/ETA/لغو، تشخیص خودکار نسخهٔ **نصبی (`Setup`)** و **پرتابل (`vidu.portable`)** با پشتیبان‌گیری و بازگشت خودکار (rollback) بدون دست‌زدن به `config.toml`، و تأیید اجباری **Ed25519 + SHA-256** (جزئیات تنظیم کلید امضا در [`docs/updater-setup.md`](docs/updater-setup.md)).
- **پشتیبانی از سرعت با حفظ زیر و بمی (WSOLA در Rust)، اکولایزر ۳بانده + حالت شب، مونو/استریو، چرخش، آینه، اسکرین‌شات PNG و زیرنویس داخلی/خارجی SRT/VTT/ASS.**

---

## کلیدهای میانبر پیش‌فرض (استاندارد `mpv v0.42.0`)

*(از منوی **تنظیمات / کلید E** می‌تونی بین کلیدهای `mpv` و نگاشت قدیمی Vidu جابه‌جا شی.)*

| کلید | کار |
|---|---|
| `Space` / `p` / `k` | پخش / مکث |
| `←` / `→` | پرش ۵ ثانیه |
| `Shift+←` / `Shift+→` | پرش دقیق ۱ ثانیه |
| `↑` / `↓` | پرش ۶۰ ثانیه |
| `9` / `0` (یا `/` / `*` یا اسکرول) | کم/زیاد کردن صدا |
| `m` | بی‌صدا |
| `j` / `v` | تغییر زیرنویس / مخفی‌کردن زیرنویس |
| `#` | تغییر ترک صدا |
| `f` / `F11` / دبل‌کلیک | تمام‌صفحه |
| `[` / `]` | سرعت پخش (با حفظ زیر و بمی صدا) |
| `.` / `,` | گام فریم جلو / عقب |
| `z` / `x` | تأخیر زیرنویس −0.1s / +0.1s |
| `s` / `F12` / `Ctrl+S` | اسکرین‌شات PNG |
| `i` | آمار زنده (موتور، صف حافظه، فریم‌ها، نمونهٔ صدا) |
| `e` | منوی کنترل‌های پخش |
| `o` / `u` / `Ctrl+V` | باز کردن فایل / لینک استریم |
| `Ctrl+P` / `l` | لیست پخش شناور |
| `q` / `Q` | خروج / ذخیرهٔ موقعیت و خروج |

---

## ساخت محلی و لایسنس

```sh
# آزمون و ساخت مستقل ویندوز (بدون libmpv)
cargo test -p vidu-core --locked --no-default-features --features native
cargo tree -p vidu-desktop --locked --no-default-features --features native -e features
cargo build -p vidu-desktop --release --locked --no-default-features --features native
powershell -ExecutionPolicy Bypass -File scripts/package-windows-native.ps1 -Version 0.3.0
```

کد منبع **Vidu**: **LGPL-2.1-or-later** ([LICENSE](LICENSE)). جزئیات مجوز و SHA-256 کتابخانه‌های **FFmpeg 8.1.4 LGPL-3.0+**: [THIRD_PARTY_NOTICES.txt](THIRD_PARTY_NOTICES.txt).

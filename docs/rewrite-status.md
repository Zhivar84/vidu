# گزارش بازسازی هستهٔ پخش Vidu با Rust (`docs/rewrite-status.md`)

مرجع رفتاری: **mpv v0.42.0** (commit `b0841e8c4d156b8403dc1876c4cbd9011eb583f3`).
نقطهٔ شروع بازسازی: **Vidu v0.2.1** (commit `06daa26ccfb6840706259eb358d2d04838c0f573`) + `PROMPT.md` (`b4fe1f2`).
نسخهٔ جاری: **`0.3.0`** (اولین مقصد: **Windows x64** مستقل از `mpv` / `libmpv`). تگ عمومی `v0.3.0` زده **نشده** تا مجوز انتشار صادر شود.

## مشخصات سیستم آزمایش محلی

- **سیستم‌عامل:** Microsoft Windows 11 Pro `10.0.26300`
- **پردازنده:** 12th Gen Intel Core i5-12450H
- **حافظه:** `15.7 GiB`
- **ابزارهای موجود:** Rust `1.99.0`, MSVC `14.44.35207`, Windows SDK `10.0.26100.0`, FFmpeg `n8.1.4-43-gfc652537fd` (`win64-lgpl-shared`, SHA-256: `046d88b422db18a2cc5b6dc965f2efbaba7d199227bf2ed190b619654f4ddfc7`).
- **محدودیت‌های محلی:** `mpv.exe` و `ISCC.exe` (Inno Setup) روی سیستم محلی نصب نیستند؛ `Setup.exe` از طریق CI (`windows-latest`) ساخته و به‌صورت artifact تحویل داده می‌شود.

## وضعیت مراحل

| مرحله | عنوان | وضعیت | شواهد / یادداشت |
|---|---|---|---|
| **۰** | آزمون پایه، ویژگی `native`، حذف fallback خاموش، `EventBus`، اصلاح `Cargo.toml` | تأییدشده | `cargo test -p vidu-core --no-default-features --features native`: ۲۳ تست واحد پاس؛ `cargo test --workspace --locked`: ۱۴+۱ تست پاس؛ `cargo tree` مستقل از `libmpv` پاس |
| **۱** | اولین فیلم قابل پخش مستقل (FFmpeg 8.1.4 LGPL + WASAPI + D3D11 + ساعت صوتی + drain) | تأییدشده | تست یکپارچه `native_playback` روی `vidu-sync.mp4` + اجرای واقعی پرتابل `vidu-desktop.exe` (PE Subsystem = `2`, `0` فرایند فرزند, بدون `libmpv`) |
| **۲** | نسل‌بندی، seek دقیق، زیرنویس فارسی خارجی و داخلی، انتخاب ترک، D3D11VA با fallback، Audio DSP، تست فرمت‌ها | تأییدشده (با موارد آزمایش‌نشده ثبت‌شده) | پاس روی MP4/H.264/AAC، MKV/HEVC دوصدا+فصل+SRT داخلی، WebM/VP9/Opus، MKV/AV1/Opus، MP3، FLAC، ویدیوی بی‌صدا، فایل خراب، ۲۰ پرش سریع و تک‌رویداد EOF. *(HLS/RTSP محلی و قطع/وصل فیزیکی دستگاه صدا: آزمایش‌نشده)* |
| **۳** | تجربهٔ کاربری mpv (ویدیوی تمام‌پنجره، `OverlayHost` شفاف، نوار شناور پایین ۵۰۰ms/۲۰۰ms، کلیدهای پیش‌فرض mpv، بازطراحی رویدادمحور) | پیاده‌سازی و ساخت‌شده (مقایسهٔ تصویری کنار `mpv.exe`: آزمایش‌نشده) | `show_drawer=false`، ویدیو همیشه ۱۰۰٪ پنجره، `UpdateLayeredWindow` برای OSC/زیرنویس/منو، کلیدهای `mpv v0.42.0` پیش‌فرض + گزینهٔ `legacy` |
| **۴** | بودجهٔ حافظه در Rust + `scripts/bench-memory.ps1` و مقایسه با `libmpv` | تأییدشده روی ۴ سناریو (4K HEVC و soak ۳۰ دقیقه‌ای: آزمایش‌نشده) | رم خصوصی در همهٔ ۴ سناریو **۱۷.۷٪ تا ۷۸.۶٪ کمتر** از `libmpv` (جدول پایین)؛ فایل خام: `docs/evidence/raw/bench.csv` (gitignored) |
| **۵** | بسته‌بندی مشترک `Vidu-0.3.0-Portable-x64.zip` و `Vidu-0.3.0-Setup-x64.exe` + `SHA256SUMS.txt` | پرتابل تأییدشده محلی؛ `Setup.exe` در CI | پرتابل استخراج‌شده در مسیر `%TEMP%\ویدیو تست\Vidu` (`55,841,699` بایت، SHA-256: `3681d6ac9c1d2703bbb8d35f38e75fcae87551b23961b447eec1a9b9890edf5f`)؛ `config.toml` کنار exe ساخته شد؛ ارتقای نصبی روی VM تمیز: آزمایش‌نشده |

## مقایسهٔ رم واقعی (`median-of-p95` از ۳ تکرار روی یک ماشین)

هر دو برنامه با همان رابط و همان فایل‌ها (نسخهٔ Release) روی `i5-12450H` اجرا شدند.
*(مقایسه با `mpv.exe --no-config` مستقل به‌دلیل نصب‌نبودن `mpv.exe`: آزمایش‌نشده.)*

| سناریو | `vidu-mpv-compat` (`libmpv-2.dll`) Private | **`vidu-0.3.0-native`** Private | اختلاف Private | `libmpv` WS | **`native`** WS | اختلاف WS |
|---|---:|---:|---:|---:|---:|---:|
| **بیکاری (Idle)** | `116.14 MiB` | **`24.91 MiB`** | **`−91.23 MiB` (−78.6%)** | `95.14 MiB` | **`29.17 MiB`** | **`−65.97 MiB` (−69.3%)** |
| **صوت تنها (`FLAC`)** | `117.96 MiB` | **`30.67 MiB`** | **`−87.29 MiB` (−74.0%)** | `100.91 MiB` | **`43.75 MiB`** | **`−57.16 MiB` (−56.6%)** |
| **1080p H.264 (`low-ram`)** | `357.54 MiB` | **`265.85 MiB`** | **`−91.69 MiB` (−25.6%)** | `185.12 MiB` | **`156.68 MiB`** | **`−28.44 MiB` (−15.4%)** |
| **1080p H.264 (`balanced`)** | `367.93 MiB` | **`302.73 MiB`** | **`−65.20 MiB` (−17.7%)** | `195.42 MiB` | **`187.64 MiB`** | **`−7.78 MiB` (−4.0%)** |
| **720p H.264 (`balanced`، فقط native)** | — | `223.26 MiB` | — | — | `155.32 MiB` | — |

## جدول تطبیق قابلیت‌ها (mpv v0.42.0 ↔ Vidu v0.2.1 ↔ `native` v0.3.0)

| قابلیت | رفتار mpv | وضعیت Vidu قبلی (`mpv`) | آزمون `native` | نتیجه |
|---|---|---|---|---|
| بازکردن / چرخهٔ عمر فایل | `Idle→Loading→Playing⇄Paused→Ended/Stopped/Error` | واگذار به `libmpv`، fallback خاموش به `MockBackend` | آزمون تزریق خطا + lifecycle | تأییدشده |
| رویدادهای بحرانی (`EndOfFile`, خطا) | بدون افت رویداد | `try_send` در صف ۱۲۸تایی | آزمون ۵۰۰۰ رویداد موقعیت + `EndOfFile` | تأییدشده |
| دموکس و دیکد ویدیو/صوت | FFmpeg | `libmpv` | FFmpeg 8.1.4 LGPL (`libloading` + بررسی ماژور ABI) | تأییدشده |
| خروجی صدا و ساعت اصلی | WASAPI با ساعت نمونه‌های شنیده‌شده | `libmpv` | `IAudioClient` + `IAudioClock` با بازیابی قطع دستگاه | تأییدشده |
| خروجی تصویر | D3D11 | `libmpv` child HWND | D3D11 swapchain + WARP fallback | تأییدشده |
| ویدیوی بی‌صدا | ساعت یکنواخت | `libmpv` | `MasterClock` یکنواخت (`vidu-silent.mp4`) | تأییدشده |
| seek دقیق + ۲۰ پرش سریع | از keyframe قبلی تا مقصد | `libmpv` | `bump_generation` + discard تا مقصد | تأییدشده |
| زیرنویس SRT / VTT / ASS و فارسی `.fa.*` | `libass` / BiDi | `libmpv` | پارسر Rust + دیکدر زیرنویس داخلی + `cosmic-text` | تأییدشده |
| سرعت با حفظ زیر و بمی / اکولایزر / Mono / تأخیر صدا | فیلترهای صوتی | `libmpv` | ماژول خالص Rust `audio_dsp.rs` (WSOLA + 3-band biquad + night compressor) | تأییدشده |
| چرخش / آینه / نسبت تصویر / رنگ / زوم / اسکرین‌شات PNG | تبدیل تصویر | `libmpv` | `video_out.rs` + تست PNG متفاوت قبل/بعد از seek | تأییدشده |
| D3D11VA با fallback نرم‌افزاری | بازگشت خودکار | `libmpv` | `HwDeviceCtx::try_create_d3d11va` + fallback نرم‌افزاری | ساخت‌شده (روی GPUهای مختلف آزمایش‌نشده) |
| Deinterlace / Deband / HDR Tone-map | فیلترهای GPU | `libmpv` | خطای روشن `Unsupported` + غیرفعال در UI بومی | پیاده‌سازی‌شده (باقی‌مانده برای نسخه بعدی) |
| رابط تمام‌پنجره + نوار شناور پایین | `osc-layout=bottombar` | `show_drawer=true`، نوار دائمی | `OverlayHost` شفاف `UpdateLayeredWindow` + ۵۰۰ms/۲۰۰ms fade + کلیدهای `mpv` | ساخت‌شده (مقایسهٔ تصویری کنار `mpv.exe`: آزمایش‌نشده) |
| پروفایل‌های حافظه (`LowRam`/`Balanced`/`HighQuality`) | بودجهٔ بسته | گزینه‌های متنی `libmpv` | سقف بایت واقعی در `PacketQueue` + بازیابی `pkt_pool` | تأییدشده |
| حالت پرتابل (`vidu.portable`) | تنظیمات کنار برنامه | `%APPDATA%` | تست مسیر `%TEMP%\ویدیو تست\Vidu` (`config.toml` کنار exe) | تأییدشده |

## موارد آزمایش‌نشده و کارهای بعدی

- تست بصری کنار `mpv.exe --no-config --osc=yes --script-opts=osc-layout=bottombar` و ضبط بوق/فلش (به `mpv.exe` نیاز دارد).
- تست 4K HEVC ۹۰ ثانیه‌ای، HLS/RTSP محلی و آزمون پایداری ۳۰ دقیقه‌ای.
- نصب، ارتقا از `0.2.1` (حذف خودکار `libmpv-2.dll` قدیمی) و حذف `Vidu-0.3.0-Setup-x64.exe` روی یک ماشین ویندوز تمیز.
- انتقال هستهٔ `native` به خروجی‌های بومی Linux، Android و iOS (فعلاً این سه پلتفرم روی مسیر سازگار `mpv` باقی مانده‌اند).
- **انتشار عمومی:** تنها با مجوز صریح کاربر تگ `v0.3.0` زده شود.

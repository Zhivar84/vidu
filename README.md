<div align="center">
  <picture>
    <source media="(prefers-color-scheme: dark)" srcset="assets/branding/logo-dark.svg">
    <img alt="Vidu" src="assets/branding/logo-light.svg" width="216">
  </picture>

  <h1 dir="rtl">ویدو، وقتِ تماشاست</h1>
  <p dir="rtl">فیلم رو بنداز توی پنجره و پخش کن. وقتی دستت رو از روی ماوس برداری، کنترل‌ها کنار می‌رن و تصویر می‌مونه و زیرنویست.</p>

  <a href="https://github.com/Zhivar84/vidu/releases/latest"><img alt="نسخهٔ پایدار" src="https://img.shields.io/github/v/release/Zhivar84/vidu?color=16847e&amp;label=Vidu"></a>
  <a href="https://github.com/Zhivar84/vidu/actions/workflows/ci.yml"><img alt="وضعیت ساخت" src="https://github.com/Zhivar84/vidu/actions/workflows/ci.yml/badge.svg?branch=main"></a>
  <a href="https://github.com/Zhivar84/vidu/releases"><img alt="مجموع دریافت فایل‌های انتشار" src="https://img.shields.io/github/downloads/Zhivar84/vidu/total?color=5266ba"></a>
  <a href="LICENSE"><img alt="LGPL 2.1+" src="https://img.shields.io/badge/license-LGPL_2.1%2B-566476"></a>

  <h2 dir="rtl">دانلود برای ویندوز ۶۴ بیتی</h2>
  <a href="https://github.com/Zhivar84/vidu/releases/latest/download/Vidu-Setup-x64.exe"><img src="assets/download-buttons/setup.svg" width="248" alt="دانلود نسخهٔ نصبی ویندوز"></a>
  <a href="https://github.com/Zhivar84/vidu/releases/latest/download/Vidu-Portable-x64.zip"><img src="assets/download-buttons/portable.svg" width="248" alt="دانلود نسخهٔ پرتابل ویندوز"></a>

  <p dir="rtl">برای استفادهٔ روزمره <a href="https://github.com/Zhivar84/vidu/releases/latest/download/Vidu-Setup-x64.exe"><b>نسخهٔ نصبی</b></a> رو پیشنهاد می‌کنیم. برای فلش یا اجرای بدون نصب، <a href="https://github.com/Zhivar84/vidu/releases/latest/download/Vidu-Portable-x64.zip">نسخهٔ پرتابل</a> رو بگیر.</p>
  <a href="https://github.com/Zhivar84/vidu/releases/latest/download/vidu-android-universal.apk"><img src="assets/download-buttons/android.svg" width="176" alt="دانلود اندروید"></a>
  <a href="https://github.com/Zhivar84/vidu/releases/latest/download/vidu-linux-x64.deb"><img src="assets/download-buttons/deb.svg" width="176" alt="دانلود بستهٔ دبیان"></a>
  <a href="https://github.com/Zhivar84/vidu/releases/latest/download/vidu-linux-x64.tar.gz"><img src="assets/download-buttons/linux.svg" width="176" alt="دریافت آرشیو لینوکس"></a>
  <a href="https://github.com/Zhivar84/vidu/releases"><img src="assets/download-buttons/all.svg" width="176" alt="همهٔ نسخه‌ها"></a>
</div>

<p align="center">
  <img src="assets/screenshots/context.png" alt="منوی فارسی ویدو روی فیلم در حال پخش با زیرنویس فارسی" width="880">
</p>

<div dir="rtl">

## از کجا شروع کنم؟

**ویندوز** — نصاب رو اجرا کن. اگه نسخهٔ پرتابل رو گرفتی، کل پوشه رو از حالت فشرده خارج کن و `vidu-desktop.exe` رو باز کن. فایل‌های کنار برنامه رو نگه دار. توی نسخهٔ ویندوز لازم نیست mpv یا بستهٔ کدک جدا نصب کنی.

**اندروید** — [فایل APK](https://github.com/Zhivar84/vidu/releases/latest/download/vidu-android-universal.apk) برای گوشی‌های ARM آماده شده. این بسته آزمایشیه و با کلید توسعه ساخته می‌شه. ممکنه اندروید اجازهٔ نصب مستقیم روی نسخهٔ قبلی رو نده.

**لینوکس** — فایل‌های اصلی ۰٫۳٫۲ به glibc نسخهٔ ۲٫۴۳ یا بالاتر نیاز دارن. با `ldd --version` می‌تونی نسخهٔ سیستم رو ببینی. برای سیستم‌هایی با glibc نسخهٔ ۲٫۳۵ تا ۲٫۴۲ مثل اوبونتو ۲۲٫۰۴ و ۲۴٫۰۴ و دبیان ۱۲ و ۱۳، [بستهٔ سازگار deb](https://github.com/Zhivar84/vidu/releases/download/v0.3.2/vidu-linux-x64-glibc235.deb) یا [آرشیو سازگار](https://github.com/Zhivar84/vidu/releases/download/v0.3.2/vidu-linux-x64-glibc235.tar.gz) رو بگیر. [هش این دو فایل](https://github.com/Zhivar84/vidu/releases/download/v0.3.2/SHA256SUMS-glibc235.txt) جداست.

روی سیستم‌های ۶۴ بیتی با glibc نسخهٔ ۲٫۴۳ به بالا، [بستهٔ deb](https://github.com/Zhivar84/vidu/releases/latest/download/vidu-linux-x64.deb) رو بگیر و توی پوشهٔ دانلود دستور `sudo apt install ./vidu-linux-x64.deb` رو اجرا کن. برای بستهٔ سازگار، نام فایل رو به `vidu-linux-x64-glibc235.deb` تغییر بده. برای [آرشیو tar.gz](https://github.com/Zhivar84/vidu/releases/latest/download/vidu-linux-x64.tar.gz)، اول libmpv و Zenity رو نصب کن، بعد از استخراج، داخل پوشهٔ برنامه `./vidu-desktop` رو اجرا کن.

## چطور فیلم‌ها با ویدو باز بشن؟

۱. موقع نصب ویندوز، گزینهٔ **Open With** رو روشن بذار.

۲. در آخر نصب، گزینهٔ انتخاب فایل‌ها رو بزن. بعداً هم از **منو ← تنظیمات ← پخش‌کنندهٔ پیش‌فرض ویندوز** به همون صفحه می‌رسی.

۳. توی **Default apps** اسم Vidu رو پیدا کن. برای هر پسوند مثل `.mp4`، `.mkv` یا `.mp3` برنامهٔ دلخواهت رو انتخاب کن. مثلاً می‌تونی فیلم‌ها رو با ویدو ببینی و پخش موسیقی رو به برنامهٔ قبلی بسپری.

برای نسخهٔ پرتابل روی یک فایل راست‌کلیک کن، از **Open with** فایل اجرایی ویدو رو انتخاب کن و **Always** رو بزن. اگه پوشه رو جابه‌جا کنی، باید مسیر تازه رو دوباره انتخاب کنی.

## وسط فیلم چی لازم داری؟

- **زیرنویس عقب افتاده؟** با `z` زمان نمایش رو یک‌دهم ثانیه جلو بیار. اگه زود میاد، `x` رو بزن. برای اندازهٔ متن و انتخاب فایل، بخش «زیرنویس» رو باز کن.
- **دوبله رو عوض می‌کنی؟** از بخش «صدا» ترک دلخواهت رو انتخاب کن. تنظیمات اکولایزر و تأخیر صدا هم همون‌جاست.
- **قسمتی رو دوباره می‌خوای ببینی؟** از بخش «پخش»، شروع و پایان حلقهٔ A–B رو انتخاب کن.
- **چند قسمت پشت سر هم داری؟** فایل‌ها رو با هم بنداز توی پنجره و با `Ctrl+P` فهرست پخش رو باز کن.

با راست‌کلیک یا کلید `E` منو باز می‌شه. با کلیدهای بالا و پایین حرکت کن، با `Enter` انتخاب کن و با `Esc` برگرد.

</div>

<p align="center">
  <img alt="پخش فیلم با زیرنویس فارسی" src="assets/screenshots/movie.png" width="48%">
  <img alt="فهرست پخش و کنترل‌های شناور" src="assets/screenshots/playlist.png" width="48%">
</p>

<details dir="rtl">
<summary>صفحهٔ شروع و تنظیمات صدا، تصویر و زیرنویس رو ببین</summary>

<p align="center">
  <img alt="صفحهٔ شروع" src="assets/screenshots/home.png" width="48%">
  <img alt="تنظیمات صدا" src="assets/screenshots/sound.png" width="48%">
  <img alt="تنظیمات تصویر" src="assets/screenshots/video.png" width="48%">
  <img alt="تنظیمات زیرنویس" src="assets/screenshots/subtitles.png" width="48%">
</p>

تصویرها از اجرای نسخهٔ دسکتاپ روی لینوکس با یک کلیپ آزمایشی گرفته شدن. گزینهٔ انتخاب پخش‌کنندهٔ پیش‌فرض مخصوص ویندوزه.

</details>

<div dir="rtl">

## میانبرهای پرکاربرد

| کلید | کاربرد |
|---|---|
| `Space` | پخش یا مکث |
| `←` و `→` | پنج ثانیه عقب یا جلو |
| `Shift` همراه فلش چپ یا راست | یک ثانیه جابه‌جایی دقیق |
| `9` و `0` یا چرخ ماوس | تنظیم بلندی صدا |
| `m` | قطع و وصل صدا |
| `j` و `v` | انتخاب و نمایش یا پنهان کردن زیرنویس |
| `#` | انتخاب ترک صدا |
| `[` و `]` | تغییر سرعت |
| `F11` یا دبل‌کلیک | تمام‌صفحه |
| `F12` | عکس گرفتن از فیلم |
| `Q` | ذخیرهٔ جای پخش و خروج |

این جدول برای کلیدهای پیش‌فرضه. اگه به کلیدهای قدیمی ویدو عادت داری، توی تنظیمات حالت کلاسیک رو انتخاب کن.

## چند سؤال کوتاه

**آپدیت وسط فیلم مزاحمم می‌شه؟**

وقتی ویدو بازه و به اینترنت وصلی، معمولاً روزی یک بار نسخهٔ جدید رو بررسی می‌کنه. موقع پخش فقط یه اعلان می‌بینی. خودت انتخاب می‌کنی دانلود کنی، بعداً تصمیم بگیری یا از اون نسخه بگذری. برای بررسی دستی یا خاموش کردن بررسی خودکار، به «تنظیمات ← به‌روزرسانی» برو. نصب از داخل برنامه فعلاً مخصوص ویندوزه و از نسخهٔ ۰٫۳٫۱ شروع شده.

**چطور زیرنویس فارسی رو خودکار پیدا کنه؟**

فیلم و زیرنویس رو کنار هم بذار. مثلاً برای `film.mkv` اسم زیرنویس رو بذار `film.fa.srt`.

**برای سیستم کم‌رم کدوم تنظیم بهتره؟**

از بخش «تنظیمات»، پروفایل حافظه رو روی «کم‌مصرف» بذار. اگه فقط به صدا نیاز داری، حالت «فقط صدا» رو امتحان کن.

</div>

<details dir="rtl">
<summary>اعداد مصرف حافظه چطور اندازه‌گیری شدن؟</summary>

در [آزمایش نسخهٔ ۰٫۳٫۰ روی ویندوز ۱۱](docs/rewrite-status.md)، مصرف حافظهٔ خصوصی برای ویدیوی 1080p با کدک H.264 در حالت کم‌مصرف حدود ۲۶۶ مگابایت دودویی بود. مسیر قبلی ویدو با libmpv در همون آزمون حدود ۳۵۸ مگابایت مصرف کرد. این اعداد به دستگاه و فایل وابسته‌ان و مقایسهٔ مستقیمی با برنامهٔ مستقل mpv انجام نشده.

</details>

<details dir="rtl">
<summary>ساخت برنامه، فایل‌های فنی و مجوز</summary>

نسخهٔ ویندوز از هستهٔ Rust، کتابخانه‌های FFmpeg، خروجی WASAPI و D3D11 استفاده می‌کنه. برای ساخت، Rust پایدار، ابزارهای MSVC، کیت توسعهٔ ویندوز و Inno Setup 6 لازم داری.

```powershell
cargo test --workspace --locked
cargo test -p vidu-core --locked --no-default-features --features native
powershell -ExecutionPolicy Bypass -File scripts/package-windows-native.ps1 -RequireInstaller
```

[بستهٔ توسعهٔ ویندوز](https://github.com/Zhivar84/vidu/releases/latest/download/vidu-sdk-windows-x64.zip) · [ساخت iOS در Xcode](apps/ios/README.md) · [هش فایل‌ها](https://github.com/Zhivar84/vidu/releases/latest/download/SHA256SUMS.txt) · [فهرست آپدیت](https://github.com/Zhivar84/vidu/releases/latest/download/latest.json) · [امضا](https://github.com/Zhivar84/vidu/releases/latest/download/latest.json.sig) · [راهنمای امضای انتشار](docs/updater-setup.md)

کد ویدو با مجوز [LGPL-2.1-or-later](LICENSE) منتشر می‌شه. [مجوز کتابخانه‌ها و اجزای همراه](THIRD_PARTY_NOTICES.txt) رو هم ببین.

</details>

<p align="center"><a href="https://github.com/Zhivar84/vidu/releases/latest">تازه‌ترین تغییرات</a> · <a href="https://github.com/Zhivar84/vidu/issues">گزارش مشکل و پیشنهاد</a></p>

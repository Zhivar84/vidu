# ویدو برای اندروید

ویدو از رابط Kotlin و Compose، هستهٔ Rust و libmpv استفاده می‌کند. فایل‌ها با انتخاب‌گر سیستم باز می‌شوند و برای انتخاب یک فیلم نیازی به دسترسی به کل گالری نیست.

[راهنمای فارسی انتشار در گوگل‌پلی](GOOGLE_PLAY.fa.md)

## آزمایش

از بخش Actions در مخزن، آخرین اجرای موفق **Vidu CI** را باز کن. در بخش Artifacts، بستهٔ **vidu-android-apk** را بگیر و ZIP را باز کن. نسخهٔ تست با شناسهٔ `app.vidu.player.preview036` کنار نسخهٔ اصلی نصب می‌شود. کلید دیباگ ممکن است بین اجراهای CI تغییر کند.

روی دستگاه واقعی این موارد را آزمایش کن.

- باز شدن برنامه از آیکون، بدون فایل اولیه
- انتخاب فیلم و فایل صوتی با دکمهٔ «انتخاب فایل»
- پخش از طریق «باز کردن با» در فایل‌منیجر با مجوز موقت خواندن
- چرخش، رفتن به پس‌زمینه، بازگشت و تعویض فایل

## ساخت محلی

پیش‌نیازها شامل JDK 17، Gradle 8.11.1، Android SDK 36، NDK r27c، ‏CMake 3.22.1 و Rust پایدار هستند. از ریشهٔ مخزن اجرا کن. مسیر NDK را با نصب محلی هماهنگ کن.

```bash
export ANDROID_NDK_HOME="$ANDROID_HOME/ndk/27.2.12479018"
rustup target add aarch64-linux-android armv7-linux-androideabi x86_64-linux-android
cargo install cargo-ndk --locked
cargo ndk -t arm64-v8a -t armeabi-v7a -t x86_64 --platform 24 -o apps/android/app/src/main/jniLibs build -p vidu-ffi --profile mobile
```

برای هر سه معماری، مطابق [گردش کار ساخت](../../.github/workflows/ci.yml) نسخهٔ سازگار `libmpv.so` را کنار `libvidu_ffi.so` در `apps/android/app/src/main/jniLibs/<abi>/` قرار بده. این کتابخانه باید تابع `av_jni_set_java_vm` را صادر کند.

```bash
(cd apps/android && gradle :app:assembleDebug :app:bundleRelease)
python3 scripts/check-android-libs.py apps/android/app/build/outputs/apk/debug/app-debug.apk
python3 scripts/check-android-libs.py apps/android/app/build/outputs/bundle/release/app-release.aab
```

بررسی بسته‌ها به Python 3 و readelf نیاز دارد. تست راه‌اندازی CI برنامه را در شبیه‌ساز x86_64 باز می‌کند و باز شدن صفحهٔ اصلی بدون بارگذاری موتور و نمایش تصویر یک نمونهٔ MP4 را روی اندروید ۱۶ بررسی می‌کند. در صورت خطای موتور، ویدو پخش همان فایل را با MediaPlayer اندروید امتحان می‌کند. برای انتشار عمومی، پخش روی گوشی‌های ARM و امضای نسخهٔ اصلی را هم بررسی کن.

## نکات پخش روی گوشی واقعی

- موتور mpv با `vo=gpu` و زمینهٔ EGL خود دستگاه کار می‌کند و رمزگشایی سخت‌افزاری روی `mediacodec-copy` است. گزینهٔ `gpu-sw` عمداً تنظیم نمی‌شود، چون رسترایزر نرم‌افزاری OpenGL روی بیشتر گوشی‌ها وجود ندارد و نتیجه‌اش تصویر سیاه با صدای در حال پخش بود، در حالی که شبیه‌ساز x86_64 آن را داشت و تست‌ها سبز می‌شدند.
- اگر موقعیت پخش تا ۱۰ ثانیه از صفر جلو نرود، برنامه خودش به پخش‌کنندهٔ اندروید (MediaPlayer) سوییچ می‌کند تا کاربر روی صفحهٔ سیاه نماند.
- چرخش صفحه پخش را روی سطح جدید از همان موقعیت ادامه می‌دهد و «باز کردن با ویدو» وقتی برنامه باز است فایل جدید را پخش می‌کند.

# راه‌اندازی امضای دیجیتال به‌روزرسانی خودکار (`Ed25519`)

سیستم به‌روزرسانی خودکار Vidu (`crates/vidu-updater`) **هیچ‌گاه** بررسی امضای `Ed25519` یا هش `SHA-256` را دور نمی‌زند. تا وقتی کلیدهای امضا تنظیم نشوند، برنامه نسخهٔ جدید را فقط به‌صورت «تأییدنشده» گزارش می‌دهد و نصب خودکار را مسدود می‌کند.

برای انتشار نسخه‌های بعدی ویدو، جفت کلید فعلی رو نگه دار. نسخه‌های نصب‌شده برای تأیید آپدیت به همین کلید عمومی اعتماد می‌کنن. ساخت کلید تازه برای هر انتشار، آپدیت کاربرهای قبلی رو قطع می‌کنه.

## تنظیم یک‌باره روی GitHub (حدود ۲ دقیقه)

1. فقط برای راه‌اندازی اولیهٔ یک پروژهٔ تازه، روی سیستم امن خودت یک کلید تازه بساز:
   ```sh
   pip install cryptography   # در صورت نیاز
   python scripts/generate-updater-keypair.py
   ```
2. مقدار **`VIDU_UPDATER_PRIVATE_KEY`** را **فقط** در GitHub Actions Secrets ذخیره کن:
   - مسیر: `Settings → Secrets and variables → Actions → Secrets → New repository secret`
   - نام: `VIDU_UPDATER_PRIVATE_KEY`
   - **هرگز** کلید خصوصی را در سورس، فایل اجرایی، ایشو یا گزارش CI قرار نده.
3. مقدار **`VIDU_UPDATER_PUBLIC_KEY`** را در GitHub Repository Variables ذخیره کن:
   - مسیر: `Settings → Secrets and variables → Actions → Variables → New repository variable`
   - نام: `VIDU_UPDATER_PUBLIC_KEY`
   - اگر متغیر عمومی خالی باشه، CI از Secret هم‌نام استفاده می‌کنه.
   - در زمان بیلد (`ci.yml`)، این کلید عمومی به‌صورت مستقیم داخل باینری `vidu-desktop.exe` قرار می‌گیرد.

## آنچه CI هنگام انتشار تگ `v*` می‌سازد

پس از ساخت بسته‌ها، `scripts/sign-manifest.py` سه فایل زیر را تولید و همراه نسخه منتشر می‌کند:

- `latest.json`: نسخه، تاریخ انتشار، متن تغییرات، لینک‌های رسمی دانلود، معماری، حجم و هش `SHA-256` هر فایل.
- `latest.json.sig`: امضای دیجیتال `Ed25519` (با کلید `VIDU_UPDATER_PRIVATE_KEY`) روی بایت‌های خام `latest.json`.
- `SHA256SUMS.txt`: فهرست هش `SHA-256` بسته‌های منتشرشده.

*(گردش کار CI ابتدا بسته‌ها و `latest.json` / `latest.json.sig` / `SHA256SUMS.txt` را می‌سازد و پس از امضای معتبر، ریلیز را به‌عنوان نسخهٔ نهایی منتشر می‌کند.)*

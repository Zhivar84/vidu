set -eu
pkg=app.vidu.player.preview
trap 'adb logcat -d > android-log.txt; adb exec-out screencap -p > android-screen.png' EXIT
adb install -r vidu-android-universal.apk
adb logcat -c
adb shell am start -W -n "$pkg/app.vidu.player.MainActivity"
sleep 6
adb shell pidof "$pkg"
adb shell uiautomator dump /sdcard/vidu.xml
adb exec-out cat /sdcard/vidu.xml > /tmp/vidu.xml
grep -q 'انتخاب فایل' /tmp/vidu.xml
if grep -Eq 'بارگذاری نشد|آماده نشد|خطای پخش' /tmp/vidu.xml; then exit 1; fi

set -eu
pkg=app.vidu.player.preview035
trap 'adb logcat -d > android-log.txt; adb exec-out screencap -p > android-screen.png' EXIT
adb install -r vidu-android-universal.apk
adb logcat -c
adb shell am start -W -a android.intent.action.MAIN -c android.intent.category.LAUNCHER -n "$pkg/app.vidu.player.MainActivity"
sleep 6
adb shell pidof "$pkg"
adb shell uiautomator dump /sdcard/vidu.xml
adb exec-out cat /sdcard/vidu.xml > /tmp/vidu.xml
grep -q 'انتخاب فایل' /tmp/vidu.xml
if grep -Eq 'بارگذاری نشد|آماده نشد|خطای پخش' /tmp/vidu.xml; then exit 1; fi

adb exec-out screencap -p > android-home.png
if adb logcat -d | grep -Eq 'nativeloader.*lib(vidu_jni|vidu_ffi|mpv)\.so'; then
    echo "Native player initialized before media selection"
    exit 1
fi

# Open a silent, green H.264 sample through a real Android content grant.
adb push scripts/fixtures/vidu-green.mp4 /sdcard/Movies/vidu-green.mp4
adb shell am broadcast -a android.intent.action.MEDIA_SCANNER_SCAN_FILE -d file:///sdcard/Movies/vidu-green.mp4
id=""
for attempt in {1..15}; do
    id=$(adb shell content query --uri content://media/external/video/media --projection _id:_display_name | sed -n 's/.*_id=\([0-9]*\).*vidu-green.mp4.*/\1/p' | head -1)
    if [ -n "$id" ]; then break; fi
    sleep 1
done
test -n "$id"
adb shell am start -W --grant-read-uri-permission -a android.intent.action.VIEW -t video/mp4 \
    -d "content://media/external/video/media/$id" -n "$pkg/app.vidu.player.MainActivity"
check_green_frame() {
    for attempt in {1..15}; do
        sleep 1
        adb shell pidof "$pkg"
        adb exec-out screencap -p > android-frame.png
        if python3 -c 'from PIL import Image; im=Image.open("android-frame.png"); r,g,b=im.convert("RGB").getpixel((im.width//2, im.height//2)); exit(0 if g>150 and r<100 and b<100 else 1)'; then
            return 0
        fi
    done
    return 1
}

check_green_frame || { echo 'No video frame rendered'; exit 1; }
echo 'MediaStore playback produced a green video frame'

# Rotation resizes the surface; playback must survive it with a real frame.
adb shell settings put system accelerometer_rotation 0
adb shell settings put system user_rotation 1
check_green_frame || { echo 'No video frame after rotation'; exit 1; }
echo 'Playback survived rotation'
adb shell settings put system user_rotation 0
adb shell settings put system accelerometer_rotation 1

# A second VIEW intent while running (singleTop/onNewIntent) must restart
# playback on the new file instead of being ignored.
adb shell am start -W --grant-read-uri-permission -a android.intent.action.VIEW -t video/mp4 \
    -d "content://media/external/video/media/$id" -n "$pkg/app.vidu.player.MainActivity"
check_green_frame || { echo 'No video frame after second VIEW intent'; exit 1; }
echo 'Second VIEW intent produced a green video frame'

if adb logcat -d | grep -Eq 'FATAL EXCEPTION|Fatal signal'; then
    echo 'Fatal crash found in logcat'
    exit 1
fi
exit 0

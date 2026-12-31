#!/usr/bin/env bash
# One picture of the side bar per icon style; the style changes with the app open.
set -u
PKG=com.y.om; MAIN=$PKG/me.zhanghai.android.files.filelist.FileListActivity; mkdir -p out; F=0
for p in READ_EXTERNAL_STORAGE WRITE_EXTERNAL_STORAGE; do adb shell pm grant $PKG android.permission.$p 2>/dev/null; done
demo() { adb shell am start -n $MAIN --es SHOW_DEMO_DIALOG "$1" >/dev/null 2>&1; }
adb shell am force-stop $PKG; adb shell am start -W -n $MAIN >/dev/null 2>&1; sleep 5
P=$(adb shell pidof $PKG | tr -d '\r')
for i in 0 1 2 3 4 5; do
    demo ui_style_$i; sleep 3; demo drawer; sleep 3; adb exec-out screencap -p > out/icons_${i}_a.png
    adb shell input swipe 400 1700 400 500 400; sleep 2; adb exec-out screencap -p > out/icons_${i}_b.png
    adb shell input swipe 400 500 400 1900 200; sleep 1; adb shell input keyevent 4; sleep 1
done
H=$(md5sum out/icons_?_a.png | cut -c1-32 | sort -u | wc -l)
[ "$H" = 6 ] && echo "PASS  the side bar looks different in each of the 6 styles" || { echo "FAIL  only $H different side bars"; F=1; }
[ "$P" = "$(adb shell pidof $PKG | tr -d '\r')" ] && echo "PASS  the app was not restarted" || { echo "FAIL  the process changed: $P"; F=1; }
exit $F

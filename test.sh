#!/usr/bin/env bash
set -u
PKG=com.y.om; mkdir -p out; FAILED=0
pass() { echo "PASS  $*"; }; fail() { echo "FAIL  $*"; FAILED=1; }
adb shell settings put global hide_error_dialogs 1
for v in new old; do
    adb uninstall $PKG >/dev/null 2>&1; adb install -r -t apks/$v.apk | tail -1
    for p in READ_EXTERNAL_STORAGE WRITE_EXTERNAL_STORAGE; do adb shell pm grant $PKG android.permission.$p; done
    for i in 1 2 3 4 5 6; do
        adb shell am force-stop $PKG; sleep 1; adb logcat -c
        adb shell "su 0 am start -n $PKG/me.zhanghai.android.files.appmanager.InstalledAppsActivity --es DEMO_COMPONENTS $PKG --ei DEMO_COMPONENTS_TAB 4" >/dev/null 2>&1; sleep 6
        adb exec-out screencap -p > out/${v}_$i.png
        timeout 45 adb shell uiautomator dump /data/local/tmp/ui.xml >/dev/null 2>&1
        F=$(adb shell dumpsys window | grep -m1 mCurrentFocus | tr -d '\r')
        if adb shell cat /data/local/tmp/ui.xml | grep -q 'Grant or revoke'; then pass "$v $i switch shown"; else fail "$v $i no switch, $F"; fi
        adb logcat -d -b crash | grep -E 'FATAL|Process:' | head -4
        adb shell rm -f /data/local/tmp/ui.xml
    done
done
[ $FAILED = 0 ] && echo "ALL PASSED" || { echo "SOME FAILED"; exit 1; }

#!/usr/bin/env bash
set -u
PKG=com.y.om; MAIN=$PKG/me.zhanghai.android.files.filelist.FileListActivity; mkdir -p out; FAILED=0
pass() { echo "PASS  $*"; }; fail() { echo "FAIL  $*"; FAILED=1; }
at() { timeout 45 adb shell "uiautomator dump /data/local/tmp/ui.xml >/dev/null 2>&1; cat /data/local/tmp/ui.xml" | python3 -c '
import re,sys
for n in re.findall(r"<node [^>]*>", sys.stdin.read()):
    if " text=\"%s\"" % sys.argv[1] in n:
        a,b,c,d=map(int,re.search(r"bounds=\"\[(\d+),(\d+)\]\[(\d+),(\d+)\]\"",n).groups()); print((a+c)//2,(b+d)//2); break' "$1"; }
adb install -r -t apks/new.apk | tail -1; for p in READ_EXTERNAL_STORAGE WRITE_EXTERNAL_STORAGE; do adb shell pm grant $PKG android.permission.$p; done
adb shell mkdir -p /sdcard/lv/src; adb shell "echo hello > /sdcard/lv/src/a.txt"
for way in finger keys; do
    adb shell am force-stop $PKG; adb shell am start -W -n $MAIN --es SHOW_DEMO_DIALOG create_archive --es DEMO_FILE /storage/emulated/0/lv/src >/dev/null 2>&1; sleep 7
    P=$(at Normal); [ $way = finger ] || P=$(at Fast); echo "      level at ${P:-?}"; adb shell input tap $P; sleep 2; adb exec-out screencap -p > out/${way}_list.png
    if [ $way = finger ]; then set -- $P; adb shell input tap 145 $(( $2 - 670 )); else for _ in 1 2 3; do adb shell input keyevent 20; done; adb shell input keyevent 66; fi
    sleep 1; adb exec-out screencap -p > out/${way}_chosen.png; P=$(at OK); echo "      OK at ${P:-?}"; adb shell input tap $P; sleep 5; adb exec-out screencap -p > out/${way}_after.png
    adb shell ls -l /sdcard/lv | tr '\n' ' '; echo
    V=$(adb shell "run-as $PKG sh -c 'cat shared_prefs/*.xml'" | grep create_archive_level); echo "      saved: $V"; case "$V" in *value=*) pass "$way: the level is saved" ;; *) fail "$way: not saved" ;; esac
    adb shell rm -f "/sdcard/lv/*.zip"
done
[ $FAILED = 0 ] && echo "ALL PASSED" || { echo "SOME FAILED"; exit 1; }

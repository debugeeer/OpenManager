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
for n in 1 2; do
    adb shell am force-stop $PKG; adb shell am start -W -n $MAIN --es SHOW_DEMO_DIALOG create_archive --es DEMO_FILE /storage/emulated/0/lv/src >/dev/null 2>&1; sleep 7
    P=$(at Normal); [ $n = 1 ] || P=$(at Fast); echo "      level at ${P:-?}"
    if [ $n = 2 ]; then [ -n "$P" ] && pass "the dialog opens with the level chosen before" || fail "the level was forgotten"; break; fi
    adb shell input tap $P; sleep 2; adb shell input tap 145 1202; sleep 1; adb exec-out screencap -p > out/chosen.png; adb shell input tap 954 2186; sleep 5; adb exec-out screencap -p > out/after.png
    adb shell ls /sdcard | tr '\n' ' '; echo
    V=$(adb shell "run-as $PKG sh -c 'cat shared_prefs/*.xml'" | grep create_archive_level); echo "      saved: $V"; case "$V" in *'value="2"'*) pass "Fast is saved" ;; *) fail "not saved" ;; esac
done
[ $FAILED = 0 ] && echo "ALL PASSED" || { echo "SOME FAILED"; exit 1; }

#!/usr/bin/env bash
set -u
PKG=com.y.om; MAIN=$PKG/me.zhanghai.android.files.filelist.FileListActivity; SZ=moe.shizuku.privileged.api
mkdir -p out; FAILED=0
pass() { echo "PASS  $*"; }; fail() { echo "FAIL  $*"; FAILED=1; }
shot() { timeout 30 adb exec-out screencap -p > "out/$1.png"; }
texts() { timeout 60 adb shell "rm -f /data/local/tmp/ui.xml; for i in 1 2 3; do uiautomator dump /data/local/tmp/ui.xml >/dev/null 2>&1; [ -s /data/local/tmp/ui.xml ] && break; done; cat /data/local/tmp/ui.xml" 2>/dev/null | grep -o ' text="[^"]*"' | cut -d'"' -f2 | grep . | tr '\n' '|'; }
adb shell getprop ro.build.version.release; adb shell id
adb shell settings put global hide_error_dialogs 1
D=/storage/emulated/0/Android/data/tv.danmaku.bili
# As root: the shell may not write there through the storage of every version.
R=/data/media/0/Android/data/tv.danmaku.bili
adb root; sleep 3; adb wait-for-device
adb shell "mkdir -p $R/files_om $R/empty_om && echo hi > $R/hello_om.txt && chown -R 10234:1078 $R && chmod -R 2770 $R && chmod 660 $R/hello_om.txt && ls -laZ $R"
adb shell "chcon -R \$(ls -dZ /data/media/0/Android/data | cut -d' ' -f1) $R"
adb unroot; sleep 3; adb wait-for-device; adb shell id | cut -c1-30
echo "      the shell sees: $(adb shell "ls $D 2>&1" | tr '\n' ' ')"
adb shell "ls $D" 2>/dev/null | grep -q hello_om && SHELL_CAN=1 || SHELL_CAN=0
adb install -r apks/shizuku.apk
start_shizuku() { local l; l=$(adb shell pm path $SZ | head -1 | cut -d: -f2 | tr -d '\r'); adb shell "$(dirname "$l")/lib/x86_64/libshizuku.so" 2>&1 | tail -3; sleep 4; adb shell ps -A | grep shizuku_server || fail "Shizuku is not running"; }
setup() {
    adb uninstall $PKG >/dev/null 2>&1; adb shell pkill -f shizuku_server; sleep 1
    adb install -r -t "$1" | tail -1
    for p in READ_EXTERNAL_STORAGE WRITE_EXTERNAL_STORAGE POST_NOTIFICATIONS; do adb shell pm grant $PKG android.permission.$p >/dev/null 2>&1; done
    adb shell appops set $PKG MANAGE_EXTERNAL_STORAGE allow
    adb shell pm grant $PKG moe.shizuku.manager.permission.API_V23
    start_shizuku
}
open() { timeout 60 adb shell am start -W -n $MAIN -a android.intent.action.VIEW --es $PKG.extra.PATH_URI "file://$1" >/dev/null 2>&1; sleep "${2:-9}"; }
look() { # look <name> <folder> <expected text>
    open "$2"; local t; t=$(texts); shot "$1"
    case "$t" in *"$3"*) pass "$1" ;; *) fail "$1: $(echo "$t" | cut -c1-500)" ;; esac
}
tap() { local p; p=$(timeout 60 adb shell "uiautomator dump /data/local/tmp/ui.xml >/dev/null 2>&1; cat /data/local/tmp/ui.xml" | python3 -c '
import re,sys
for n in re.findall(r"<node [^>]*>", sys.stdin.read()):
    if re.search(r" text=\"(?:%s)\"" % sys.argv[1], n, re.I):
        a,b,c,d=map(int,re.search(r"bounds=\"\[(\d+),(\d+)\]\[(\d+),(\d+)\]\"",n).groups()); print((a+c)//2,(b+d)//2); break
' "$1"); [ -n "$p" ] && adb shell input tap $p && sleep 2; }
adb logcat -c
for v in old new; do
    echo "=== $v ==="; setup apks/$v.apk; F=$FAILED
    adb shell am start -W -n $MAIN >/dev/null 2>&1; sleep 8
    W=hello_om.txt; [ $SHELL_CAN = 1 ] || W="Permission denied"
    look ${v}_app_folder $D "$W"
    adb shell am start -W -n $MAIN --es SHOW_DEMO_DIALOG shizuku_diag >/dev/null 2>&1; sleep 5; tap "Turn on"; sleep 4
    adb shell input keyevent BACK; adb shell am start -W -n $MAIN --es SHOW_DEMO_DIALOG shizuku_diag >/dev/null 2>&1; sleep 6; shot ${v}_diag; T=$(texts); echo "      diag: $(echo "$T" | cut -c1-1100)"
    if [ $SHELL_CAN = 1 ] && [ $v = new ]; then case "$T" in *"reads files through Shizuku"*) pass "diagnosis reads files" ;; *) fail "diagnosis" ;; esac; fi
    adb shell input keyevent BACK
    # The phone kills the process that reads the files, and Shizuku itself goes on.
    open /storage/emulated/0/Download 4; adb shell pkill -9 -f [c]om.y.om:shizuku; sleep 1; look ${v}_service_killed $D "$W"
    # A slow phone: it takes 20 s to start.
    adb shell am force-stop $PKG; adb shell am start -W -n $MAIN >/dev/null 2>&1; sleep 6; adb shell pkill -9 -f [c]om.y.om:shizuku; sleep 1
    timeout 60 adb shell am start -W -n $MAIN -a android.intent.action.VIEW --es $PKG.extra.PATH_URI "file://$D" >/dev/null 2>&1 &
    P=; for _ in $(seq 1 200); do P=$(adb shell pgrep -f [c]om.y.om:shizuku | head -1 | tr -d '\r'); [ -n "$P" ] && break; done; adb shell kill -STOP $P; echo "      stopped ${P:-nothing}"; sleep 20; adb shell kill -CONT $P; sleep 8
    T=$(texts); shot ${v}_slow_start; case "$T" in *"$W"*) pass "${v}_slow_start" ;; *) fail "${v}_slow_start: $(echo "$T" | cut -c1-300)" ;; esac
    # It never manages to start.
    adb shell am force-stop $PKG; adb shell am start -W -n $MAIN >/dev/null 2>&1; sleep 6
    # Shizuku starts it with the APK of the app: without reading it, it can't.
    A=$(adb shell pm path $PKG | head -1 | cut -d: -f2 | tr -d '\r'); adb shell su 0 chmod 600 "$A"; adb shell "head -c1 $A >/dev/null 2>&1" && echo "      the APK can still be read"
    adb shell pkill -9 -f [c]om.y.om:shizuku; sleep 1; open $D 45; T=$(texts); shot ${v}_never_starts; echo "      never starts: $(echo "$T" | cut -c1-420)"
    case "$T" in *"No files"*) fail "${v}_never_starts looks empty" ;; *Error*|*denied*|*Shizuku*) pass "${v}_never_starts says why" ;; *) fail "${v}_never_starts" ;; esac
    [ $v = old ] && FAILED=$F
done
adb logcat -d | grep -E 'FATAL|AndroidRuntime|Shizuku|OMAndroidData|RemoteFileSystem' | tail -60 > out/log.txt; grep -A12 "FATAL EXCEPTION" out/log.txt | head -40
adb logcat -d > out/full.txt
grep -q "Process: $PKG" out/full.txt && fail "the app crashed"
[ $FAILED = 0 ] && echo "ALL PASSED" || { echo "SOME FAILED"; exit 1; }

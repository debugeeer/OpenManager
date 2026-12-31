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
adb shell "mkdir -p $D/files_om $D/empty_om && echo hi > $D/hello_om.txt && ls -la $D"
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
adb logcat -c
for v in old new; do
    echo "=== $v ==="; setup apks/$v.apk; F=$FAILED
    adb shell am start -W -n $MAIN >/dev/null 2>&1; sleep 10; shot ${v}_start
    look ${v}_app_folder $D hello_om.txt
    look ${v}_all /storage/emulated/0/Android/data tv.danmaku.bili
    look ${v}_empty $D/empty_om empty_om
    adb shell am start -W -n $MAIN --es SHOW_DEMO_DIALOG shizuku_diag >/dev/null 2>&1; sleep 7; shot ${v}_diag; T=$(texts); echo "      diag: $(echo "$T" | cut -c1-900)"
    if [ $v = old ]; then FAILED=$F; else case "$T" in *"reads files through Shizuku"*) pass "diagnosis reads files" ;; *) fail "diagnosis" ;; esac; fi
done
echo "=== The file service does not start ==="
# Without the server no folder may look empty: the app has to say something.
adb shell pkill -f shizuku_server; adb shell am force-stop $PKG; sleep 1
open $D 12; shot new_no_server; echo "      no server: $(texts | cut -c1-500)"
adb logcat -d | grep -E 'FATAL|AndroidRuntime|Shizuku|OMAndroidData|RemoteFileSystem' | tail -60 > out/log.txt; grep -A12 "FATAL EXCEPTION" out/log.txt | head -40
adb logcat -d > out/full.txt
grep -q "Process: $PKG" out/full.txt && fail "the app crashed"
[ $FAILED = 0 ] && echo "ALL PASSED" || { echo "SOME FAILED"; exit 1; }

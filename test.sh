#!/usr/bin/env bash
# #63: real apps, opened as they are and cloned.
set -u; . ./lib.sh; adb() { timeout 120 "$(which adb)" "$@"; }
adb root >/dev/null; adb wait-for-device; sleep 3; adb install -r -t apks/app-debug.apk >/dev/null || fail install; adb shell settings put global hide_error_dialogs 1; grants
adb shell mkdir -p /sdcard/c; adb shell settings put global package_verifier_enable 0
# run <package> <label>: opens it and says how it went
run() { adb logcat -c; adb shell monkey -p $1 -c android.intent.category.LAUNCHER 1 >/dev/null 2>&1; sleep 12; n=$(adb shell pidof $1 | tr -d '\r'); adb logcat -d > out/$2.txt; w=$(grep -A14 -E "FATAL EXCEPTION|Fatal signal" out/$2.txt | grep -A13 -m1 -E "Process: $1|FATAL|Fatal signal" | grep -E "Caused by|Exception|Error|signal|Process" | cut -c30-260 | tail -4 | tr '\n' ' '); shot $2; r="$([ -n "$n" ] && echo alive || echo DEAD) $w"; }
for f in real/*.apk; do p=$(basename $f .apk); echo "=== $p"; o=$(adb install -r -g $f 2>&1 | tail -1); run $p $p-original; echo "      original: $r ($o)"; adb shell am force-stop $p
    adb push $f /sdcard/c/$p.apk >/dev/null; adb shell am start -W -n $MAIN --es SHOW_DEMO_DIALOG apk_clone --es DEMO_FILE /sdcard/c/$p.apk >/dev/null 2>&1
    for _ in $(seq 1 20); do t=$(texts); case "$t" in *"$p.clone"*) break ;; *responding*) quiet ;; esac; sleep 2; done; [ "$p" = "$(basename $(ls real/*.apk | head -1) .apk)" ] && shot dialog; button OK || echo "      no dialog: $(echo "$t" | cut -c1-200)"
    for _ in $(seq 1 60); do adb shell ls -l /sdcard/c/${p}_clone.apk 2>/dev/null | grep -q . && ! adb shell ls /sdcard/c | grep -q unsigned && sleep 3 && break; sleep 2; done
    adb pull /sdcard/c/${p}_clone.apk out/c.apk >/dev/null 2>&1; o=$(adb install -r -g out/c.apk 2>&1 | tail -1); rm -f out/c.apk
    case "$o" in Success*) run $p.clone $p-clone; echo "      clone: $r"; case "$r" in alive*FATAL*|alive*Process*|DEAD*) fail "$p crashes: $r" ;; *) pass "$p works" ;; esac ;; *) fail "$p is not installed: $o" ;; esac
    adb uninstall $p.clone >/dev/null 2>&1; adb uninstall $p >/dev/null 2>&1; adb shell rm -f /sdcard/c/*; adb shell am force-stop $PKG
done
end

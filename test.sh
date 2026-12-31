#!/usr/bin/env bash
set -u
F=0
echo "== 3.8.37 with the fix"; bash archive-android-data-e2e.sh apks/new.apk apks/shizuku.apk out/new || F=1
echo "== 3.8.36 (expected to fail)"; adb uninstall com.y.om >/dev/null; bash archive-android-data-e2e.sh apks/old.apk apks/shizuku.apk out/old | sed 's/^FAIL/old FAIL/; s/^PASS/old PASS/'
[ $F = 0 ] && echo "ALL PASSED" || { echo "SOME FAILED"; exit 1; }

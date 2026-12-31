#!/usr/bin/env bash
set -u
PKG=com.y.om; MAIN=$PKG/me.zhanghai.android.files.filelist.FileListActivity; mkdir -p out; FAILED=0
pass() { echo "PASS  $*"; }; fail() { echo "FAIL  $*"; FAILED=1; }
texts() { timeout 60 adb shell "rm -f /data/local/tmp/ui.xml; for i in 1 2 3; do uiautomator dump /data/local/tmp/ui.xml >/dev/null 2>&1; [ -s /data/local/tmp/ui.xml ] && break; done; cat /data/local/tmp/ui.xml" 2>/dev/null | grep -o ' text="[^"]*"' | cut -d'"' -f2 | grep . | tr '\n' '|'; }
adb shell settings put global hide_error_dialogs 1
for v in old new; do
    echo "=== $v ==="; F=$FAILED; adb uninstall $PKG >/dev/null 2>&1; adb install -r -t apks/$v.apk | tail -1
    for p in READ_EXTERNAL_STORAGE WRITE_EXTERNAL_STORAGE POST_NOTIFICATIONS; do adb shell pm grant $PKG android.permission.$p >/dev/null 2>&1; done
    adb shell appops set $PKG MANAGE_EXTERNAL_STORAGE allow
    adb shell rm -rf /sdcard/om_n_$v; adb shell mkdir -p /sdcard/om_n_$v; adb push in/. /sdcard/om_n_$v/ >/dev/null; adb shell ls /sdcard/om_n_$v | tr "\n" " "; echo; adb shell am start -W -n $MAIN >/dev/null 2>&1; sleep 8
    for a in gbk.zip gbk.tar utf8.zip ru.zip; do
        case $a in ru.zip) W1='Документы и письма.txt'; W2='Инструкция по установке.txt' ;; *) W1='中文文件夹/说明文档.txt'; W2='安装方法.txt' ;; esac
        O=/storage/emulated/0/om_n_$v/x_${a/./_}; adb shell mkdir -p $O
        adb shell am start -W -n $MAIN --es DEMO_EXTRACT /storage/emulated/0/om_n_$v/$a --es DEMO_EXTRACT_TO $O >/dev/null 2>&1; sleep 7
        L=$(adb shell find $O -type f); if echo "$L" | grep -qF "$W1" && echo "$L" | grep -qF "$W2"; then pass "$v extract $a"; else fail "$v extract $a: $(echo $L)"; fi
        [ "$(adb shell "find $O -type f -exec cat {} +" | wc -c)" -ge 6 ] || fail "$v contents of $a"
        U="archive:/file:///storage/emulated/0/om_n_$v/$a?/"
        timeout 60 adb shell am start -W -n $MAIN -a android.intent.action.VIEW --es $PKG.extra.PATH_URI "'$U'" >/dev/null 2>&1; sleep 6
        T=$(texts); adb exec-out screencap -p > out/${v}_${a/./_}.png
        case "$T" in *"$W2"*) pass "$v list $a" ;; *) fail "$v list $a: $(echo "$T" | cut -c1-260)" ;; esac
    done
    [ $v = old ] && FAILED=$F
done
adb logcat -d > out/full.txt; grep -q "Process: $PKG" out/full.txt && { fail crash; grep -A15 'FATAL EXC' out/full.txt | head -30; }
[ $FAILED = 0 ] && echo "ALL PASSED" || { echo "SOME FAILED"; exit 1; }

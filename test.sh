#!/usr/bin/env bash
# Encrypted 7z, similar pictures and properties of several folders.
set -u
PKG=com.y.om; MAIN=$PKG/me.zhanghai.android.files.filelist.FileListActivity
mkdir -p out; FAILED=0
pass() { echo "PASS  $*"; }; fail() { echo "FAIL  $*"; FAILED=1; }
shot() { adb exec-out screencap -p > "out/$1.png"; }
ui() { adb shell uiautomator dump /data/local/tmp/ui.xml >/dev/null 2>&1; adb shell cat /data/local/tmp/ui.xml 2>/dev/null; }
texts() { ui | python3 -c 'import re,sys,html; print(" | ".join(html.unescape(t) for t in re.findall(r" text=\"([^\"]+)\"",sys.stdin.read()))[:700])'; }
tap() { local p; p=$(ui | python3 -c '
import re,sys
for n in re.findall(r"<node [^>]*>", sys.stdin.read()):
    if re.search(r" text=\"(?:%s)\"" % sys.argv[1], n):
        a,b,c,d=map(int,re.search(r"bounds=\"\[(\d+),(\d+)\]\[(\d+),(\d+)\]\"",n).groups()); print((a+c)//2,(b+d)//2); break
' "$1"); [ -n "$p" ] && adb shell input tap $p; }
# The launcher of a slow emulator hangs and its dialog covers the app: closed, as a person would.
quiet() { for _ in 1 2 3; do case "$(texts)" in *responding*) tap "Close app"; sleep 2 ;; *) return 0 ;; esac; done; }
retry() { for _ in 1 2 3 4 5 6; do tap "$1" && return; quiet; sleep 2; done; return 1; }
front() { adb shell dumpsys activity activities | grep -m1 -E 'mResumedActivity|topResumedActivity|ResumedActivity|mFocusedActivity' | grep -oE '[a-z.]+/[A-Za-z.]+' | head -1; }
byid() { ui | python3 -c '
import re,sys
for n in re.findall(r"<node [^>]*>", sys.stdin.read()):
    if re.search(r"resource-id=\"[^\"]*:id/%s\"" % sys.argv[1], n):
        a,b,c,d=map(int,re.search(r"bounds=\"\[(\d+),(\d+)\]\[(\d+),(\d+)\]\"",n).groups()); print((a+c)//2,(b+d)//2); break
' "$1"; }
has() { local t; for _ in 1 2 3 4; do t=$(texts); case "$t" in *"$2"*) pass "$1"; return 0 ;; esac; quiet; sleep 2; done; shot "no-$3"; fail "$1: «$2» is not in: $t"; return 1; }
open() { adb shell am force-stop $PKG; adb shell am start -W -n $MAIN -a android.intent.action.VIEW --es $PKG.extra.PATH_URI "file:///storage/emulated/0/om42$1" >/dev/null 2>&1; sleep 6; quiet; }
type_password() { local p; p=$(byid passwordEdit); [ -n "$p" ] || { fail "no password field: $(texts)"; return 1; }; adb shell input tap $p; adb shell input keyevent 123; for _ in 1 2 3 4 5 6; do adb shell input keyevent 67; done; adb shell input text "$1"; sleep 1; tap OK; sleep 4; }
adb shell settings put global hide_error_dialogs 1
adb install -r -t new/*.apk >/dev/null || { fail install; exit 1; }
for p in READ_EXTERNAL_STORAGE WRITE_EXTERNAL_STORAGE POST_NOTIFICATIONS; do adb shell pm grant $PKG android.permission.$p >/dev/null 2>&1; done
adb shell appops set $PKG MANAGE_EXTERNAL_STORAGE allow >/dev/null 2>&1
adb push files /sdcard/om42 >/dev/null
adb shell am start -W -n $MAIN >/dev/null 2>&1; sleep 7
adb logcat -c

open ""; shot 1-folder
retry 'oculto\.7z'; sleep 4; shot 2-asks
has "names encrypted: it asks for the password on its own" "password-protected" asks && {
    type_password mal; shot 3-wrong; has "a wrong one is said to be wrong" "Incorrect password" wrong
    type_password clave; shot 4-list; has "its files are listed" "龙.txt" list
    retry docs; sleep 3; has "its folders too" "nota.txt" docs; retry 'nota\.txt'; sleep 7; shot 5-open
    has "a file of it opens" "texto secreto 42" open
}
open ""; retry 'visible\.7z'; sleep 4; retry docs; sleep 3; retry 'nota\.txt'; sleep 5; shot 6-visible-asks
has "names visible: opening a file asks for the password" "password-protected" visible && { type_password mal; sleep 1; has "and says that a wrong one is" "Incorrect password" visible-wrong; type_password clave; sleep 4; shot 7-visible-open; has "and then it opens" "texto secreto 42" visible-open; }

open ""; p=$(ui | python3 -c '
import re,sys
for n in re.findall(r"<node [^>]*>", sys.stdin.read()):
    if "text=\"oculto.7z\"" in n:
        a,b,c,d=map(int,re.search(r"bounds=\"\[(\d+),(\d+)\]\[(\d+),(\d+)\]\"",n).groups()); print((a+c)//2,(b+d)//2); break')
adb shell input swipe $p $p 1200; sleep 3; shot 8-menu; echo "      menu: $(texts)"
retry Tools; sleep 3; shot 8b-tools; echo "      tools: $(texts)"
retry 'Extract.*|EXTRACT.*'; sleep 4; shot 9-extract; echo "      extract: $(texts)"
[ -n "$(byid passwordEdit)" ] || { tap 'OK|EXTRACT|Extract'; sleep 5; }
shot 10-extract-password; type_password clave; sleep 8; shot 11-extracted
adb shell find /sdcard/om42 -name grande.bin | tee out/found.txt
f=$(head -1 out/found.txt | tr -d '\r'); [ -n "$f" ] && [ "$(adb shell md5sum "$f" | cut -d' ' -f1)" = "$(md5sum in/docs/grande.bin | cut -d' ' -f1)" ] && pass "extracted whole, with one question" || fail "not extracted: $(texts)"

center() { ui | python3 -c '
import re,sys
for n in re.findall(r"<node [^>]*>", sys.stdin.read()):
    if "text=\"%s\"" % sys.argv[1] in n:
        a,b,c,d=map(int,re.search(r"bounds=\"\[(\d+),(\d+)\]\[(\d+),(\d+)\]\"",n).groups()); print((a+c)//2,(b+d)//2); break' "$1"; }
hold() { local q; q=$(center "$1"); [ -n "$q" ] && adb shell input swipe $q $q 1200 || fail "«$1» is not there to hold: $(texts)"; sleep 2; }
tools() { open /fold; hold suelto.txt; retry Tools; sleep 3; }
tools; t0=$(texts); echo "      tools: $t0"; shot 20-tools
G="Merge files"; case "$t0" in *"$G"*) ;; *) G=$(echo "$t0" | awk -F' \\| ' '{print $3}') ;; esac
hold "$G"; hold "Copy path"; shot 21-hidden; t1=$(texts)
case "$t1" in *"$G"*|*"Copy path"*) fail "still listed: $t1" ;; *) pass "a grey tool ($G) and a usable one are hidden by holding them" ;; esac
tools; t2=$(texts); case "$t2" in *"$G"*|*"Copy path"*) fail "back after a restart: $t2" ;; *) pass "still hidden after a restart" ;; esac
hold Tools; shot 22-restore; has "the title asks before restoring" "Show these tools again?" restore
tap 'Restore|RESTORE'; sleep 3; shot 23-restored; [ "$(texts)" = "$t0" ] && pass "all of them are back" || fail "not as before: $(texts)"

open /fold; adb shell am start -n $MAIN --es SHOW_DEMO_DIALOG selection_bar >/dev/null 2>&1; sleep 3
p=$(ui | python3 -c '
import re,sys
for n in re.findall(r"<node [^>]*>", sys.stdin.read()):
    if "text=\"uno\"" in n:
        a,b,c,d=map(int,re.search(r"bounds=\"\[(\d+),(\d+)\]\[(\d+),(\d+)\]\"",n).groups()); print((a+c)//2,(b+d)//2); break')
adb shell input swipe $p $p 1200; sleep 3; shot 12-menu-several; retry Properties; sleep 4; shot 13-properties
has "properties of 2 folders and a file" "Folders: 3 · Files: 4" properties; echo "      $(texts)"

open /media; adb shell am start -n $MAIN --es SHOW_DEMO_DIALOG duplicate_finder >/dev/null 2>&1; sleep 3; shot 14-finder
adb shell input tap $(byid btnStartScan); sleep 5; shot 15-same; has "identical files: the copy is found" "otra_igual.jpg" same
adb shell input tap $(byid ivPreview); sleep 5; shot 16-preview; front | grep -q ImageViewer && pass "the picture opens in the viewer" || fail "no viewer: $(front)"
open /media; adb shell am start -n $MAIN --es SHOW_DEMO_DIALOG duplicate_finder >/dev/null 2>&1; sleep 3
retry 'Similar photos.*'; sleep 1; adb shell input tap $(byid btnStartScan); sleep 25; shot 17-similar; echo "      $(texts)"
adb logcat -d -s OMSimilar | tail -2 | tee out/similar.txt
grep -q "images=8 videos=3 .*groups=3 " out/similar.txt && pass "similar: a beach of 3, a picture twice, a video of 2; not the black ones" || fail "other groups"
has "nothing is ticked" "Nothing is ticked" ticked
adb shell input swipe 500 1500 500 700; sleep 3; shot 18-similar-more; echo "      $(texts)"
adb logcat -d > out/log.txt; grep -aE "FATAL EXCEPTION|Fatal signal" -A6 out/log.txt | head -30
grep -aqE "FATAL EXCEPTION|Fatal signal" out/log.txt && fail "a crash" || pass "no crash"
[ $FAILED = 0 ] && echo "RESULT: ALL PASSED" || { echo "RESULT: FAILED"; exit 1; }

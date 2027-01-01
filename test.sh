#!/usr/bin/env bash
# Two bars when copying folders, and what a move says at the end.
set -u; . ./lib.sh; adb() { timeout 60 "$(which adb)" "$@"; }
log() { adb logcat -d -s OMFileJob | grep "$1" | tail -1 | sed 's/.*OMFileJob: //' | tr -d '\r'; }
job() { adb logcat -c; adb shell am start -n $MAIN --es DEMO_COPY_FROM "file:///storage/emulated/0/j/$1" --es DEMO_COPY_TO "file:///storage/emulated/0/j/$2" --ez DEMO_COPY_MOVES ${3:-false} >/dev/null 2>&1; }
end_() { for _ in $(seq 1 60); do d=$(log Finished); [ -n "$d" ] && return 0; sleep 1; done; d=none; return 1; }
adb root >/dev/null; adb wait-for-device; sleep 3; adb install -r -t apks/app-debug.apk >/dev/null || fail install; adb shell settings put global hide_error_dialogs 1; grants
adb shell 'mkdir -p /sdcard/j/fotos/sub /sdcard/j/dst /sdcard/j/mv /sdcard/j/mv2; cd /sdcard/j; for i in 1 2 3 4; do dd if=/dev/urandom of=fotos/video_$i.mp4 bs=1048576 count=300; done; i=0; while [ $i -lt 200 ]; do echo $i > fotos/sub/$i.txt; i=$((i+1)); done; echo a > uno.txt; mkdir vacia' >/dev/null 2>&1
adb shell am start -W -n $MAIN >/dev/null 2>&1; sleep 6; quiet
job fotos dst; for _ in $(seq 1 40); do [ -n "$(log 'Dialog shown')" ] && break; sleep 0.3; done; shot 1-copy; sleep 0.8; shot 2-copy; end_; sleep 0.5; shot 3-toast
echo "      copy: $d"; case "$d" in *"failed=false"*"Copying 206 files to"*|*"failed=false"*"Copying 20"*) pass "the copy says what it copied" ;; *) fail "copy: $d" ;; esac
sums() { adb shell "cd $1 && find . -type f -exec md5sum {} +" | tr -d '\r' | sort -k2; }
sums /sdcard/j/fotos > a.txt; sums /sdcard/j/dst/fotos > b.txt; echo "      files: $(wc -l < a.txt) $(wc -l < b.txt), blocks: $(adb shell 'du -s /sdcard/j/fotos /sdcard/j/dst/fotos' | tr '\n\r\t' '   ')"
[ "$(wc -l < a.txt)" = 204 ] && cmp a.txt b.txt && pass "each file is equal" || { fail "not equal"; diff a.txt b.txt | head -5; }
job dst/fotos mv true; end_; sleep 0.4; shot 4-moved; echo "      move: $d"; case "$d" in *"failed=false"*"Moving “fotos” to “mv”"*) pass "a moved folder is said by its name" ;; *) fail "move: $d" ;; esac
adb shell ls /sdcard/j/mv/fotos | grep -q video_4 && ! adb shell ls /sdcard/j/dst | grep -q fotos && pass "it was moved" || fail "not moved"
job vacia mv true; end_; echo "      empty: $d"; case "$d" in *"Moving “vacia” to “mv”"*) pass "an empty one too" ;; *) fail "empty: $d" ;; esac
job uno.txt dst; end_; echo "      one: $d"; case "$d" in *"failed=false"*"Copying “uno.txt” to “dst”"*) pass "one file" ;; *) fail "one: $d" ;; esac
# A single big one has one bar, as before.
sleep 2; quiet; job mv/fotos/video_1.mp4 dst; for _ in $(seq 1 30); do [ -n "$(log 'Dialog shown')" ] && break; sleep 0.2; done; shot 5-single; end_; echo "      single: $d"
# Two storages: it is copied and then deleted.
adb shell 'mkdir -p /data/local/tmp/x' ; job fotos mv2 true; end_; echo "      again: $d"
end

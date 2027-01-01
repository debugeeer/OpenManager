#!/usr/bin/env bash
# #67: the key that is used to sign, brought in once; and the automatic one, always the same.
set -u; . ./lib.sh; adb() { timeout 60 "$(which adb)" "$@"; }
SIGNER=$(ls $ANDROID_HOME/build-tools/*/apksigner | tail -1); A=com.beemdevelopment.aegis
OLD=c4af34624ea7c158282049faeedc1777ff60a655bda6413f166f737dfef3e54f; NEW=c25ff396f82fa7a67a3c8677ef64185929a40552fbd1a2f4190d612d5329c9c3
[ "$(keytool -list -keystore old.jks -storepass almacen1 -alias mia 2>/dev/null | tail -1 | grep -oE '[0-9A-F:]{95}' | tr -d : | tr A-F a-f)" = $OLD ] || echo "      (the certificate of old.jks is another)"
# clone <label>: clones with the dialog and leaves the certificate in $c
clone() { adb shell rm -f /sdcard/k/a_clone.apk; adb shell am start -W -n $MAIN --es SHOW_DEMO_DIALOG apk_clone --es DEMO_FILE /sdcard/k/a.apk >/dev/null 2>&1; wait_t "$A.clone"; for _ in 1 2 3; do adb shell input swipe 540 1500 540 700 300; done; sleep 1; shot clone-$1; s=$(texts | tr '|' '\n' | grep '^Signature: '); button OK
    for _ in $(seq 1 40); do adb shell "ls /sdcard/k" | grep -q '^a_clone.apk' && ! adb shell ls /sdcard/k | grep -q unsigned && sleep 2 && break; sleep 2; done
    adb pull /sdcard/k/a_clone.apk out/c.apk >/dev/null 2>&1; c=$($SIGNER verify --print-certs out/c.apk 2>/dev/null | grep -m1 'SHA-256' | grep -oE '[0-9a-f]{64}'); rm -f out/c.apk; echo "      $1: $s, certificate ${c:-none}"; }
wait_t() { for _ in $(seq 1 15); do t=$(texts); case "$t" in *"$1"*) return 0 ;; *responding*) quiet ;; esac; sleep 1; done; return 1; }
type_() { adb shell input tap $1; sleep 1; adb shell input text "$2"; sleep 1; }
edits() { ui | python3 -I -c '
import re,sys
for n in re.findall(r"<node [^>]*>",sys.stdin.read()):
    if "EditText" in n: a,b,c,d=map(int,re.search(r"bounds=\"\[(\d+),(\d+)\]\[(\d+),(\d+)\]\"",n).groups()); print((a+c)//2-60,(b+d)//2)'; }
# bring <file> <store password> <key password>
bring() { view file:///storage/emulated/0/k; sleep 3; quiet; tap text $1; wait_t "password" || fail "no dialog for $1: $(echo "$t" | cut -c1-300)"; type_ "$(edits | sed -n 1p)" $2; [ -n "$3" ] && type_ "$(edits | sed -n 2p)" $3; shot $1-$2; button "Import and use" || tap text "Import and use"; sleep 2; }
adb root >/dev/null; adb wait-for-device; sleep 3; timeout 300 $(which adb) install -r -t apks/app-debug.apk >/dev/null || { fail install; end; exit 1; }; adb shell settings put global hide_error_dialogs 1; grants
curl -sfL -o a.apk https://f-droid.org/repo/${A}_82.apk; adb shell mkdir -p /sdcard/k; adb push a.apk /sdcard/k/ >/dev/null; adb push old.jks /sdcard/k/ >/dev/null; adb push new.jks /sdcard/k/ >/dev/null
adb shell am start -W -n $MAIN >/dev/null 2>&1; sleep 6; quiet
clone automatic; a1=$c; adb shell am force-stop $PKG; clone automatic-again; [ -n "$a1" ] && [ "$a1" = "$c" ] && pass "the automatic key is the same after starting again" || fail "automatic: $a1 and $c"
adb logcat -c; bring old.jks nolaes ""; wait_t "Wrong password" && pass "a wrong password is said" || fail "no error: $(echo "$t" | cut -c1-300)"; adb shell input keyevent 4; adb shell input keyevent 4; sleep 1
bring old.jks almacen1 llave12; adb logcat -d -s OMSignKeys | grep -q "Imported old (mia) RSA" && pass "a .jks of the old format is brought in" || { fail "old.jks: $(adb logcat -d -s OMSignKeys | tail -2)"; shot no-old; }
adb shell am force-stop $PKG; clone own; [ "$c" = $OLD ] && pass "the clone has the key that was brought in" || fail "own: $c"
bring new.jks almacen1 ""; wait_t otra && tap text otra; sleep 2; adb logcat -d -s OMSignKeys | grep -q "Imported new (otra) EC" && pass "one of the two keys of a new keystore" || { fail "new.jks: $(adb logcat -d -s OMSignKeys | tail -2)"; shot no-new; }
clone ec; [ "$c" = $NEW ] && pass "and it is used" || fail "ec: $c"
tap text "zz"; adb shell am start -W -n $MAIN --es SHOW_DEMO_DIALOG apk_clone --es DEMO_FILE /sdcard/k/a.apk >/dev/null 2>&1; wait_t "$A.clone"; for _ in 1 2 3; do adb shell input swipe 540 1500 540 700 300; done; sleep 1; tap text "Signature: new (otra)"; wait_t "old (mia)"; shot manager; tap text Automatic; button OK; sleep 1; texts | grep -q "Signature: Automatic" && pass "back to the automatic one" || fail "not automatic: $(texts | cut -c1-300)"
adb shell input keyevent 4; adb shell input keyevent 4; clone automatic-at-last; [ "$c" = "$a1" ] && pass "it is still the same one" || fail "another: $c"
end

#!/usr/bin/env bash
# APKs installed with Dhizuku (Settings > Install APKs with), from the screen, on an emulator without
# accounts: a device owner can't be set with them. Needs the build tools of ANDROID_HOME, zip and
# python3, and an emulator that can be thrown away: the device owner can't be removed later.
#   bash tools/dhizuku-e2e.sh <debug APK of OpenManager> [output folder] [APK of Dhizuku]
set -u
APK=${1:?the debug APK of OpenManager}; OUT=${2:-dhizuku-e2e}; DHIZUKU_APK=${3:-}
DHIZUKU_URL=https://github.com/iamr0s/Dhizuku/releases/download/v2.14.0/Dhizuku_v2.14.0.apk
DHIZUKU_SHA256=d7623354bc73b27ec59c0d4ec9eee11719789beee3bb37a83ba9d46876b37ded
PKG=com.y.om; MAIN=$PKG/me.zhanghai.android.files.filelist.FileListActivity
SETTINGS=$PKG/me.zhanghai.android.files.settings.SettingsActivity
DZ=com.rosan.dhizuku; PROBE=com.om.dhizukuprobe; D=/storage/emulated/0/om_dhizuku
W=$(mktemp -d); trap 'rm -rf "$W"' EXIT; mkdir -p "$OUT"; FAILED=0
log() { echo "$*" | tee -a "$OUT/dhizuku.txt"; }
pass() { log "PASS  $*"; }; fail() { log "FAIL  $*"; FAILED=1; }
stop() { fail "$*"; log "SOME FAILED"; exit 1; }
shot() { timeout 30 adb exec-out screencap -p > "$OUT/$1.png"; }
ui() { timeout 60 adb shell "rm -f /data/local/tmp/ui.xml; for i in 1 2 3; do uiautomator dump /data/local/tmp/ui.xml >/dev/null 2>&1; [ -s /data/local/tmp/ui.xml ] && break; done; cat /data/local/tmp/ui.xml" 2>/dev/null; }
texts() { ui | python3 -c '
import html, re, sys
print("|".join(html.unescape(t) for t in re.findall(r" text=\"([^\"]+)\"", sys.stdin.read())))'; }
# tap <regex of the whole text>: waits for it for up to 20 s.
tap() {
    local p
    for _ in $(seq 1 10); do
        p=$(ui | python3 -c '
import html, re, sys
for n in re.findall(r"<node [^>]*>", sys.stdin.read()):
    t = html.unescape(re.search(r" text=\"([^\"]*)\"", n).group(1))
    if re.fullmatch(sys.argv[1], t, re.I):
        a, b, c, d = map(int, re.search(r"bounds=\"\[(\d+),(\d+)\]\[(\d+),(\d+)\]\"", n).groups())
        print((a + c) // 2, (b + d) // 2); break
' "$1")
        [ -n "$p" ] && { adb shell input tap $p; return 0; }
        sleep 1
    done
    log "      no \"$1\" on the screen: $(texts | cut -c1-400)"; return 1
}
# waits <regex> [seconds]: until it is on the screen.
waits() {
    local end=$((SECONDS + ${2:-20}))
    while [ $SECONDS -lt $end ]; do T=$(texts); echo "$T" | grep -qiE "$1" && return 0; sleep 1; done
    return 1
}
# The installer of the system, each time that it was opened, whoever asked for it.
dialogs() { adb logcat -d 2>/dev/null | grep -E 'START u[0-9]+ ' | grep -ciE 'packageinstaller|CONFIRM_INSTALL|action\.INSTALL_PACKAGE'; }
crashes() { adb logcat -d 2>/dev/null | grep -c "Process: $PKG"; }
version() { adb shell dumpsys package $PROBE | grep -m1 -o 'versionCode=[0-9]*' | cut -d= -f2; }
installer() { adb shell pm list packages -i $PROBE | tr -d '\r' | grep -o 'installer=.*' | cut -d= -f2; }

# --- The APKs to install: without code, and signed here ---
SDK=${ANDROID_HOME:-${ANDROID_SDK_ROOT:-}}
BT=$(ls -d "$SDK"/build-tools/* 2>/dev/null | sort -V | tail -1); JAR=$(ls -d "$SDK"/platforms/android-*/android.jar 2>/dev/null | sort -V | tail -1)
[ -x "$BT/aapt2" ] && [ -f "$JAR" ] || stop "no build tools or platform in ANDROID_HOME"
for k in one other; do
    keytool -genkeypair -keystore "$W/$k.jks" -storepass android -keypass android -alias k -keyalg RSA \
        -keysize 2048 -dname "CN=$k" -validity 1000 >/dev/null 2>&1 || stop "keytool"
done
make_apk() { # make_apk <file> <version code> <key> [split]
    local split=""; [ -n "${4:-}" ] && split="split=\"$4\""
    cat > "$W/AndroidManifest.xml" <<X
<manifest xmlns:android="http://schemas.android.com/apk/res/android" package="$PROBE" $split
    android:versionCode="$2" android:versionName="$2.0">
    <uses-sdk android:minSdkVersion="23" android:targetSdkVersion="34" />
    <application android:label="Dhizuku probe" android:hasCode="false" />
</manifest>
X
    "$BT/aapt2" link -o "$W/unsigned.apk" --manifest "$W/AndroidManifest.xml" -I "$JAR" \
        && "$BT/zipalign" -f 4 "$W/unsigned.apk" "$W/aligned.apk" \
        && "$BT/apksigner" sign --ks "$W/$3.jks" --ks-pass pass:android --out "$1" "$W/aligned.apk" \
        || stop "can't build $(basename "$1")"
}
mkdir "$W/in" "$W/bundle"
make_apk "$W/in/probe1.apk" 1 one; make_apk "$W/in/probe2.apk" 2 one; make_apk "$W/in/othersign.apk" 3 other
make_apk "$W/bundle/base.apk" 4 one; make_apk "$W/bundle/split_extra.apk" 4 one extra
(cd "$W/bundle" && zip -q "$W/in/bundle.apks" base.apk split_extra.apk) || stop "zip"
(cd "$W/in" && zip -q packed.zip probe1.apk) || stop "zip"
rm -f "$W"/in/*.idsig

if [ -z "$DHIZUKU_APK" ]; then
    DHIZUKU_APK=$W/dhizuku.apk
    curl -sfL --retry 3 -o "$DHIZUKU_APK" $DHIZUKU_URL || stop "can't download Dhizuku"
    echo "$DHIZUKU_SHA256  $DHIZUKU_APK" | sha256sum -c - >/dev/null || stop "this is not the official APK of Dhizuku"
fi

# --- OpenManager ---
log "Android $(adb shell getprop ro.build.version.release | tr -d '\r') (API $(adb shell getprop ro.build.version.sdk | tr -d '\r'))"
adb shell settings put global hide_error_dialogs 1
adb logcat -G 8M >/dev/null 2>&1
adb uninstall $PROBE >/dev/null 2>&1; adb uninstall $PKG >/dev/null 2>&1
adb install -r -t "$APK" | tail -1 | grep -q Success || stop "OpenManager was not installed"
for p in READ_EXTERNAL_STORAGE WRITE_EXTERNAL_STORAGE POST_NOTIFICATIONS; do adb shell pm grant $PKG android.permission.$p >/dev/null 2>&1; done
adb shell appops set $PKG MANAGE_EXTERNAL_STORAGE allow >/dev/null 2>&1
adb shell appops set $PKG REQUEST_INSTALL_PACKAGES allow >/dev/null 2>&1
adb shell rm -rf $D; adb push "$W/in" $D >/dev/null
adb shell am start -W -n $MAIN >/dev/null 2>&1; sleep 8

# choose <regex of the option>: in Settings > Install APKs with.
choose() {
    adb shell am start -W -S -n $SETTINGS --es DEMO_OPEN_PREF key_apk_installer_app >/dev/null 2>&1; sleep 4
    tap "$1"
}
open_apk() { # open_apk <file>: up to its dialog, or the one of a bundle.
    adb shell am force-stop $PKG
    timeout 60 adb shell am start -W -n $MAIN -a android.intent.action.VIEW --es $PKG.extra.PATH_URI "file://$D" >/dev/null 2>&1; sleep 6
    tap "$1" && sleep 4
}
# with_dhizuku <name> <file> <version it leaves>: and nobody may be asked.
with_dhizuku() {
    local before; before=$(dialogs)
    open_apk "$2" && tap "Install" || { shot "$1"; fail "$1: could not press Install"; return; }
    for _ in $(seq 1 30); do [ "$(version)" = "$3" ] && break; sleep 1; done
    sleep 2; shot "$1"
    [ "$(version)" = "$3" ] || { fail "$1: version '$(version)', not $3: $(texts | cut -c1-400)"; return; }
    [ "$(installer)" = $DZ ] || { fail "$1: the installer is '$(installer)'"; return; }
    [ "$(dialogs)" = "$before" ] || { fail "$1: the installer of the system was opened"; return; }
    pass "$1: installed by $(installer), without a dialog of the system"
}
# falls_back <name>: Install opens the one of the system, and nothing is installed by itself.
falls_back() {
    local before; before=$(dialogs)
    open_apk probe1.apk && tap "Install" || { shot "$1"; fail "$1: could not press Install"; return; }
    for _ in $(seq 1 20); do [ "$(dialogs)" -gt "$before" ] && break; sleep 1; done
    sleep 1; shot "$1"
    if [ "$(dialogs)" -le "$before" ]; then fail "$1: the normal installer was not opened: $(texts | cut -c1-400)"
    elif [ -n "$(installer)" ]; then fail "$1: it was installed without asking"
    else pass "$1: goes on with the normal installer"; fi
    adb shell input keyevent BACK; sleep 1
}
# says <name> <regex>: what Settings tells about Dhizuku, under the title and in the list.
says() {
    local seen=0
    adb shell am start -W -S -n $SETTINGS --es DEMO_CATEGORY key_category_installation >/dev/null 2>&1; sleep 4
    for _ in 1 2 3 4 5 6; do
        waits "Dhizuku: $2" 5 && { seen=1; break; }
        adb shell input swipe 500 1400 500 900 300; sleep 1
    done
    shot "$1"
    [ $seen = 1 ] || { fail "$1: Settings does not say \"$2\": $(echo "$T" | cut -c1-400)"; return; }
    tap "Install APKs with" && waits "OpenManager \(.*Dhizuku: $2" 10 && pass "$1: Settings says \"$2\"" \
        || fail "$1: the list does not say it: $(echo "$T" | cut -c1-400)"
    adb shell input keyevent BACK
}

# --- Nothing changes until it is chosen ---
falls_back default

# --- Chosen, but Dhizuku can't be used ---
choose "Dhizuku.*" || fail "Dhizuku can't be chosen"
sleep 3; says missing "not installed"
falls_back missing_install
adb install -r "$DHIZUKU_APK" | tail -1 | grep -q Success || stop "Dhizuku was not installed"
says inactive "not active.*"
falls_back inactive_install

adb shell dpm set-device-owner $DZ/$DZ.server.DhizukuDAReceiver 2>&1 | tee -a "$OUT/dhizuku.txt" | grep -q Success \
    || stop "Dhizuku is not the device owner"
sleep 3
says unauthorized "OpenManager is not authorized"
falls_back unauthorized_install

# --- Choosing it asks for the authorization ---
asking() { adb shell dumpsys activity activities | grep -E 'ResumedActivity' | grep -q RequestPermissionActivity; }
choose "Dhizuku.*"
for _ in 1 2 3 4 5; do asking && break; sleep 1; done
shot ask
if asking; then
    pass "ask: Dhizuku asks the person"
    # Its countdown never lets uiautomator read the screen: the keyboard goes to Grant, the first button.
    for _ in 1 2 3; do adb shell input keyevent TAB; adb shell input keyevent ENTER; sleep 1; asking || break; done
else
    fail "ask: Dhizuku did not ask for the authorization"
fi
sleep 3; says ready "ready"

# --- Installs, updates and bundles ---
with_dhizuku apk probe1.apk 1
with_dhizuku update probe2.apk 2
with_dhizuku bundle bundle.apks 4
[ "$(adb shell pm path $PROBE | grep -c package:)" = 2 ] && pass "both parts of the bundle are installed" || fail "bundle: $(adb shell pm path $PROBE | tr '\n' ' ')"

# --- What it can't install says why, and does not go on by itself ---
refuses() { # refuses <name> <file> <regex of the reason>
    local before; before=$(dialogs)
    open_apk "$2" && tap "Install" && tap "Try to install" || { shot "$1"; fail "$1: could not try to install it"; return; }
    if waits "$3" 40 && echo "$T" | grep -qi "Use the normal installer"; then pass "$1: says why"; else fail "$1: $(echo "$T" | cut -c1-400)"; fi
    shot "$1"
    [ "$(dialogs)" = "$before" ] && [ "$(version)" = 4 ] || fail "$1: it went on by itself (version $(version))"
}
refuses downgrade probe1.apk "newer version is already installed"
refuses signature othersign.apk "signature differs from the installed app"

# --- Inside an archive: there is no file for Dhizuku to read ---
adb uninstall $PROBE >/dev/null 2>&1
before=$(dialogs)
adb shell am force-stop $PKG
timeout 60 adb shell am start -W -n $MAIN -a android.intent.action.VIEW --es $PKG.extra.PATH_URI "file://$D" >/dev/null 2>&1; sleep 6
tap "packed.zip"; sleep 5
if tap "probe1.apk" && sleep 5 && tap "Install"; then
    for _ in $(seq 1 30); do [ "$(version)" = 1 ] && break; sleep 1; done; shot archive
    [ "$(version)" = 1 ] && [ "$(installer)" = $DZ ] && [ "$(dialogs)" = "$before" ] \
        && pass "archive: installed from inside a ZIP" || fail "archive: version '$(version)' by '$(installer)'"
else shot archive; fail "archive: could not press Install"; fi

# --- Back to the default ---
adb uninstall $PROBE >/dev/null 2>&1
choose "OpenManager \(.*" || fail "the default can't be chosen again"
sleep 2; falls_back default_again

adb logcat -d > "$OUT/logcat.txt"; grep -E 'OMDhizuku|DhizukuService| Dhizuku *:' "$OUT/logcat.txt" | tail -40 | tee "$OUT/log.txt"
[ "$(crashes)" = 0 ] || { fail "the app crashed"; grep -A12 "FATAL EXCEPTION" "$OUT/logcat.txt" | head -40; }
[ $FAILED = 0 ] && log "ALL PASSED" || { log "SOME FAILED"; exit 1; }

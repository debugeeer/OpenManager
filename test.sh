#!/usr/bin/env bash
set -u; . ./lib.sh; adb root >/dev/null; adb wait-for-device; sleep 3; adb install -r -t apks/app-debug.apk >/dev/null || fail install; adb shell settings put global hide_error_dialogs 1
order() { view file:///storage/emulated/0/$1; sleep 4; quiet; o=$(texts | tr '|' '\n' | grep -oE '^(aa|bb|cc)\.txt$' | awk '!s[$0]++' | cut -c1 | tr -d '\n'); }
is() { order $1; [ "$o" = $2 ] && pass "$3: $1 = $o" || { fail "$3: $1 = $o and not $2"; shot no-$(echo $1-$3 | tr -c 'a-z\n' _); }; }
# choose <folder> <criterion> <scope>
choose() { order $1; adb shell am start -n $MAIN --es SHOW_DEMO_DIALOG more_menu >/dev/null 2>&1; sleep 3; tap text "Sort and view"; [ -n "$2" ] && tap text "$2"; tap text "$3" || { adb shell input swipe 540 1300 540 900 300; sleep 1; tap text "$3"; }; shot sort-$(echo $1 | tr / _); button OK; sleep 2; }
adb root >/dev/null; adb wait-for-device; sleep 2; grants
adb shell 'for d in s s/x s/x/y otra; do mkdir -p /sdcard/$d; echo 1 > /sdcard/$d/bb.txt; echo 22222 > /sdcard/$d/aa.txt; echo 333333333333 > /sdcard/$d/cc.txt; done'
adb shell am force-stop $PKG; adb shell am start -W -n $MAIN >/dev/null 2>&1; sleep 6; quiet
is s abc "at first"; choose s Size "This folder and its subfolders"
is s bac "its order"; is s/x bac "a subfolder"; is s/x/y bac "one inside of it"; is otra abc "another one"
choose s/x Name "Only this folder"; is s/x abc "only this one"; is s/x/y bac "not the ones inside"; is s bac "nor the one above"
adb shell am force-stop $PKG; adb shell am start -W -n $MAIN >/dev/null 2>&1; sleep 6; is s/x/y bac "after starting again"; is s/x abc "after starting again"
choose s Name "All folders (default)"; is s abc "all"; is s/x/y abc "all"; is otra abc "all"
end

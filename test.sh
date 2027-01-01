#!/usr/bin/env bash
# The LocalSend plugin against the real LocalSend: sends, receives, rests.
set -u; . ./lib.sh
# What goes on behind keeps the job open.
trap 'sudo pkill socat; pkill -f tui.py; pkill localsend; docker kill slow >/dev/null 2>&1' EXIT
adb() { timeout 60 "$(which adb)" "$@"; }
ID=org.openmanager.localsend; SCREEN=$PKG/me.zhanghai.android.files.extensions.OmPluginScreenActivity
CLI=$PWD/$(find cli -type f -name 'localsend*' | head -1); chmod +x $CLI
ui() { timeout 25 $(which adb) shell "rm -f /data/local/tmp/ui.xml; uiautomator dump /data/local/tmp/ui.xml >/dev/null 2>&1; cat /data/local/tmp/ui.xml" 2>/dev/null; }
wait_text() { for _ in $(seq 1 ${2:-12}); do t=$(texts); case "$t" in *"$1"*) return 0 ;; *responding*) quiet ;; esac; sleep 1; done; return 1; }
has() { if wait_text "$2" "${3:-10}"; then pass "$1"; else fail "$1: «$2» is not in: $(echo "$t" | cut -c1-600)"; shot "no-$(echo $1 | tr -c 'a-z\n' _ | cut -c1-20)"; fi; }
find_tap() { for _ in 1 2 3 4 5; do tap text "$1" && return 0; adb shell input swipe 540 1500 540 800 300; sleep 1; done; for _ in 1 2 3 4 5 6; do adb shell input swipe 540 800 540 1500 200; done; sleep 1; tap text "$1"; }
top() { for _ in 1 2 3 4; do adb shell input swipe 540 700 540 1800 150; done; sleep 1; }
open() { timeout 25 $(which adb) shell am start -W -n $SCREEN --es om.plugin $ID >/dev/null 2>&1; sleep 2; }
pid() { adb shell pidof $PKG | tr -d '\r'; }
type_in() { adb shell input keyevent 123; for _ in $(seq 1 24); do echo 67; done | xargs adb shell input keyevent; adb shell input text "$1"; sleep 1; button OK || tap text OK; }
locks() { adb shell dumpsys power | grep -E "^ *(PARTIAL|FULL)_WAKE_LOCK.*(OmPlugin|om-)" ; adb shell dumpsys wifi | grep -E "WifiLock\{.*(OmPlugin|$PKG)|WifiLock.*OmPlugin" | grep -vE "^[0-9-]+ +[0-9:.]+ " | head -3; }
multicast() { adb shell dumpsys wifi | grep -iE "om-localsend" | head -2; }
ticks() { adb shell "cat /proc/$1/stat; cat /proc/$1/task/*/stat" | python3 -I -c '
import sys,re
t=[re.match(r"\d+ \((.*)\) \S (.*)",l) for l in sys.stdin]; f=t[0][2].split(); print(int(f[10])+int(f[11]))'; }
switches() { adb shell "cat /proc/$1/task/*/status" | awk '/voluntary_ctxt/{s+=$2} END{print s}'; }

adb root; adb wait-for-device; sleep 3
adb install -r -t apks/app-debug.apk >/dev/null || fail install
adb shell settings put global hide_error_dialogs 1; grants
mkdir -p files/fotos/dentro; head -c 60000000 /dev/urandom > files/grande.bin; for i in $(seq 1 120); do echo "foto $i" > files/fotos/$i.txt; done; echo "hola 龙" > "files/fotos/dentro/año ñ.txt"; (cd files && zip -qr ../files/cosas.zip fotos)
adb shell mkdir -p /sdcard/om_tool /sdcard/lst; adb push plugin.omplugin /sdcard/om_tool/ >/dev/null; adb push files/. /sdcard/lst >/dev/null
adb shell 'echo true > /sdcard/om_tool/command.txt; echo 1 > /sdcard/om_tool/id.txt'
for _ in 1 2 3; do
    adb shell am start -W -n $MAIN --es SHOW_DEMO_DIALOG tool_run >/dev/null 2>&1; sleep 9
    adb logcat -d -s OMToolE2E | grep -q "run end" && break; echo "      the plugin was not installed yet"
done
quiet; adb logcat -c

echo "=== What is sent is chosen in the list"
view file:///storage/emulated/0/lst; sleep 4; quiet; hold text fotos; has "a folder can be sent" "Send with LocalSend"; shot menu
tap text "Send with LocalSend"; has "its files are counted" "Files: 121" 15; shot chosen; echo "      $(echo "$t" | cut -c1-400)"

echo "=== To the real one"
mkdir -p dest; (cd dest; timeout 150 python3 ../tui.py $CLI 140 --alias Real --destination $PWD > ../tui.out 2>&1) & sleep 2
sleep 2; echo "      the real one here: $(curl -sk -m 5 https://127.0.0.1:53317/api/localsend/v2/info | cut -c1-200) | $(ss -ltn | grep 53317 | tr -s ' ') | $(sed 's/\x1b\[[0-9;?]*[A-Za-z]/ /g' dest/tui.txt | tr -s ' \r\n' ' ' | tail -c 300)"
find_tap "By address"; shot address; type_in 10.0.2.2; wait_text Real 8 || { find_tap "By address"; type_in 10.0.2.2; }; has "the real one is found" "Real" 12; adb logcat -d -s OMLocalSend | tail -3; shot device
tap text Real; has "the folder is sent" "Done" 25; shot sent; echo "      $(echo "$t" | cut -c1-500)"
# The console one leaves them all together: the folders are for the app.
(cd files/fotos && find . -type f -exec md5sum {} +) | sed "s#\./.*/#./#" | sort > a.txt; (cd dest && find . -name "*.txt" ! -name tui.txt -exec md5sum {} +) | sed "s#\./.*/#./#" | sort > b.txt; cmp a.txt b.txt && pass "the real one has the whole folder" || fail "the folder is not equal"
view file:///storage/emulated/0/lst; sleep 3; hold text grande.bin; tap text "Send with LocalSend"; wait_text Real 20; has "one file is chosen" "Files: 1 " 8
n=0; for i in 1 2 3 4 5 6 7 8; do n=$i; tap text Real && break; sleep 1; done; echo "      chosen after $n tries"; sleep 1; echo "      while sending: $(locks | tr '\n' ' ' | cut -c1-300)"; shot sending; adb shell input keyevent 3; sleep 12
cmp files/grande.bin dest/grande.bin && pass "60 MB with the screen closed" || fail "the big one is not equal: $(ls -l dest)"
sleep 2; [ -z "$(adb shell dumpsys activity services $PKG | grep -m1 'OmPluginService')" ] && pass "the service ended with the delivery" || fail "the service goes on: $(adb shell dumpsys activity services $PKG | grep OmPluginService | head -3)"
[ -z "$(locks)" ] && pass "nothing is kept awake" || fail "awake: $(locks)"
view file:///storage/emulated/0/lst/cosas.zip/fotos 2>/dev/null; pkill -f tui.py; pkill localsend; sleep 1

echo "=== From the real one"
adb forward tcp:15317 tcp:53317; sudo socat TCP-LISTEN:53317,bind=172.17.0.1,fork,reuseaddr TCP:127.0.0.1:15317 >/dev/null 2>&1 & sleep 1
real() { timeout ${T:-60} docker run --rm -v $PWD:/w -w /w ubuntu:24.04 /w/${CLI#$PWD/} "$@" 2>&1 | tail -c 300 | sed 's/\x1b\[[0-9;?]*[A-Za-z]/ /g'; }
open; top; real send --to 172.17.0.1 files/fotos/1.txt > off.txt; echo "      while it is off: $(cat off.txt | tr '\n' ' ')"; adb shell ls /sdcard/Download/LocalSend 2>/dev/null | grep -q 1.txt && fail "it received while off" || pass "nothing comes in while it is off"
tap text Receive; has "receiving is on" "Ready to receive" 10; shot on; echo "      locks waiting: $(locks) | multicast: $(multicast)"
real send --to 172.17.0.1 files/grande.bin files/fotos > r1.txt & has "it asks on its screen" "wants to send you files" 15; shot ask; button Accept || tap text Accept; wait %% 2>/dev/null; sleep 4; cat r1.txt | tr '\n' ' '; echo
rm -rf got; adb pull /sdcard/Download/LocalSend got >/dev/null 2>&1; cmp files/grande.bin got/grande.bin && diff -r files/fotos got/fotos && pass "all of it arrived equal" || fail "not equal: $(ls got)"
shot received
real send --to 172.17.0.1 --text "un mensaje 龙" > r2.txt & has "a message is shown" "un mensaje 龙" 15; shot message; button Copy || tap text Copy; sleep 1
echo "=== With the screen closed"
adb shell input keyevent 3; sleep 2; echo nuevo > files/nuevo.txt; real send --to 172.17.0.1 files/nuevo.txt > r3.txt & sleep 4; adb shell cmd statusbar expand-notifications; sleep 2; has "a notification asks" "wants to send you files" 8; shot notification
button Accept || tap text Accept || tap text ACCEPT; sleep 4; adb shell cat /sdcard/Download/LocalSend/nuevo.txt 2>/dev/null | grep -q nuevo && pass "accepted from the notification" || fail "not received: $(cat r3.txt)"
adb shell cmd statusbar collapse; sleep 1
real send --to 172.17.0.1 files/fotos/2.txt > r4.txt & sleep 4; adb shell cmd statusbar expand-notifications; sleep 2; button Reject || tap text Reject || tap text REJECT; sleep 3; echo "      rejected: $(cat r4.txt | tr '\n' ' ')"
adb shell ls /sdcard/Download/LocalSend | grep -q '^2.txt' && fail "the rejected one is there" || pass "the rejected one was not kept"; adb shell cmd statusbar collapse

echo "=== Waiting, with the screen of the phone off"
API=$(adb shell getprop ro.build.version.sdk | tr -d "\r"); adb shell input keyevent 3; [ $API -gt 24 ] && adb shell input keyevent 223; sleep 12; P0=$(pid); a=$(ticks $P0); s=$(switches $P0); sleep 60; b=$(ticks $P0); s2=$(switches $P0)
echo "REST  CPU $(( b-a )) ticks of 10 ms in 60 s, $(( s2-s )) switches, $(adb shell dumpsys meminfo $PKG | grep -m1 -E 'TOTAL( PSS)?:? ' | tr -s ' ')"; echo "      locks: $(locks) multicast: $(multicast)"
[ $(( b-a )) -le 20 ] && pass "waiting uses almost no CPU" || fail "waiting uses $(( b-a )) ticks"
[ -z "$(locks)" ] && pass "no lock while it waits" || fail "a lock while it waits"
real send --to 172.17.0.1 files/fotos/3.txt > r5.txt & sleep 5; adb shell input keyevent 224; sleep 1; adb shell wm dismiss-keyguard; adb shell input keyevent 82; sleep 2; echo "      $(date +%T) awake"; open; echo "      $(date +%T) opened"; shot awake; has "what came meanwhile is asked" "wants to send you files" 8; button Accept || tap text Accept; sleep 3
echo "=== Cut in the middle, and off"
truncate -s 2500M files/enorme.bin; (timeout 90 docker run --rm --name slow -v $PWD:/w -w /w ubuntu:24.04 /w/${CLI#$PWD/} send --to 172.17.0.1 files/enorme.bin > r6.txt 2>&1) & wait_text "wants to send you files" 25; p=$(at text Accept); adb shell input tap $p; sleep 1.5; docker kill slow >/dev/null 2>&1; shot receiving; echo "      receiving: $(texts | grep -oE 'From [^|]*\|[^|]*' | head -1) locks: $(locks | tr '\n' ' ' | cut -c1-200)"; sleep 50; top; shot cut; echo "      $(texts | cut -c1-500)"
n=$(adb shell 'find /sdcard/Download/LocalSend -name "*enorme*"; find /sdcard/Download/LocalSend -name ".*"' | tr -d '\r'); [ -z "$n" ] && pass "nothing is left of what was cut" || fail "left: $n"
[ -z "$(locks)" ] && pass "nothing is kept awake after the cut" || fail "awake: $(locks)"
adb shell settings put system accelerometer_rotation 0; adb shell settings put system user_rotation 1; sleep 3; adb shell settings put system user_rotation 0; sleep 3; top
adb shell input keyevent 4; sleep 1; open; top; tap text Receive; sleep 3; has "it can be turned off" "Turn it on so that" 8; adb shell input keyevent 3; sleep 5
n=$(adb shell "cat /proc/$(pid)/task/*/comm" | tr -d '\r' | grep om-localsend | sort | uniq -c | tr '\n' ' '); echo "      threads left: $n"; for i in 1 2 3; do open; sleep 2; adb shell input keyevent 4; sleep 1; done; sleep 2; echo "      after opening it 3 more times: $(adb shell "cat /proc/$(pid)/task/*/comm" | tr -d "\r" | grep om-localsend | sort | uniq -c | tr "\n" " ")"; adb shell input keyevent 3; sleep 4
adb shell cat /proc/net/tcp /proc/net/tcp6 | grep -qi ":D045 .* 0A " && fail "the port is still open" || pass "the port is closed"
adb logcat -d | grep -aE "StrictMode|leaked" | grep -a "$PKG\|zhanghai" | head -5
end

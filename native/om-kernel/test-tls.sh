#!/usr/bin/env bash
# In an emulator that allows adb root: the name that a TLS connection asks for is seen, and nothing
# else of what an app sends.
#   test-tls.sh <om-kernel for its processor>
set -u
at=/data/local/tmp/om-tls; here=$(mktemp -d)
adb root > /dev/null; adb wait-for-device; sleep 2
adb shell "rm -rf $at; mkdir -p $at"; adb push "$1" $at/om-kernel > /dev/null; adb shell "chmod 755 $at $at/om-kernel"
python3 - "$here" <<'P'
import sys
def sized(n, b): return len(b).to_bytes(n, 'big') + b
def ext(kind, b): return kind.to_bytes(2, 'big') + sized(2, b)
def hello(*extensions):
    body = b'\3\3' + bytes(32) + sized(1, bytes(32)) + sized(2, b'\x13\1') + sized(1, b'\0') + sized(2, b''.join(extensions))
    return b'\x16\3\1' + sized(2, b'\1' + sized(3, body))
def sni(name): return ext(0, sized(2, b'\0' + sized(2, name)))
grease, key = ext(0x1a1a, b''), ext(51, b'PRIVATE!' * 150)
files = {
    'hello': hello(grease, sni(b'tls-check.example.com'), key),
    'without': hello(grease, key),
    'after': hello(key, sni(b'too-late.example.com')),
    'data': b'\x17\3\3' + sized(2, b'PRIVATE!' * 100),
    'text': b'PRIVATE! nothing of TLS, and long enough to be looked at by mistake',
}
for name, b in files.items(): open(sys.argv[1] + '/' + name, 'wb').write(b)
P
for f in hello without after data text; do adb push "$here/$f" $at/$f > /dev/null; done
adb shell "chmod 644 $at/hello $at/without $at/after $at/data $at/text"
adb shell "$at/om-kernel watch --uid 10999 --seconds 5 --kinds tls_sni,tls_sni_write > $at/seen.json 2>&1" & watch=$!
for _ in $(seq 40); do adb shell "grep -qE 'ready|error' $at/seen.json" && break; sleep 0.5; done
adb shell "su 10999 sh -c 'for f in hello without after data text; do dd if=$at/\$f of=/dev/null bs=4096; done'" > /dev/null 2>&1
adb shell "dd if=$at/hello of=/dev/null bs=4096" > /dev/null 2>&1
wait $watch; adb pull $at/seen.json "$here/seen.json" > /dev/null; adb shell "rm -rf $at"
python3 - "$here/seen.json" <<'P'
import json, sys
text = open(sys.argv[1]).read(); print(text)
v = [json.loads(l) for l in text.splitlines()]; bad = 0
def t(name, good):
    global bad; print('OK' if good else 'FAIL', name); bad |= not good
seen = next((e['can_see'] for e in v if e.get('kind') == 'ready'), {})
for kind in ('tls_sni', 'tls_sni_write'): t('%s with %s' % (kind, seen.get(kind, {}).get('with')), seen.get(kind, {}).get('seen'))
t('only the name, once, and of who was followed', [(e['uid'], e['host']) for e in v if e['kind'] == 'tls_sni'] == [(10999, 'tls-check.example.com')])
t('nothing of what was sent', 'PRIVATE' not in text and 'too-late' not in text)
raise SystemExit(bad)
P
result=$?; rm -r "$here"; exit $result

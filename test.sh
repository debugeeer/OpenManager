#!/usr/bin/env bash
set -u
F=0; adb install -r -t apks/new.apk | tail -1
if [ "$PART" = icons ]; then bash icons.sh || F=1; else bash create-dialogs-e2e.sh || F=1; fi
[ $F = 0 ] && echo "ALL PASSED" || { echo "SOME FAILED"; exit 1; }

# The apps of F-Droid that are cloned: a name, and the version for x86_64 when there are several.
mkdir -p real; case $1 in
a) L="org.schabi.newpipe de.danoeh.antennapod com.beemdevelopment.aegis net.gsantner.markor org.fossify.gallery org.fossify.notes com.fsck.k9 com.amaze.filemanager" ;;
b) L="org.videolan.vlc com.ichi2.anki org.wikipedia com.duckduckgo.mobile.android app.organicmaps com.nextcloud.client im.vector.app org.thunderdog.challegram" ;;
esac
curl -s https://f-droid.org/repo/index-v2.json -o index.json
python3 -I - $L <<'PY'
import json,sys,subprocess
d=json.load(open('index.json'))['packages']
for p in sys.argv[1:]:
    for v in sorted(d[p]['versions'].values(),key=lambda v:-v['manifest']['versionCode']):
        n=v['manifest'].get('nativecode'); 
        if (not n or 'x86_64' in n) and v['manifest']['usesSdk']['minSdkVersion']<=31:
            subprocess.run(['curl','-sfL','-o',f'real/{p}.apk','https://f-droid.org/repo'+v['file']['name']]); print(p,v['manifest']['versionName'],n,v['file']['size']); break
PY

CP="om.jar:$(ls bc*.jar json*.jar kotlin-stdlib.jar | tr '\n' ':')"; M="java -Xmx64m -cp $CP me.zhanghai.android.files.localsend.MeasureKt"
CLI=$(find cli -type f -name 'localsend*' | head -1); chmod +x $CLI; $CLI --help | head -40; $CLI send --help | head -40
mkdir -p src/sub; head -c 200000000 /dev/urandom > src/big.bin; echo "hola 龙" > "src/sub/nota ñ.txt"; for i in $(seq 1 300); do echo $i > src/sub/$i.txt; done
echo "=== the real one sends to us"
$M serve recv 60 > serve.txt 2>&1 & sleep 3
time timeout 40 $CLI send --to 127.0.0.1 src/big.bin src/sub 2>&1 | tail -5; timeout 15 $CLI send --to 127.0.0.1 --text "un mensaje 龙" 2>&1 | tail -3
find recv -type f | wc -l; cmp src/big.bin recv/big.bin && diff -r src/sub recv/sub && echo "PASS all equal" || echo "FAIL not equal"
pkill -f MeasureKt; sleep 1; cat serve.txt
echo "=== we measure alone"; $M measure recv2/x 400
echo "=== the real one receives from us"
mkdir -p dest; $CLI --help | grep -i dest; python3 tui.py $CLI 45 --alias Real --destination $PWD/dest & sleep 6
timeout 35 $M send s/x 127.0.0.1 src/big.bin src/sub/1.txt src/sub/2.txt 2>&1 | head -20; sleep 2; ls -l dest; cmp src/big.bin dest/big.bin && echo "PASS the real one has it" || echo "FAIL the real one does not have it"
wait; sed 's/\x1b\[[0-9;?]*[A-Za-z]/ /g' tui.txt | tr -s ' ' | tail -c 1500

CP="om.jar:$(ls bc*.jar json*.jar kotlin-stdlib.jar | tr '\n' ':')"; M="java -Xmx64m -cp $CP me.zhanghai.android.files.localsend.MeasureKt"
CLI=$(find cli -type f -name 'localsend*' | head -1); chmod +x $CLI; $CLI --help | head -40; $CLI send --help | head -40
mkdir -p src/sub; head -c 200000000 /dev/urandom > src/big.bin; echo "hola 龙" > "src/sub/nota ñ.txt"; for i in $(seq 1 300); do echo $i > src/sub/$i.txt; done
echo "=== the real one sends to us, from a container with its own network"
real() { timeout 50 docker run --rm -v $PWD:/w -w /w ubuntu:24.04 $CLI "$@"; }
docker pull -q ubuntu:24.04
$M serve recv 40 > serve.txt 2>&1 & sleep 3
(time real send --to 172.17.0.1 src/big.bin src/sub) 2>&1 | tail -8 | cut -c1-300; real send --to 172.17.0.1 --text "un mensaje 龙" 2>&1 | tail -3
echo "by name, found by multicast:"; real send --to "OM test" src/sub/5.txt 2>&1 | tail -3
find recv -type f | wc -l; cmp src/big.bin recv/big.bin && diff -r src/sub recv/sub && echo "PASS all equal" || echo "FAIL not equal"
wait; cat serve.txt; grep -q "message=un mensaje 龙" serve.txt && echo "PASS the message" || echo "FAIL the message"
exit

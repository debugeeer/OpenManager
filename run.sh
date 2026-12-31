java -Xmx1500m -cp "harness.jar:$(ls lib/*.jar | tr '\n' ':')" me.zhanghai.android.files.provider.smb.client.HarnessKt "$@" 2>&1 | grep -v -i slf4j; exit ${PIPESTATUS[0]}

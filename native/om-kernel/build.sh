#!/usr/bin/env bash
# build.sh NDK_BIN API OUT: OUT/<abi>/libomkernel.so for the phones of 64 bits.
set -euo pipefail
cd "$(dirname "$0")"
bin=$1 api=$2 out=$3
export PATH="$HOME/.cargo/bin:$PATH"
# The programs for the kernel need a clang that knows BPF: the NDK's, or the system's.
for clang in "$bin/clang" clang; do
  if "$clang" --print-targets 2>/dev/null | grep -qw bpf; then bpf=$clang; break; fi
done
[ -n "${bpf:-}" ] || { echo "no clang with the bpf target" >&2; exit 1; }
rustup target add aarch64-linux-android x86_64-linux-android
for abi in arm64-v8a x86_64; do
  case $abi in
    arm64-v8a) triple=aarch64-linux-android cpu=ARM64 ;;
    x86_64) triple=x86_64-linux-android cpu=X86 ;;
  esac
  mkdir -p "$out/$abi" target
  # v1 of the instructions: kernels 4.14 know no other.
  "$bpf" -O2 -Wall -Werror -target bpf -mcpu=v1 -D$cpu -c bpf/om.bpf.c -o "$PWD/target/om-$abi.o"
  export OM_BPF="$PWD/target/om-$abi.o" "CARGO_TARGET_$(echo $triple | tr a-z- A-Z_)_LINKER=$bin/$triple$api-clang"
  cargo build --release --locked --target $triple
  cp target/$triple/release/om-kernel "$out/$abi/libomkernel.so"
done

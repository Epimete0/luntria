#!/usr/bin/env bash
# Called only by build_engine.py with verified inputs and no network or GPU.
set -euo pipefail
export LC_ALL=C SOURCE_DATE_EPOCH=1704067200
cd /tmp
for name in cmake llama cccl; do
    mkdir "$name"
    tar -xzf "/inputs/$name.tar.gz" -C "$name" --strip-components=1
done
export PATH=/tmp/cmake/bin:$PATH
case "$1" in
    75|80|89|120a) targets=("$1") ;;
    multi) targets=(75 80 89 120a) ;;
    *) exit 2 ;;
esac
architectures=$(printf '%s-real;' "${targets[@]}")
cmake -S llama -B build -DCMAKE_BUILD_TYPE=Release -DBUILD_SHARED_LIBS=OFF \
    -DGGML_NATIVE=OFF -DGGML_CUDA=ON -DGGML_CUDA_NCCL=OFF \
    -DCMAKE_CUDA_ARCHITECTURES="${architectures%;}" \
    -DGGML_CUDA_CCCL_VERSION=v3.4.3 -DFETCHCONTENT_SOURCE_DIR_CCCL=/tmp/cccl \
    -DLLAMA_BUILD_TESTS=OFF -DLLAMA_BUILD_EXAMPLES=OFF -DLLAMA_BUILD_SERVER=ON \
    -DLLAMA_BUILD_NUMBER=13801 -DLLAMA_BUILD_COMMIT=2342220a \
    -DLLAMA_OPENSSL=OFF -DLLAMA_BUILD_UI=OFF -DLLAMA_USE_PREBUILT_UI=OFF -DLLAMA_BUILD_APP=OFF
start=$SECONDS
cmake --build build --target llama-server --parallel "$2"
echo "compile_seconds=$((SECONDS-start))"
mkdir payload
strip -o payload/llama-server build/bin/llama-server
cp llama/LICENSE payload/
cp -r llama/licenses payload/
for dep in cpp-httplib hash/sha256 hash/xxhash wuffs; do
    cp "llama/vendor/$dep/LICENSE" "payload/licenses/LICENSE-${dep##*/}"
done
cp cccl/LICENSE payload/CCCL-LICENSE
readelf -d payload/llama-server | grep NEEDED
cuobjdump --list-elf payload/llama-server > cubins.txt
for sm in "${targets[@]}"; do
    grep -Ec "sm_${sm%a}a?\\." cubins.txt
done
# Only the build-time smoke test can see the driver stub.
ln -s /usr/local/cuda/lib64/stubs/libcuda.so /tmp/libcuda.so.1
LD_LIBRARY_PATH="/tmp:$LD_LIBRARY_PATH" payload/llama-server --version
archive="llama-b13801-cu128-$1-r1.tar.gz"
tar --sort=name --mtime="@$SOURCE_DATE_EPOCH" --owner=0 --group=0 --numeric-owner \
    -cf - -C payload . | gzip -n -6 > "/out/$archive"
cd /out
wc -c "$archive"
sha256sum "$archive" | tee "$archive.sha256"

#!/bin/zsh
# Builds the program that runs Cohere Transcribe 2, from the source of one release, into native/. It needs cmake and downloads about 200 MB.
set -euo pipefail
cd "${0:A:h}/.."
tag=v0.8.61 commit=1c8cfaab997d4bec962faa0079798219f3af62b8
src=$(mktemp -d)
trap 'rm -rf "$src"' EXIT
git -c advice.detachedHead=false clone -q --depth 1 --branch $tag https://github.com/CrispStrobe/CrispASR.git "$src/crispasr"
[[ $(git -C "$src/crispasr" rev-parse HEAD) == $commit ]] || { echo "$tag is not the commit it was" >&2; exit 1; }
git -C "$src/crispasr" submodule -q update --init --depth 1
# Nothing from Homebrew: the program must run without it.
cmake -S "$src/crispasr" -B "$src/build" -DCMAKE_BUILD_TYPE=Release -DBUILD_SHARED_LIBS=OFF -DCRISPASR_BUILD_TESTS=OFF -DCRISPASR_OPUS=OFF -DCRISPASR_AMR=OFF \
  -DGGML_METAL=ON -DGGML_METAL_EMBED_LIBRARY=ON -DGGML_OPENMP=OFF -DCMAKE_IGNORE_PREFIX_PATH=/opt/homebrew -DCMAKE_OSX_DEPLOYMENT_TARGET=14.0
cmake --build "$src/build" --target crispasr-cli -j 7
strip "$src/build/bin/crispasr"
cp "$src/build/bin/crispasr" native/
cat "$src/crispasr/LICENSE" "$src/crispasr/THIRD_PARTY_NOTICES.txt" > native/crispasr-license.txt

#!/usr/bin/env bash
# Run the matching tag's host tests from the isolated npm consumer directory.
set -euo pipefail
source_root=${1:?missing tagged source directory}
fixtures=$(cd -- "$(dirname -- "$0")" && pwd)
suite=ts/packages/miniapp/test
mkdir -p "$suite"
cp "$source_root/$suite/"*.mjs "$suite/"
cp "$fixtures/miniapp.mjs" "$suite/"
# Preserve the tagged suite's relative imports. Older tags may omit these files.
for fixture in ts/test/custom-driver.mjs ts/packages/miniapp/example/ivt-workload.mjs; do
    if [[ -f "$source_root/$fixture" ]]; then
        mkdir -p "$(dirname -- "$fixture")"
        cp "$source_root/$fixture" "$fixture"
    fi
done
if [[ -d "$source_root/tests/sdk-contract/fixtures" ]]; then
    mkdir -p tests/sdk-contract
    cp -R "$source_root/tests/sdk-contract/fixtures" tests/sdk-contract/
fi
# The source suite normally resolves its adjacent build and sibling umbrella.
# Load both public npm entry points from the empty consumer's package tree.
for test in "$suite/"*.test.mjs; do
    sed -e 's|"../build/index.mjs"|"allbluex/miniapp"|g' \
        -e 's|"./build/index.js"|"@allbluex/miniapp"|g' \
        -e 's|"../../allblue/package.json"|"../../../../package.json"|g' \
        "$test" > "$test.tmp"
    mv "$test.tmp" "$test"
done
node "$suite/miniapp.mjs"
node --test --test-concurrency=1 --test-reporter=spec --test-reporter-destination=stdout \
    --test-reporter=junit --test-reporter-destination=miniapp-tests.xml "$suite/"*.test.mjs

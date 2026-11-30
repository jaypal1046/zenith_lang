#!/bin/sh
set -eu

if [ "$(uname -s)" != Darwin ]; then
    echo "The iOS simulator build requires macOS and Xcode." >&2
    exit 1
fi
cd "$(dirname -- "$0")/.."
cmake -S ios -B build/ios-simulator -G Xcode \
    -DCMAKE_SYSTEM_NAME=iOS -DCMAKE_OSX_SYSROOT=iphonesimulator \
    -DCMAKE_OSX_DEPLOYMENT_TARGET=15.0 -DCMAKE_XCODE_ATTRIBUTE_CODE_SIGNING_ALLOWED=NO
cmake --build build/ios-simulator --config Debug

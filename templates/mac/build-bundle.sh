#!/bin/sh
set -eu

if [ "$(uname -s)" != Darwin ]; then
    echo "The macOS app bundle requires a Mac and the Xcode command-line tools." >&2
    exit 1
fi
cd "$(dirname -- "$0")/.."
cmake -S mac -B build/mac -G "Unix Makefiles" -DCMAKE_BUILD_TYPE=Debug
cmake --build build/mac

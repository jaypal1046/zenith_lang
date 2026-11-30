#!/bin/sh
set -eu

platform_dir=$(CDPATH= cd -- "$(dirname -- "$0")" && pwd)
target=${platform_dir##*/}
cd "$platform_dir/.."

compiler=${ZENITH_COMPILER:-}
search_dir=$PWD
while [ -z "$compiler" ]; do
    if [ -f "$search_dir/zenith" ] && [ -x "$search_dir/zenith" ]; then
        compiler=$search_dir/zenith
        break
    fi
    [ "$search_dir" != / ] || break
    search_dir=$(dirname -- "$search_dir")
done
if [ -z "$compiler" ]; then
    compiler=$(command -v zenith) || {
        echo "Zenith compiler was not found. Set ZENITH_COMPILER to its executable." >&2
        exit 1
    }
fi

"$compiler" build "$@" -d "$target" --output-dir "build/$target"
if [ "$target" != web ] && [ -d assets ]; then
    mkdir -p "build/$target/assets"
    cp -R assets/. "build/$target/assets/"
fi

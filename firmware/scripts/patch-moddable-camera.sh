#!/usr/bin/env bash
set -euo pipefail

sdk="${MODDABLE:?Set MODDABLE to the Moddable SDK checkout}"
script_dir="$(cd -- "$(dirname -- "${BASH_SOURCE[0]}")" && pwd)"
patch="$script_dir/patches/moddable-10.0.2-esp32-camera.patch"

if git -C "$sdk" apply --reverse --check "$patch" 2>/dev/null; then
    echo 'Moddable ESP32 camera patch already applied.'
else
    git -C "$sdk" apply --whitespace=error "$patch"
    echo 'Applied Moddable ESP32 camera patch.'
fi

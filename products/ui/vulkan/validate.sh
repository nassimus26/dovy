#!/bin/sh
# Copyright (c) 2026 Nassim MOUALEK
# SPDX-License-Identifier: MIT OR Apache-2.0
#
# Runs the GPU renderer's tests (products/ui/vulkan) and the Linux shell's with the
# GPU (products/ui/shell-linux, --features uivulkan) under the Khronos validation
# layers, synchronization validation included, and fails on any message
# they log, error or warning. Needs `apt-get install vulkan-validationlayers
# mesa-vulkan-drivers`; the shell's tests also want a display (DISPLAY,
# WAYLAND_DISPLAY), as their own header says.
set -eu
here=$(cd "$(dirname "$0")" && pwd)
dovy=${DOVY:-dovy}
work=$(mktemp -d)
trap 'rm -rf "$work"' EXIT
log="$work/validation.log"
cat > "$work/vk_layer_settings.txt" <<SETTINGS
khronos_validation.debug_action = VK_DBG_LAYER_ACTION_LOG_MSG
khronos_validation.report_flags = error,warn
khronos_validation.log_filename = $log
khronos_validation.enables = VK_VALIDATION_FEATURE_ENABLE_SYNCHRONIZATION_VALIDATION_EXT
SETTINGS
export VK_INSTANCE_LAYERS=VK_LAYER_KHRONOS_validation
export VK_LAYER_SETTINGS_PATH="$work/vk_layer_settings.txt"
status=0
for suite in "$here" "$here/../shell-linux"; do
    : > "$log"
    flags=""
    [ "$suite" = "$here" ] || flags="--features uivulkan"
    (cd "$suite" && "$dovy" test $flags) || status=1
    if [ -s "$log" ]; then
        echo "validation messages in $(basename "$(cd "$suite" && pwd)"):"
        cat "$log"
        status=1
    fi
done
exit $status

#!/usr/bin/env bash
export PATH="$HOME/.cargo/bin:$HOME/.local/share/rust-tools/w64devkit/bin:$PATH"
cd "$(dirname "$0")" && exec cargo "$@"

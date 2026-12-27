#!/usr/bin/env bash
# Compila o worker e reúne os arquivos que acompanham o aplicativo.
set -euo pipefail
cd "$(dirname "$0")/../.."
cargo build --release -p musie-worker
triple=$(rustc -vV | sed -n 's/^host: //p')
bundle=apps/desktop/src-tauri/bundle
mkdir -p "$bundle" target/debug
cp target/release/musie-worker "$bundle/musie-worker-$triple"
cp target/release/musie-worker target/debug/musie-worker
cp "${XDG_DATA_HOME:-$HOME/.local/share}/musie/lib/libonnxruntime.so" "$bundle/"

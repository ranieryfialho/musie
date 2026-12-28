#!/usr/bin/env bash
# Compila o worker e reúne os arquivos que acompanham o aplicativo.
# No Windows, roda no Git Bash.
set -euo pipefail
cd "$(dirname "$0")/../.."
cargo build --release -p musie-worker
triple=$(rustc -vV | tr -d '\r' | sed -n 's/^host: //p')
bundle=apps/desktop/src-tauri/bundle
mkdir -p "$bundle" target/debug

if [[ $triple == *windows* ]]; then
  lib=$(cygpath "$LOCALAPPDATA")/app.musie.desktop/lib
  cp target/release/musie-worker.exe "$bundle/musie-worker-$triple.exe"
  cp target/release/musie-worker.exe target/debug/
  cp "$lib/onnxruntime.dll" "$bundle/"
  # O ONNX Runtime usa o Visual C++, que nem todo computador tem.
  vswhere="$(cygpath "${PROGRAMFILES} (x86)")/Microsoft Visual Studio/Installer/vswhere.exe"
  studio=$(cygpath "$("$vswhere" -latest -products '*' -property installationPath | tr -d '\r')")
  redist=("$studio"/VC/Redist/MSVC/*/x64/Microsoft.VC*.CRT)
  for name in msvcp140 msvcp140_1 vcruntime140 vcruntime140_1; do
    cp "${redist[-1]}/$name.dll" "$bundle/"
  done
elif [[ $triple == *darwin* ]]; then
  data=${XDG_DATA_HOME:+$XDG_DATA_HOME/musie}
  lib=${data:-$HOME/Library/Application Support/app.musie.desktop}/lib
  cp target/release/musie-worker "$bundle/musie-worker-$triple"
  cp target/release/musie-worker target/debug/musie-worker
  cp "$lib/libonnxruntime.dylib" "$bundle/"
else
  lib=${XDG_DATA_HOME:-$HOME/.local/share}/musie/lib
  cp target/release/musie-worker "$bundle/musie-worker-$triple"
  cp target/release/musie-worker target/debug/musie-worker
  cp "$lib/libonnxruntime.so" "$bundle/"
fi

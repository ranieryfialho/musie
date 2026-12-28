#!/usr/bin/env bash
# Baixa o ONNX Runtime para a pasta de dados do musie (Linux e Windows x86_64, macOS com chip Apple).
set -euo pipefail

version=1.32.0
if [[ $(uname -s) == Linux ]]; then
  data=${XDG_DATA_HOME:-$HOME/.local/share}/musie
  name=onnxruntime-linux-x64-$version
  archive=$name.tgz
  sha256=bb169b7e374731730d2ae406fb39de7be4b315f413a9132efe896261c31bb503
  source=libonnxruntime.so.$version
  target=libonnxruntime.so
elif [[ $(uname -s) == Darwin ]]; then
  data=${XDG_DATA_HOME:+$XDG_DATA_HOME/musie}
  data=${data:-$HOME/Library/Application Support/app.musie.desktop}
  name=onnxruntime-osx-arm64-$version
  archive=$name.tgz
  sha256=8ddca23f532b9d4fbb279ba9b08dab6c0ac94fdc9aec2eb44a1db7049216c043
  source=libonnxruntime.$version.dylib
  target=libonnxruntime.dylib
else
  data=$(cygpath "$LOCALAPPDATA")/app.musie.desktop
  name=onnxruntime-win-x64-$version
  archive=$name.zip
  sha256=aaa1d04fcf86bd31e84b90bc0cbde80e632bd0720dcc5d8ba05c4fe45c09d127
  source=onnxruntime.dll
  target=onnxruntime.dll
fi
work=$(mktemp -d)
trap 'rm -rf "$work"' EXIT
mkdir -p "$data/lib"

if [[ ! -f $data/lib/$target ]]; then
  echo "Baixando o ONNX Runtime $version..."
  curl -fL --progress-bar -o "$work/$archive" \
    "https://github.com/microsoft/onnxruntime/releases/download/v$version/$archive"
  if [[ $(uname -s) == Darwin ]]; then
    echo "$sha256  $work/$archive" | shasum -a 256 -c -
  else
    echo "$sha256  $work/$archive" | sha256sum -c --quiet
  fi
  if [[ $archive == *.zip ]]; then
    # O tar do Windows abre zip; o do Git Bash, não.
    "$(cygpath "$SYSTEMROOT")/System32/tar.exe" -xf "$(cygpath -w "$work/$archive")" -C "$(cygpath -w "$work")"
  else
    tar xzf "$work/$archive" -C "$work"
  fi
  cp "$work/$name/lib/$source" "$data/lib/$target"
fi

echo "Pronto: $data"

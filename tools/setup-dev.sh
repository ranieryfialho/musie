#!/usr/bin/env bash
# Baixa o ONNX Runtime para a pasta de dados do musie (Linux x86_64).
set -euo pipefail

version=1.32.0
sha256=bb169b7e374731730d2ae406fb39de7be4b315f413a9132efe896261c31bb503
data=${XDG_DATA_HOME:-$HOME/.local/share}/musie
work=$(mktemp -d)
trap 'rm -rf "$work"' EXIT
mkdir -p "$data/lib"

if [[ ! -f $data/lib/libonnxruntime.so ]]; then
  echo "Baixando o ONNX Runtime $version..."
  name=onnxruntime-linux-x64-$version
  curl -fL --progress-bar -o "$work/ort.tgz" \
    "https://github.com/microsoft/onnxruntime/releases/download/v$version/$name.tgz"
  echo "$sha256  $work/ort.tgz" | sha256sum -c --quiet
  tar xzf "$work/ort.tgz" -C "$work"
  cp "$work/$name/lib/libonnxruntime.so.$version" "$data/lib/libonnxruntime.so"
fi

echo "Pronto: $data"

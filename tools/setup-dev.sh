#!/usr/bin/env bash
# Prepara o ONNX Runtime e o modelo na pasta de dados do musie (Linux x86_64).
# O Python é usado só aqui, para converter o modelo.
set -euo pipefail

version=1.32.0
sha256=bb169b7e374731730d2ae406fb39de7be4b315f413a9132efe896261c31bb503
here=$(cd "$(dirname "$0")" && pwd)
data=${XDG_DATA_HOME:-$HOME/.local/share}/musie
work=$(mktemp -d)
trap 'rm -rf "$work"' EXIT
mkdir -p "$data/lib" "$data/models"

if [[ ! -f $data/lib/libonnxruntime.so ]]; then
  echo "Baixando o ONNX Runtime $version..."
  name=onnxruntime-linux-x64-$version
  curl -fL --progress-bar -o "$work/ort.tgz" \
    "https://github.com/microsoft/onnxruntime/releases/download/v$version/$name.tgz"
  echo "$sha256  $work/ort.tgz" | sha256sum -c --quiet
  tar xzf "$work/ort.tgz" -C "$work"
  cp "$work/$name/lib/libonnxruntime.so.$version" "$data/lib/libonnxruntime.so"
fi

if [[ ! -f $data/models/htdemucs.onnx ]]; then
  echo "Convertendo o htdemucs (baixa os pesos do Demucs)..."
  uv venv -q -p 3.12 "$work/venv"
  uv pip install -q -p "$work/venv/bin/python" --index-strategy unsafe-best-match \
    -r "$here/export-models/requirements.txt"
  "$work/venv/bin/python" "$here/export-models/export_htdemucs.py" "$work/htdemucs.onnx"
  mv "$work/htdemucs.onnx" "$data/models/htdemucs.onnx"
fi

echo "Pronto: $data"

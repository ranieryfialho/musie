#!/usr/bin/env bash
# Instala pelo .dmg, abre o aplicativo e confere se ele continua aberto.
set -euo pipefail
volume=$(mktemp -d)
hdiutil attach -nobrowse -readonly -mountpoint "$volume" target/release/bundle/dmg/*.dmg
cp -R "$volume/musie.app" /Applications/
hdiutil detach "$volume"

app=/Applications/musie.app
codesign --verify --deep --strict --verbose=2 "$app"
ls -l "$app/Contents/MacOS" "$app/Contents/Resources"
for file in MacOS/musie-worker Resources/libonnxruntime.dylib; do
  [[ -f $app/Contents/$file ]] || { echo "falta $file no pacote"; exit 1; }
done
"$app/Contents/MacOS/musie-desktop" &
pid=$!
sleep 20
screencapture -x tela.png || true
kill -0 "$pid" || { echo "o aplicativo fechou sozinho"; exit 1; }
kill "$pid"
echo "Aberto por 20 segundos sem erro."

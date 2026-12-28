# Instala o pacote, abre o aplicativo e confere se ele continua aberto.
$ErrorActionPreference = "Stop"
$setup = Get-ChildItem target/release/bundle/nsis/*.exe | Select-Object -First 1
Start-Process $setup.FullName -ArgumentList "/S" -Wait
$folder = "$env:LOCALAPPDATA\musie"
Get-ChildItem $folder | Format-Table Name, Length
foreach ($name in "musie-worker.exe", "onnxruntime.dll", "msvcp140.dll", "vcruntime140.dll") {
    if (-not (Test-Path "$folder\$name")) { throw "falta $name no instalador" }
}
$app = Start-Process "$folder\musie-desktop.exe" -PassThru
Start-Sleep 20
Add-Type -AssemblyName System.Windows.Forms, System.Drawing
$area = [System.Windows.Forms.Screen]::PrimaryScreen.Bounds
$image = New-Object System.Drawing.Bitmap $area.Width, $area.Height
[System.Drawing.Graphics]::FromImage($image).CopyFromScreen($area.Location, [System.Drawing.Point]::Empty, $area.Size)
$image.Save("$PWD\tela.png")
if ($app.HasExited) { throw "o aplicativo fechou sozinho, com código $($app.ExitCode)" }
Stop-Process $app
Write-Host "Aberto por 20 segundos sem erro."

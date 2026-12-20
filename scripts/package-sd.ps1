$ErrorActionPreference = "Stop"
$Root = Split-Path -Parent $PSScriptRoot
$Nro = Join-Path $Root "target/aarch64-skyline-switch/release/libdynamic_menu_bgm.nro"
$Zip = Join-Path $Root "dynamic-menu-bgm-sd.zip"
if (-not (Test-Path $Nro)) {
    Write-Error "missing $Nro; cargo skyline build --release first"
}
$Stage = Join-Path $Root "dist/sd"
$Dest = Join-Path $Stage "atmosphere/contents/01006A800016E000/romfs/skyline/plugins"
$Cfg = Join-Path $Stage "ultimate/dynamic-menu-bgm"
if (Test-Path $Stage) { Remove-Item -Recurse -Force $Stage }
New-Item -ItemType Directory -Force -Path $Dest, $Cfg | Out-Null
Copy-Item $Nro (Join-Path $Dest "libdynamic_menu_bgm.nro")
Copy-Item (Join-Path $Root "examples/sd/ultimate/dynamic-menu-bgm/config.toml") $Cfg
if (Test-Path $Zip) { Remove-Item $Zip }
Compress-Archive -Path (Join-Path $Stage "*") -DestinationPath $Zip
Write-Host "wrote $Zip"

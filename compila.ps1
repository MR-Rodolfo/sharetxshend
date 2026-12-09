# Compila ShareTxShend en Windows. Uso: clic derecho > "Ejecutar con PowerShell"
#   o desde PowerShell:  .\compila.ps1        (agrega -Run para abrirla al terminar)
param([switch]$Run)
$ErrorActionPreference = "Stop"
Set-Location $PSScriptRoot

if (-not (Get-Command cargo -ErrorAction SilentlyContinue)) {
    Write-Host "Rust no esta instalado. Instalando con winget..." -ForegroundColor Yellow
    if (Get-Command winget -ErrorAction SilentlyContinue) {
        winget install --id Rustlang.Rustup -e --accept-source-agreements --accept-package-agreements
        $env:Path += ";$env:USERPROFILE\.cargo\bin"
    }
    if (-not (Get-Command cargo -ErrorAction SilentlyContinue)) {
        Write-Host "Instala Rust desde https://rustup.rs y vuelve a ejecutar este script." -ForegroundColor Red
        exit 1
    }
}

Write-Host "Compilando (la primera vez tarda 1-3 minutos)..." -ForegroundColor Cyan
cargo build --release
if ($LASTEXITCODE -ne 0) { Write-Host "Error al compilar." -ForegroundColor Red; exit 1 }

New-Item -ItemType Directory -Force -Path dist | Out-Null
Copy-Item "target\release\sharetxshend.exe" "dist\sharetxshend.exe" -Force
Write-Host "`nListo: dist\sharetxshend.exe" -ForegroundColor Green
Write-Host "Al abrirla, permite el acceso en el Firewall de Windows (red privada) para que otros dispositivos se conecten."

if ($Run) { & ".\dist\sharetxshend.exe" }

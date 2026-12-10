param([switch]$Run)
$ErrorActionPreference = "Stop"

# Compila ShareTxShend para Windows usando GNU + MSYS2 MinGW64.
# Uso desde PowerShell:
#   powershell -ExecutionPolicy Bypass -File .\compila.ps1
# Opcional:
#   powershell -ExecutionPolicy Bypass -File .\compila.ps1 -Run

Set-Location $PSScriptRoot

# Rutas de Rust y MSYS2 MinGW64 (igual que en el ejemplo de Viking).
$env:PATH = "$env:USERPROFILE\.cargo\bin;C:\msys64\mingw64\bin;" + $env:PATH
$env:CARGO_TARGET_X86_64_PC_WINDOWS_GNU_LINKER = "gcc"

Write-Host "--- Comprobando herramientas ---" -ForegroundColor Cyan

if (-not (Get-Command cargo -ErrorAction SilentlyContinue)) {
    Write-Host "ERROR: No encuentro Cargo. Instala Rust primero." -ForegroundColor Red
    exit 1
}
if (-not (Get-Command rustup -ErrorAction SilentlyContinue)) {
    Write-Host "ERROR: No encuentro rustup." -ForegroundColor Red
    exit 1
}
if (-not (Get-Command gcc -ErrorAction SilentlyContinue)) {
    Write-Host "ERROR: No encuentro gcc en C:\msys64\mingw64\bin." -ForegroundColor Red
    Write-Host "Necesitas tener MSYS2 MinGW64 instalado. No necesitas Visual Studio." -ForegroundColor Yellow
    exit 1
}

gcc --version | Select-Object -First 1
cargo --version

Write-Host "--- Preparando destino GNU ---" -ForegroundColor Cyan
$installed = rustup target list --installed
if ($installed -notcontains "x86_64-pc-windows-gnu") {
    rustup target add x86_64-pc-windows-gnu
    if ($LASTEXITCODE -ne 0) {
        Write-Host "ERROR: No se pudo instalar el destino GNU de Rust." -ForegroundColor Red
        exit 1
    }
}

Write-Host "--- Icono y estilo de Windows (windres) ---" -ForegroundColor Cyan
# Mete el icono y el manifiesto (botones modernos, nitidez con escala) en el .exe.
# Se hace aqui y no en build.rs para no necesitar el linker de Visual Studio.
$env:CARGO_ENCODED_RUSTFLAGS = $null
New-Item -ItemType Directory -Force -Path "target" | Out-Null
$res = Join-Path (Get-Location) "target\app_res.o"
if (Test-Path $res) { Remove-Item $res -Force }
if (Get-Command windres -ErrorAction SilentlyContinue) {
    Push-Location (Join-Path $PSScriptRoot "res")
    windres app.rc -O coff -o $res
    Pop-Location
}
if (Test-Path $res) {
    # Separador 0x1F: asi funciona aunque la ruta tenga espacios.
    $env:CARGO_ENCODED_RUSTFLAGS = "-Clink-arg=$res"
    Write-Host "Icono y estilo listos."
} else {
    Write-Host "AVISO: no encontre windres. Compila igual, pero sin icono y con botones de estilo antiguo." -ForegroundColor Yellow
}

Write-Host "--- Compilando ShareTxShend sin crates externos ---" -ForegroundColor Cyan
cargo build --release --target x86_64-pc-windows-gnu
if ($LASTEXITCODE -ne 0) {
    Write-Host ""
    Write-Host "ERROR: No compilo. Copia el primer error que aparece arriba." -ForegroundColor Red
    exit 1
}

New-Item -ItemType Directory -Force -Path "dist" | Out-Null
$exe = Join-Path (Get-Location) "target\x86_64-pc-windows-gnu\release\sharetxshend.exe"
Copy-Item $exe "dist\sharetxshend.exe" -Force

Write-Host ""
Write-Host "LISTO: $(Join-Path (Get-Location) 'dist\sharetxshend.exe')" -ForegroundColor Green
Write-Host "Abriendo carpeta dist..." -ForegroundColor Cyan
explorer.exe (Join-Path (Get-Location) "dist")

if ($Run) {
    & (Join-Path (Get-Location) "dist\sharetxshend.exe")
}

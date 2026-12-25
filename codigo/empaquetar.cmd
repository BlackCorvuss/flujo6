@echo off
rem Crea ..\Flujo6.exe: la aplicacion con Wireshark dentro.
setlocal
cd /d "%~dp0"
rem Quita del ejecutable las rutas de este equipo.
set "CARGO_TARGET_X86_64_PC_WINDOWS_GNU_RUSTFLAGS=--remap-path-prefix=%~dp0=./"
call "%~dp0cargo-local.cmd" build --release --offline || exit /b 1
if not exist "target\wireshark.tar.zst" (
  "%SystemRoot%\System32\tar.exe" --zstd --options zstd:compression-level=15,zstd:threads=4 -cf "target\wireshark.tar.zst" -C ".wireshark\WiresharkPortable\App" Wireshark || exit /b 1
)
target\release\flujo6.exe empaquetar "target\wireshark.tar.zst" "target\Flujo6.exe" || exit /b 1
move /y "target\Flujo6.exe" "..\Flujo6.exe" >nul || (echo Cierra Flujo6.exe y repite. & exit /b 1)
echo Flujo6.exe creado

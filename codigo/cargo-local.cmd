@echo off
rem Usa el Rust instalado dentro de este proyecto, sin tocar el PATH del sistema.
setlocal
set "RUSTUP_HOME=%~dp0.rust\rustup"
set "CARGO_HOME=%~dp0.rust\cargo"
rem .rust\dlltool\dlltool.exe es llvm-ar: lo necesita rustc para las importaciones de Windows.
set "PATH=%~dp0.rust\dlltool;%PATH%"
"%~dp0.rust\cargo\bin\cargo.exe" %*
exit /b %ERRORLEVEL%

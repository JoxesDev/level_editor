@echo off
rem This file intentionally has no setlocal: its caller keeps the build PATH.
set "PATH=%USERPROFILE%\.cargo\bin;%PATH%"
if not defined RUSTUP_TOOLCHAIN set "RUSTUP_TOOLCHAIN=stable-x86_64-pc-windows-gnu"
where cargo >nul 2>nul
if errorlevel 1 (
    echo No se encontro Cargo. Instala Rust con rustup para compilar el editor. 1>&2
    exit /b 1
)
set "TASK_MINGW_BIN="
for /f "delims=" %%G in ('where gcc.exe 2^>nul') do if exist "%%~dpGdlltool.exe" if exist "%%~dpGas.exe" set "TASK_MINGW_BIN=%%~dpG"
if not defined TASK_MINGW_BIN for /d %%M in ("%LOCALAPPDATA%\Microsoft\WinGet\Packages\BrechtSanders.WinLibs.POSIX.UCRT_*") do if exist "%%~fM\mingw64\bin\dlltool.exe" if exist "%%~fM\mingw64\bin\as.exe" set "TASK_MINGW_BIN=%%~fM\mingw64\bin"
if not defined TASK_MINGW_BIN if exist "C:\msys64\mingw64\bin\dlltool.exe" set "TASK_MINGW_BIN=C:\msys64\mingw64\bin"
if not defined TASK_MINGW_BIN (
    echo No se encontraron dlltool y as. Instala WinLibs o agrega MinGW al PATH. 1>&2
    exit /b 1
)
set "PATH=%TASK_MINGW_BIN%;%PATH%"
rem Prepare the import cache once before Cargo starts concurrent link jobs.
call "%~dp0rust-lld-linker.cmd" -flavor gnu --version >nul
exit /b %errorlevel%

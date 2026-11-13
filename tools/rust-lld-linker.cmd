@echo off
setlocal

set "TASK_RUSTC=rustc"
if exist "%USERPROFILE%\.cargo\bin\rustc.exe" set "TASK_RUSTC=%USERPROFILE%\.cargo\bin\rustc.exe"
if defined RUSTC set "TASK_RUSTC=%RUSTC%"
for /f "usebackq delims=" %%S in (`"%TASK_RUSTC%" --print sysroot`) do set "TASK_SYSROOT=%%S"
set "TASK_LLD=%TASK_SYSROOT%\lib\rustlib\x86_64-pc-windows-gnu\bin\rust-lld.exe"
if not exist "%TASK_LLD%" (
    echo No se encontro rust-lld para x86_64-pc-windows-gnu. 1>&2
    exit /b 1
)

rem The bundled MinGW runtime lacks shlwapi's import library. Cache only that
rem archive, keeping all CRT and other system imports from Rust's sysroot.
for %%D in ("%~dp0..\target\linker-native") do set "TASK_CACHE=%%~fD"
if not exist "%TASK_CACHE%\libshlwapi.a" (
    if not exist "%TASK_CACHE%" mkdir "%TASK_CACHE%"
    call :find_import_library
    if not defined TASK_IMPORTLIB (
        echo No se encontro libshlwapi.a. Instala WinLibs o agrega MinGW al PATH. 1>&2
        exit /b 1
    )
    call :cache_import_library
    if errorlevel 1 exit /b 1
)

"%TASK_LLD%" %* -L"%TASK_CACHE%"
exit /b %errorlevel%

:find_import_library
for /f "delims=" %%L in ('gcc -print-file-name=libshlwapi.a 2^>nul') do if exist "%%L" set "TASK_IMPORTLIB=%%L"
if defined TASK_IMPORTLIB exit /b 0
for /d %%M in ("%LOCALAPPDATA%\Microsoft\WinGet\Packages\BrechtSanders.WinLibs.POSIX.UCRT_*") do if exist "%%~fM\mingw64\x86_64-w64-mingw32\lib\libshlwapi.a" set "TASK_IMPORTLIB=%%~fM\mingw64\x86_64-w64-mingw32\lib\libshlwapi.a"
if defined TASK_IMPORTLIB exit /b 0
if exist "C:\msys64\mingw64\lib\libshlwapi.a" set "TASK_IMPORTLIB=C:\msys64\mingw64\lib\libshlwapi.a"
exit /b 0

:cache_import_library
set "TASK_TEMP=%TASK_CACHE%\libshlwapi.%RANDOM%.%RANDOM%.tmp"
copy /b /y "%TASK_IMPORTLIB%" "%TASK_TEMP%" >nul
if errorlevel 1 exit /b 1
if exist "%TASK_CACHE%\libshlwapi.a" (
    del "%TASK_TEMP%"
    exit /b 0
)
move /y "%TASK_TEMP%" "%TASK_CACHE%\libshlwapi.a" >nul
if exist "%TASK_CACHE%\libshlwapi.a" exit /b 0
exit /b 1

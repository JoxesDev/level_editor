@echo off
setlocal
cd /d "%~dp0"
echo Compilando editor de niveles en modo release...
call "%~dp0tools\cargo.cmd" build --release --package editor_app --bin level_editor
if errorlevel 1 (
    echo.
    echo ========================================================
    echo Error al compilar o preparar el editor de niveles.
    echo Si el editor ya esta abierto, cierra su ventana y vuelve a ejecutar.
    echo El MCP puede seguir conectado; este lanzador no lo recompila.
    echo ========================================================
    pause
    exit /b %errorlevel%
)
if not exist "%~dp0target\release\level_editor.exe" (
    echo.
    echo Error: No se encontro "%~dp0target\release\level_editor.exe"
    pause
    exit /b 1
)
start "" "%~dp0target\release\level_editor.exe" %*

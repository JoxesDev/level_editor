@echo off
setlocal
cd /d "%~dp0.."
call "%~dp0cargo-env.cmd"
if errorlevel 1 exit /b %errorlevel%
call cargo %*
exit /b %errorlevel%

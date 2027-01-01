@echo off
setlocal
set "APP=%~dp0..\target\portable\serialidea-rune.exe"
if not exist "%APP%" (
    echo Build SerialIDEA first with scripts\build-rune.ps1
    pause
    exit /b 1
)
start "" "%APP%" --simulate=all
exit /b %errorlevel%

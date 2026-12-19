@echo off
rem Vice Lights: one click. Finds Python, gets Corsair's package, puts the game script into every
rem runner with VISE (VODKA, larp) and opens the settings page.
setlocal
cd /d "%~dp0"
title Vice Lights

set "PY="
where python >nul 2>nul && python -c "import sys; sys.exit(sys.version_info < (3, 9))" >nul 2>nul && set "PY=python"
if not defined PY where py >nul 2>nul && py -3 -c "import sys; sys.exit(sys.version_info < (3, 9))" >nul 2>nul && set "PY=py -3"
if not defined PY (
    echo Vice Lights needs Python 3.9 or newer.
    echo Get it from https://www.python.org/downloads/ and tick "Add python.exe to PATH" during setup.
    echo Then start install.cmd again.
    pause
    exit /b 1
)

echo Getting Corsair's package for iCUE devices...
%PY% -m pip install --quiet --disable-pip-version-check -r requirements.txt
if errorlevel 1 echo That did not work. Corsair devices stay as they are; everything else works.

echo.
echo Putting the game script into your runners...
%PY% -m vice_lights --install
if errorlevel 1 echo You can add your runner's folder on the settings page.

echo.
echo Starting Vice Lights. Its settings page opens in your browser.
call "%~dp0Vice Lights.cmd"
echo Done. Start "Vice Lights.cmd" whenever you want to play with lights,
echo or switch on "Start with the computer" on the settings page.
timeout /t 8 >nul

@echo off
rem Vice Lights: one click. Finds Python, gets Corsair's package, puts the game script into every
rem runner with VISE (VODKA, larp) and opens the settings page.
setlocal
cd /d "%~dp0"
title Vice Lights

set "PY="
rem The package with Python built in brings its own; nothing has to be installed then.
if exist "%~dp0python\python.exe" set "PY="%~dp0python\python.exe"" & goto :ready
where python >nul 2>nul && python -c "import sys; sys.exit(sys.version_info < (3, 9))" >nul 2>nul && set "PY=python"
if not defined PY where py >nul 2>nul && py -3 -c "import sys; sys.exit(sys.version_info < (3, 9))" >nul 2>nul && set "PY=py -3"
if not defined PY (
    echo Vice Lights needs Python 3.9 or newer.
    echo Get the package "with Python" instead, or install Python from https://www.python.org/downloads/
    echo and tick "Add python.exe to PATH" during setup. Then start install.cmd again.
    pause
    exit /b 1
)

echo Getting Corsair's package for iCUE devices...
%PY% -m pip install --quiet --disable-pip-version-check -r requirements.txt
if errorlevel 1 echo That did not work. Corsair devices stay as they are; everything else works.

:ready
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

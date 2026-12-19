@echo off
rem Starts Vice Lights without a window and opens its settings page.
cd /d "%~dp0"
if exist "%~dp0python\pythonw.exe" (start "" "%~dp0python\pythonw.exe" -m vice_lights & exit /b)
where pythonw >nul 2>nul && (start "" pythonw -m vice_lights & exit /b)
where pyw >nul 2>nul && (start "" pyw -3 -m vice_lights & exit /b)
start "Vice Lights" /min python -m vice_lights

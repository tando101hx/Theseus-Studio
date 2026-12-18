@echo off
rem VIctory Bogdy V2.4: double-click start of the ZIP without the launcher (JUGAR.cmd / PLAY.cmd /
rem PREPARAR.cmd call this). %1 = es | en, %2 = play | prepare.
rem Play: checks PowerShell 7 and the x64 Visual C++ runtime, asks the game folder once and keeps it
rem in game-folder.txt beside victory-amd.exe, then starts scripts\PLAY_AMD.ps1 (reverb bypass on).
rem Prepare: scripts\PREPARE_AMD.ps1 with the same folder and switches (the pipeline cache's identity).
rem No delayed expansion and no parenthesised blocks around paths: folder names may hold ! ( ) &.
setlocal EnableExtensions DisableDelayedExpansion
set "LANG_=%~1"
set "MODE_=%~2"
if /i not "%LANG_%"=="en" set "LANG_=es"
if "%MODE_%"=="" set "MODE_=play"
set "ROOT=%~dp0.."
for %%I in ("%ROOT%") do set "ROOT=%%~fI"
set "FOLDER_FILE=%ROOT%\game-folder.txt"

if not exist "%ROOT%\victory-amd.exe" goto no_exe
if not exist "%ROOT%\D3D12\D3D12Core.dll" goto no_dlls
if not exist "%ROOT%\fsr\amd_fidelityfx_loader_dx12.dll" goto no_dlls

where pwsh.exe >nul 2>nul
if errorlevel 1 goto no_pwsh

reg query "HKLM\SOFTWARE\Microsoft\VisualStudio\14.0\VC\Runtimes\X64" /v Installed >nul 2>nul
if not errorlevel 1 goto vc_ok
reg query "HKLM\SOFTWARE\WOW6432Node\Microsoft\VisualStudio\14.0\VC\Runtimes\X64" /v Installed >nul 2>nul
if errorlevel 1 goto no_vc
:vc_ok

rem Play and prepare pass the same switches, so the first start reuses what PREPARE made.
set "VICTORY_LAUNCHER_SWITCHES=REVERB_BYPASS=1"
if /i "%MODE_%"=="prepare" goto prepare

set "GAMEDIR="
set "ASKED=0"
if exist "%FOLDER_FILE%" set /p GAMEDIR=<"%FOLDER_FILE%"
if defined GAMEDIR if exist "%GAMEDIR%\game_scarlett_master.exe" goto play

:ask
echo.
if "%LANG_%"=="es" echo Carpeta del juego: escribe o arrastra aqui la carpeta que contiene game_scarlett_master.exe y pulsa Enter.
if "%LANG_%"=="en" echo Game folder: type or drag here the folder that contains game_scarlett_master.exe and press Enter.
set "GAMEDIR="
set /p GAMEDIR=^>
set /a ASKED+=1
rem Three empty answers (input closed): give up instead of asking for ever.
if not defined GAMEDIR if %ASKED% GEQ 3 goto no_folder
if not defined GAMEDIR goto ask
set "GAMEDIR=%GAMEDIR:"=%"
if "%GAMEDIR:~-1%"=="\" set "GAMEDIR=%GAMEDIR:~0,-1%"
if exist "%GAMEDIR%\game_scarlett_master.exe" goto save
if "%LANG_%"=="es" echo No se encuentra game_scarlett_master.exe en "%GAMEDIR%".
if "%LANG_%"=="en" echo game_scarlett_master.exe is not in "%GAMEDIR%".
goto ask
:save
rem Quoted, so a folder name with & or ( ) is written as it is (no newline; set /p reads it back).
<nul set /p "=%GAMEDIR%" > "%FOLDER_FILE%"
if "%LANG_%"=="es" echo Guardado en game-folder.txt (borralo para elegir otra carpeta).
if "%LANG_%"=="en" echo Saved in game-folder.txt (delete it to choose another folder).

:play
pwsh.exe -NoProfile -ExecutionPolicy Bypass -File "%ROOT%\scripts\PLAY_AMD.ps1" -GameDirectory "%GAMEDIR%"
set "CODE=%ERRORLEVEL%"
if "%CODE%"=="0" goto end
echo.
if "%LANG_%"=="es" echo El juego termino con el codigo %CODE%. Los registros estan en %LOCALAPPDATA%\VIctoryBogdy\amd-preload-v1\logs
if "%LANG_%"=="en" echo The game ended with code %CODE%. The logs are in %LOCALAPPDATA%\VIctoryBogdy\amd-preload-v1\logs
pause
goto end

:prepare
set "GAMEDIR="
if exist "%FOLDER_FILE%" set /p GAMEDIR=<"%FOLDER_FILE%"
if defined GAMEDIR set "VICTORY_GAME_DIR=%GAMEDIR%"
pwsh.exe -NoProfile -ExecutionPolicy Bypass -File "%ROOT%\scripts\PREPARE_AMD.ps1"
set "CODE=%ERRORLEVEL%"
pause
goto end

:no_folder
if "%LANG_%"=="es" echo No se indico la carpeta del juego.
if "%LANG_%"=="en" echo No game folder was given.
set "CODE=1"
pause
goto end

:no_exe
if "%LANG_%"=="es" echo No se encuentra victory-amd.exe junto a esta carpeta. Descomprime el ZIP completo.
if "%LANG_%"=="en" echo victory-amd.exe was not found. Extract the whole ZIP.
set "CODE=1"
pause
goto end

:no_dlls
if "%LANG_%"=="es" echo Faltan D3D12\D3D12Core.dll o fsr\*.dll. Descomprime el ZIP completo, con sus carpetas.
if "%LANG_%"=="en" echo D3D12\D3D12Core.dll or fsr\*.dll is missing. Extract the whole ZIP with its folders.
set "CODE=1"
pause
goto end

:no_pwsh
if "%LANG_%"=="es" echo Hace falta PowerShell 7 (pwsh). Instalalo con: winget install --id Microsoft.PowerShell
if "%LANG_%"=="es" echo o desde https://aka.ms/powershell-release?tag=stable y vuelve a abrir este archivo.
if "%LANG_%"=="en" echo PowerShell 7 (pwsh) is required. Install it with: winget install --id Microsoft.PowerShell
if "%LANG_%"=="en" echo or from https://aka.ms/powershell-release?tag=stable and open this file again.
set "CODE=1"
pause
goto end

:no_vc
if "%LANG_%"=="es" echo Hace falta Microsoft Visual C++ Redistributable x64. Instalalo con: winget install --id Microsoft.VCRedist.2015+.x64
if "%LANG_%"=="es" echo o desde https://aka.ms/vs/17/release/vc_redist.x64.exe y vuelve a abrir este archivo.
if "%LANG_%"=="en" echo Microsoft Visual C++ Redistributable x64 is required. Install it with: winget install --id Microsoft.VCRedist.2015+.x64
if "%LANG_%"=="en" echo or from https://aka.ms/vs/17/release/vc_redist.x64.exe and open this file again.
set "CODE=1"
pause
goto end

:end
endlocal & exit /b %CODE%

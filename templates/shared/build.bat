@echo off
setlocal
pushd "%~dp0" || exit /b 1
for %%I in ("%CD%") do set "TARGET=%%~nxI"
cd ..
set "SEARCH=%CD%"
set "COMPILER=%ZENITH_COMPILER%"
if defined COMPILER goto build

:find
if exist "%SEARCH%\zenith.exe" set "COMPILER=%SEARCH%\zenith.exe"
if defined COMPILER goto build
for %%I in ("%SEARCH%\..") do set "PARENT=%%~fI"
if /i "%PARENT%"=="%SEARCH%" goto find_on_path
set "SEARCH=%PARENT%"
goto find

:find_on_path
for %%I in (zenith.exe) do set "COMPILER=%%~$PATH:I"
if defined COMPILER goto build
echo Zenith compiler was not found. Set ZENITH_COMPILER to zenith.exe. 1>&2
popd
exit /b 1

:build
"%COMPILER%" build %* -d "%TARGET%" --output-dir "build\%TARGET%"
set "RESULT=%ERRORLEVEL%"
if not "%RESULT%"=="0" goto done
if /i "%TARGET%"=="web" goto done
if not exist "assets\" goto done
xcopy "assets\*" "build\%TARGET%\assets\" /E /I /Q /Y >nul
if errorlevel 2 set "RESULT=%ERRORLEVEL%"

:done
popd
exit /b %RESULT%

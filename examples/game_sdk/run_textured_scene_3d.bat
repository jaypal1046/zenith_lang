@echo off
setlocal
cd /d "%~dp0\..\.."
set "CXX=g++"
if exist "%USERPROFILE%\scoop\apps\gcc\current\bin\g++.exe" (
    set "CXX=%USERPROFILE%\scoop\apps\gcc\current\bin\g++.exe"
    set "PATH=%USERPROFILE%\scoop\apps\gcc\current\bin;%PATH%"
)
if not defined ZENITH_COMPILER set "ZENITH_COMPILER=zenith.exe"
if not exist "%ZENITH_COMPILER%" (
    echo Build the compiler first with quick_build.bat.
    exit /b 1
)
if not exist build mkdir build
set "ENTRY=textured_scene_3d"
if "%~1"=="--interactive" set "ENTRY=interactive_scene_3d"
if "%~1"=="--check-input" set "ENTRY=interactive_scene_3d"
"%ZENITH_COMPILER%" examples/game_sdk/%ENTRY%.zen -target cpp -o build/%ENTRY%.cpp
if errorlevel 1 exit /b 1
set "SOURCE=build\%ENTRY%.cpp"
set "TARGET=build\%ENTRY%.exe"
if "%~1"=="--check-input" (
    set "SOURCE=tests\runtime\test_zen_scene_input.cpp"
    set "TARGET=build\test_zen_scene_input.exe"
)
if "%~1"=="--check" (
    set "SOURCE=tests\runtime\test_zen_scene_render_3d.cpp"
    set "TARGET=build\test_zen_scene_render_3d.exe"
)
"%CXX%" -std=c++17 -O1 -fmax-errors=5 -Iinclude "%SOURCE%" -o "%TARGET%" -lws2_32 -lwinhttp -lopengl32 -lgdi32 -luser32 -lwinmm -lcomctl32
if errorlevel 1 exit /b 1
"%TARGET%"
exit /b %errorlevel%

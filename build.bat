@echo off
setlocal

echo.
echo   +==================================================+
echo   ^|          Building Zenith Compiler               ^|
echo   +==================================================+
echo.

:: Try TDM-GCC first, then scoop gcc, then plain g++
set GCC=
if exist "C:\TDM-GCC-64\bin\g++.exe"                    set GCC=C:\TDM-GCC-64\bin\g++.exe
if not defined GCC if exist "C:\Users\jaypr\scoop\apps\gcc\current\bin\g++.exe" set GCC=C:\Users\jaypr\scoop\apps\gcc\current\bin\g++.exe
if not defined GCC set GCC=g++

echo   Using compiler: %GCC%
echo.

"%GCC%" -O3 -std=c++17 ^
    src/cli/main.cpp ^
    src/compiler/frontend/lexer.cpp ^
    src/compiler/frontend/parser.cpp ^
    src/compiler/frontend/semantic.cpp ^
    src/compiler/frontend/formatter.cpp ^
    src/tooling/lsp/lsp.cpp ^
    src/compiler/backend/codegen.cpp ^
    src/compiler/backend/cpp_expressions.cpp ^
    src/compiler/backend/cpp_classes.cpp ^
    src/compiler/backend/js_codegen.cpp ^
    src/compiler/backend/wasm_codegen.cpp ^
    -I include ^
    -o zenith.exe ^
    -lws2_32 -lwinhttp -lopengl32 -lpthread

if %errorlevel% neq 0 (
    echo [ERROR] Zenith compiler build failed.
    exit /b %errorlevel%
)
echo [OK] Zenith compiler built successfully: zenith.exe
echo.

echo Create a game project with zenith.exe create my_game
echo Run the Windows SDK checks with py scripts/verify_sdk.py
echo.
endlocal

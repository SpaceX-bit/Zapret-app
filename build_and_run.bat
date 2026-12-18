@echo off
chcp 65001 >nul
echo ========================================
echo   Zapret App - Сборка
echo ========================================
echo.

REM Проверяем Rust
where cargo >nul 2>nul
if %errorlevel% neq 0 (
    echo [ОШИБКА] Rust не установлен!
    echo Скачай с https://rustup.rs/
    pause
    exit /b 1
)

echo [1/2] Сборка приложения...
cargo build --release

if %errorlevel% neq 0 (
    echo.
    echo [ОШИБКА] Сборка не удалась!
    pause
    exit /b 1
)

echo.
echo [2/2] Готово!
echo.
echo Исполняемый файл: target\release\zapret-app.exe
echo.
echo Помести папку zapret рядом с exe файлом!
echo.

REM Копируем zapret если есть рядом
if exist "zapret-discord-youtube-2.0.0" (
    echo Найден zapret! Копирую...
    xcopy /E /I /Y "zapret-discord-youtube-2.0.0" "target\release\zapret-discord-youtube-2.0.0"
)

if exist "zapret" (
    echo Найден zapret! Копирую...
    xcopy /E /I /Y "zapret" "target\release\zapret"
)

echo.
echo Запускаю...
target\release\zapret-app.exe

pause

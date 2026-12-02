@echo off
setlocal
if "%~1"=="" (
  echo Usage: run_viewer.bat "F:\xbox_dump\dump_files" [optional-model.glb]
  exit /b 2
)
set "DUMP_DIR=%~1"
if not exist "%DUMP_DIR%" (
  echo Dump folder does not exist: %DUMP_DIR%
  exit /b 2
)
if not "%~2"=="" (
  cargo run --release -- --dump "%DUMP_DIR%" --model "%~2"
) else (
  cargo run --release -- --dump "%DUMP_DIR%"
)
endlocal

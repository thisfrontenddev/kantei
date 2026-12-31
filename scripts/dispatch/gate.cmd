@echo off
rem The gate of the scheduled task "Dispatcher" (T3 Code runs it with cmd.exe
rem before each timed run; exit 0 = run). Same rules as `dispatch.mjs gate`.
cd /d "%~dp0..\.."
bun scripts\dispatch\dispatch.mjs gate

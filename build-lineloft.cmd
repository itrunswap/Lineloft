@echo off
setlocal
python "%~dp0script\lineloft\develop.py" build %*
exit /b %errorlevel%

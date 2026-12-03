@echo off
setlocal
python "%~dp0script\lineloft\develop.py" run %*
exit /b %errorlevel%

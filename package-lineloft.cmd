@echo off
setlocal
python "%~dp0script\lineloft\package.py" %*
exit /b %errorlevel%

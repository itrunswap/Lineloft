@echo off
setlocal
python "%~dp0script\novcode\package.py" %*
exit /b %errorlevel%

@echo off
setlocal
python "%~dp0script\novcode\develop.py" run %*
exit /b %errorlevel%

@echo off
setlocal
python "%~dp0script\novcode\develop.py" build %*
exit /b %errorlevel%

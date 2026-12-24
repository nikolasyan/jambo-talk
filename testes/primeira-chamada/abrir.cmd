@echo off
rem Os dados do teste ficam nesta pasta. O Jambo Talk instalado nao muda.
set "JAMBO_DATA_DIR=%~dp0dados"
start "" "%~dp0jambo-teste.exe"

# Quita Nexo: cierra sus procesos, lo saca del arranque y borra el programa y el acceso.
# Tus perfiles y ajustes se quedan en %APPDATA%\Nexo por si lo vuelves a instalar.
$dest = Join-Path $env:LOCALAPPDATA 'Programs\Nexo'
Get-Process nexo, nexo-agent -ErrorAction SilentlyContinue | Stop-Process -Force
Remove-ItemProperty 'HKCU:\Software\Microsoft\Windows\CurrentVersion\Run' -Name 'Nexo' -ErrorAction SilentlyContinue
Remove-Item (Join-Path ([Environment]::GetFolderPath('Programs')) 'Nexo.lnk') -ErrorAction SilentlyContinue
Start-Sleep -Milliseconds 500
Remove-Item $dest -Recurse -Force -ErrorAction SilentlyContinue
"Nexo desinstalado. Tus ajustes siguen en $env:APPDATA\Nexo"

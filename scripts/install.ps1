# Instala Nexo para este usuario (sin permisos de administrador).
# Copia nexo.exe y nexo-agent.exe a %LOCALAPPDATA%\Programs\Nexo y crea el acceso en el menú Inicio.
# El arranque con Windows lo pone Nexo la primera vez que se abre (se puede quitar en Ajustes).
param([string]$From = "$env:USERPROFILE\HubPC-build\release")
$ErrorActionPreference = 'Stop'
$dest = Join-Path $env:LOCALAPPDATA 'Programs\Nexo'
foreach ($exe in 'nexo.exe', 'nexo-agent.exe') {
    if (-not (Test-Path (Join-Path $From $exe))) { throw "Falta $exe en ${From}: compila con cargo build --release" }
}
Get-Process nexo, nexo-agent -ErrorAction SilentlyContinue | Stop-Process -Force
Start-Sleep -Milliseconds 500
New-Item -ItemType Directory -Force $dest | Out-Null
Copy-Item (Join-Path $From 'nexo.exe'), (Join-Path $From 'nexo-agent.exe') $dest -Force
$lnk = Join-Path ([Environment]::GetFolderPath('Programs')) 'Nexo.lnk'
$sh = New-Object -ComObject WScript.Shell
$s = $sh.CreateShortcut($lnk)
$s.TargetPath = Join-Path $dest 'nexo.exe'
$s.WorkingDirectory = $dest
$s.Description = 'Luces, ajustes y estado de tu PC'
$s.Save()
"Nexo instalado en $dest"

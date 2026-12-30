# Instala (o quita, con -Quitar) el ayudante de las luces de la RAM. Pide permiso de administrador.
# Va en «Archivos de programa» para que solo un administrador pueda cambiarlo, y se abre al iniciar
# sesión con una tarea programada, sin preguntar cada vez. Necesita MSI Center instalado (cerrado).
param([string]$From = "$env:USERPROFILE\HubPC-build\ram-target\i686-pc-windows-msvc\release\nexo-ram.exe", [string]$User = "$env:USERDOMAIN\$env:USERNAME", [switch]$Quitar)
$ErrorActionPreference = 'Stop'
$admin = ([Security.Principal.WindowsPrincipal][Security.Principal.WindowsIdentity]::GetCurrent()).IsInRole([Security.Principal.WindowsBuiltInRole]::Administrator)
if (-not $admin) {
    $a = "-NoProfile -ExecutionPolicy Bypass -File `"$PSCommandPath`" -From `"$From`" -User `"$User`""
    if ($Quitar) { $a += ' -Quitar' }
    $p = Start-Process powershell -Verb RunAs -Wait -PassThru -WindowStyle Hidden -ArgumentList $a
    if ($p.ExitCode -ne 0) { throw "No se ha completado (código $($p.ExitCode))" }
    if ($Quitar) { 'Ayudante de la RAM quitado' } else { 'Ayudante de la RAM instalado' }
    return
}
try {
    $dir = Join-Path $env:ProgramFiles 'Nexo'
    $exe = Join-Path $dir 'nexo-ram.exe'
    $task = 'Nexo - luces de la RAM'
    if (Get-ScheduledTask -TaskName $task -ErrorAction SilentlyContinue) {
        Stop-ScheduledTask -TaskName $task
        Unregister-ScheduledTask -TaskName $task -Confirm:$false
    }
    Get-Process nexo-ram -ErrorAction SilentlyContinue | Stop-Process -Force
    Start-Sleep -Milliseconds 500
    if ($Quitar) {
        if (Test-Path $exe) { Remove-Item $exe -Force }
        if ((Test-Path $dir) -and -not (Get-ChildItem $dir -Force)) { Remove-Item $dir -Force }
        exit 0
    }
    New-Item -ItemType Directory -Force $dir | Out-Null
    Copy-Item $From $exe -Force
    $act = New-ScheduledTaskAction -Execute "`"$exe`"" -WorkingDirectory $dir
    $trg = New-ScheduledTaskTrigger -AtLogOn -User $User
    $who = New-ScheduledTaskPrincipal -UserId $User -LogonType Interactive -RunLevel Highest
    $set = New-ScheduledTaskSettingsSet -AllowStartIfOnBatteries -DontStopIfGoingOnBatteries -ExecutionTimeLimit ([TimeSpan]::Zero) -RestartCount 3 -RestartInterval (New-TimeSpan -Minutes 1) -MultipleInstances IgnoreNew -Priority 5
    Register-ScheduledTask -TaskName $task -Action $act -Trigger $trg -Principal $who -Settings $set -Description 'Pone el color de las RAM cuando Nexo lo pide.' | Out-Null
    Start-ScheduledTask -TaskName $task
    exit 0
} catch {
    "$(Get-Date -Format s) $_" | Out-File (Join-Path $env:ProgramData 'nexo-ram-instalar.txt') -Append
    exit 1
}

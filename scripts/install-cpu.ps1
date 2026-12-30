# Instala (o quita, con -Quitar) el lector de la temperatura del procesador. Pide permiso de administrador.
# Usa la biblioteca y el controlador de AMD que ya están en el PC (Ryzen Master SDK, de MSI Center): no
# instala ninguno. Primero prueba a leer; si no sale una temperatura creíble, no instala nada.
param([string]$From = "$env:USERPROFILE\HubPC-build\release\nexo-cpu.exe", [string]$User = "$env:USERDOMAIN\$env:USERNAME", [switch]$Quitar)
$ErrorActionPreference = 'Stop'
$log = Join-Path $env:ProgramData 'nexo-cpu-instalar.txt'
$admin = ([Security.Principal.WindowsPrincipal][Security.Principal.WindowsIdentity]::GetCurrent()).IsInRole([Security.Principal.WindowsBuiltInRole]::Administrator)
if (-not $admin) {
    $a = "-NoProfile -ExecutionPolicy Bypass -File `"$PSCommandPath`" -From `"$From`" -User `"$User`""
    if ($Quitar) { $a += ' -Quitar' }
    $p = Start-Process powershell -Verb RunAs -Wait -PassThru -WindowStyle Hidden -ArgumentList $a
    if (Test-Path $log) { Get-Content $log -Encoding UTF8 -Tail 14 }
    if ($p.ExitCode -ne 0) { throw "No se ha completado (código $($p.ExitCode))" }
    if ($Quitar) { 'Lector de temperatura quitado' } else { 'Lector de temperatura instalado' }
    return
}
try {
    $dir = Join-Path $env:ProgramFiles 'Nexo'
    $exe = Join-Path $dir 'nexo-cpu.exe'
    $task = 'Nexo - temperatura del procesador'
    if (Get-ScheduledTask -TaskName $task -ErrorAction SilentlyContinue) {
        Stop-ScheduledTask -TaskName $task
        Unregister-ScheduledTask -TaskName $task -Confirm:$false
    }
    Get-Process nexo-cpu -ErrorAction SilentlyContinue | Stop-Process -Force
    Start-Sleep -Milliseconds 500
    if ($Quitar) {
        if (Test-Path $exe) { Remove-Item $exe -Force }
        if ((Test-Path $dir) -and -not (Get-ChildItem $dir -Force)) { Remove-Item $dir -Force }
        exit 0
    }
    foreach ($f in 'Device.dll', 'Platform.dll') {
        $s = Get-AuthenticodeSignature "$env:ProgramFiles\AMD\RyzenMasterSDK\bin\$f"
        if ($s.Status -ne 'Valid' -or $s.SignerCertificate.Subject -notmatch 'Advanced Micro Devices') { throw "$f no lleva la firma de AMD" }
    }
    if ((Get-Service AMDRyzenMasterDriverV29).Status -ne 'Running') { throw 'El controlador de AMD no está en marcha' }
    New-Item -ItemType Directory -Force $dir | Out-Null
    Copy-Item $From $exe -Force
    $p = Start-Process $exe -ArgumentList '--prueba', "`"$log`"" -PassThru
    if (-not $p.WaitForExit(20000)) { $p.Kill(); throw 'La prueba no ha terminado' }
    if (-not (Select-String -Path $log -Pattern 'temperatura: Some' -Quiet)) { Remove-Item $exe -Force; exit 2 }
    $act = New-ScheduledTaskAction -Execute "`"$exe`"" -WorkingDirectory $dir
    $trg = New-ScheduledTaskTrigger -AtLogOn -User $User
    $who = New-ScheduledTaskPrincipal -UserId $User -LogonType Interactive -RunLevel Highest
    $set = New-ScheduledTaskSettingsSet -AllowStartIfOnBatteries -DontStopIfGoingOnBatteries -ExecutionTimeLimit ([TimeSpan]::Zero) -RestartCount 3 -RestartInterval (New-TimeSpan -Minutes 1) -MultipleInstances IgnoreNew -Priority 5
    Register-ScheduledTask -TaskName $task -Action $act -Trigger $trg -Principal $who -Settings $set -Description 'Lee la temperatura del procesador para Nexo.' | Out-Null
    Start-ScheduledTask -TaskName $task
    exit 0
} catch {
    "$(Get-Date -Format s) $_" | Out-File $log -Append -Encoding utf8
    exit 1
}

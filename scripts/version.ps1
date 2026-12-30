# Prepara los archivos de una version: los dos programas, sus huellas y lo que dice CHANGELOG.md.
param([Parameter(Mandatory)][string]$Version, [string]$From = 'target/release', [string]$Out = 'salida')
$ErrorActionPreference = 'Stop'
New-Item -ItemType Directory -Force $Out | Out-Null
$notes = @(); $sum = ''; $in = $false
foreach ($l in Get-Content CHANGELOG.md -Encoding UTF8) {
    if ($l -match '^## (\S+)') { $in = $Matches[1] -eq $Version } elseif ($in -and $l -match '^- (.+)') { $notes += $Matches[1] } elseif ($in -and -not $sum) { $sum = $l.Trim() }
}
if (-not $notes -or -not $sum) { throw "CHANGELOG.md no dice nada de la $Version" }
$q = { param($s) '"' + $s.Replace('\', '\\').Replace('"', '\"') + '"' }
$t = @("version = $(& $q $Version)", "notes = [$(($notes | ForEach-Object { & $q $_ }) -join ', ')]", '', '[sha256]')
foreach ($f in 'nexo.exe', 'nexo-agent.exe') {
    Copy-Item (Join-Path $From $f) $Out
    $t += "$(& $q $f) = $(& $q (Get-FileHash (Join-Path $Out $f) -Algorithm SHA256).Hash.ToLower())"
}
$utf8 = New-Object Text.UTF8Encoding $false
[IO.File]::WriteAllText((Join-Path (Resolve-Path $Out) 'version.toml'), ($t -join "`n") + "`n", $utf8)
[IO.File]::WriteAllText((Join-Path (Resolve-Path $Out) 'notas.md'), "$sum`n`n" + (($notes | ForEach-Object { "- $_" }) -join "`n") + "`n", $utf8)

param([string]$Version = "latest", [string]$BinDir = "$env:LOCALAPPDATA\Claristruct\bin")
$ErrorActionPreference = "Stop"
if ([System.Runtime.InteropServices.RuntimeInformation]::OSArchitecture -ne "X64") { throw "No official installer for this architecture." }
$release = "https://github.com/Annouimo/Claristruct/releases"
if ($Version -eq "latest") { $source = "$release/latest/download" }
else {
    $Version = $Version.TrimStart('v')
    if ($Version -notmatch '^\d+\.\d+\.\d+(-[A-Za-z0-9.-]+)?$') { throw "Invalid version." }
    $source = "$release/download/v$Version"
}
New-Item -ItemType Directory -Force $BinDir | Out-Null
$binary = Join-Path $BinDir "claristruct.exe"
$marker = Join-Path $BinDir ".claristruct-managed"
$signature = "Claristruct official installer v1"
$lock = Join-Path $BinDir ".claristruct-install.lock"
New-Item -ItemType Directory $lock -ErrorAction Stop | Out-Null
$temporary = $null
$keepBackup = $false
try {
    foreach ($item in @($binary,$marker)) {
        if ((Test-Path -LiteralPath $item) -and ((Get-Item -Force -LiteralPath $item).Attributes -band [IO.FileAttributes]::ReparsePoint)) { throw "Refusing to replace a reparse point." }
    }
    if (((Test-Path -LiteralPath $binary) -or (Test-Path -LiteralPath $marker)) -and
        (!(Test-Path -LiteralPath $marker -PathType Leaf) -or (Get-Content -LiteralPath $marker -Raw).TrimEnd() -ne $signature)) { throw "Refusing to replace an unmanaged program." }
    $temporary = Join-Path $BinDir (".claristruct-install-" + [Guid]::NewGuid().ToString("N"))
    New-Item -ItemType Directory $temporary | Out-Null
    $staged = Join-Path $temporary "claristruct.exe"
    $sums = Join-Path $temporary "SHA256SUMS"
    $backup = Join-Path $temporary "previous.exe"
    $asset = "claristruct-x86_64-pc-windows-msvc.exe"
    Invoke-WebRequest -UseBasicParsing "$source/$asset" -OutFile $staged
    Invoke-WebRequest -UseBasicParsing "$source/SHA256SUMS" -OutFile $sums
    $matchesForAsset = @(Get-Content -LiteralPath $sums | Where-Object { $_ -match ('^[0-9a-fA-F]{64}\s+' + [regex]::Escape($asset) + '$') })
    if ($matchesForAsset.Count -ne 1 -or (Get-FileHash -LiteralPath $staged -Algorithm SHA256).Hash -ne ($matchesForAsset[0] -split '\s+')[0]) { throw "Checksum mismatch." }
    $reported = & $staged --version
    if ($LASTEXITCODE -ne 0 -or $reported -notmatch '^claristruct ' -or ($Version -ne "latest" -and $reported -ne "claristruct $Version")) { throw "Downloaded executable failed the version check." }
    if (Test-Path -LiteralPath $binary) { [IO.File]::Replace($staged, $binary, $backup) }
    else { [IO.File]::Move($staged, $binary) }
    try { [IO.File]::WriteAllText($marker, $signature + [Environment]::NewLine) }
    catch {
        if (Test-Path -LiteralPath $backup) {
            try { [IO.File]::Replace($backup, $binary, $null) }
            catch { $keepBackup = $true; Write-Warning "Preserved the previous executable at $backup" }
        } else { [IO.File]::Delete($binary) }
        throw
    }
    Write-Output "Installed $reported at $binary. Add $BinDir to PATH if needed."
}
finally {
    if ($temporary -and (Test-Path -LiteralPath $temporary)) {
        foreach ($file in @($staged,$sums)) { if (Test-Path -LiteralPath $file) { Remove-Item -LiteralPath $file } }
        if (!$keepBackup) {
            if (Test-Path -LiteralPath $backup) { Remove-Item -LiteralPath $backup }
            [IO.Directory]::Delete($temporary)
        }
    }
    [IO.Directory]::Delete($lock)
}

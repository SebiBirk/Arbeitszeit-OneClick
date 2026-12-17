param([Parameter(Mandatory)][string]$Directory)
$ErrorActionPreference = 'Stop'
$directory = (Resolve-Path -LiteralPath $Directory).ProviderPath
$manifest = Join-Path $directory 'SHA256SUMS.txt'
$seen = @{}
$assets = foreach ($line in Get-Content -LiteralPath $manifest) {
    if ($line -notmatch '^([0-9a-f]{64})  ([a-zA-Z0-9][a-zA-Z0-9.-]*)$') {
        throw 'Invalid checksum manifest line'
    }
    $name = $Matches[2]
    if ($seen.ContainsKey($name) -or $name -eq 'SHA256SUMS.txt') { throw 'Duplicate artifact' }
    $seen[$name] = $true
    $file = Join-Path $directory $name
    if ((Get-FileHash -LiteralPath $file -Algorithm SHA256).Hash -ne $Matches[1]) {
        throw "SHA-256 mismatch: $name"
    }
    $file
}
$info = Get-Content -Raw -LiteralPath (Join-Path $directory 'BUILD-INFO.json') | ConvertFrom-Json
if ($info.version -notmatch '^\d+\.\d+\.\d+$') { throw 'Invalid build version' }
$required = @("Arbeitszeit-OneClick-$($info.version)-x64.msi", "Arbeitszeit-Portable-$($info.version)-x64.zip",
    'arbeitszeit.exe', 'THIRD-PARTY-NOTICES.txt', 'SBOM.cdx.json', 'BUILD-INFO.json')
if ($assets.Count -ne $required.Count) { throw 'Unexpected asset count' }
foreach ($name in $required) {
    if (-not $seen.ContainsKey($name)) { throw "Required artifact missing: $name" }
}
$assets
$manifest

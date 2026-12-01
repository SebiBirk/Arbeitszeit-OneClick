param(
    [string]$Toolchain = "",
    [string]$OutputDir = (Join-Path $PSScriptRoot "dist")
)

$ErrorActionPreference = "Stop"
$cargo = Get-Command cargo.exe -ErrorAction SilentlyContinue
if ($null -eq $cargo) {
    $cargo = Get-Command (Join-Path $env:USERPROFILE ".cargo\bin\cargo.exe") -ErrorAction Stop
}

$toolchainArguments = @()
if ($Toolchain) {
    $toolchainArguments += "+$Toolchain"
}
$manifest = Join-Path $PSScriptRoot "Cargo.toml"
& $cargo.Source @toolchainArguments build --release --locked --manifest-path $manifest
if ($LASTEXITCODE -ne 0) {
    throw "Der Rust-Build ist fehlgeschlagen ($LASTEXITCODE)."
}

$binary = Join-Path $PSScriptRoot "target\release\arbeitszeit.exe"
$readme = Join-Path $PSScriptRoot "README-Rust.md"
$null = New-Item -ItemType Directory -Path $OutputDir -Force

$hostLine = & $cargo.Source @toolchainArguments version --verbose |
    Where-Object { $_ -like "host:*" } | Select-Object -First 1
if (-not $hostLine) { throw "Cargo-Host konnte nicht bestimmt werden." }
$target = $hostLine.Substring(5).Trim()
$metadata = & $cargo.Source @toolchainArguments metadata --locked --format-version 1 --filter-platform $target --manifest-path $manifest |
    Out-String
if ($LASTEXITCODE -ne 0) { throw "Cargo-Abhaengigkeiten konnten nicht gelesen werden." }
$dependencies = ($metadata | ConvertFrom-Json).packages |
    Where-Object { $_.source } | Sort-Object name, version
$notices = Join-Path $OutputDir "THIRD-PARTY-NOTICES.txt"
$writer = [IO.StreamWriter]::new($notices, $false, [Text.UTF8Encoding]::new($true))
try {
    $writer.WriteLine("Third-party licenses for Arbeitszeit OneClick")
    foreach ($dependency in $dependencies) {
        $writer.WriteLine()
        $writer.WriteLine("===== $($dependency.name) $($dependency.version) | $($dependency.license) =====")
        $crateDir = Split-Path -Parent $dependency.manifest_path
        $licenseFiles = @(Get-ChildItem -LiteralPath $crateDir -File -Recurse |
            Where-Object Name -Match '^(?:LICENSE|LICENCE|COPYING|NOTICE|OFL|UFL)(?:[-_.]|$)' |
            Select-Object -ExpandProperty FullName)
        if ($dependency.license_file) {
            $licenseFiles += Join-Path $crateDir $dependency.license_file
        }
        foreach ($license in ($licenseFiles | Sort-Object -Unique)) {
            $writer.WriteLine()
            $writer.WriteLine($license.Substring($crateDir.Length + 1))
            $writer.WriteLine([IO.File]::ReadAllText($license))
        }
    }
}
finally { $writer.Dispose() }

$package = Join-Path $OutputDir "Arbeitszeit-Rust-x64.zip"
Compress-Archive -LiteralPath $binary, $readme, $notices -DestinationPath $package -Force
Write-Host $package

$setup = Join-Path $PSScriptRoot "Arbeitszeit-Setup.cmd"
$installer = Join-Path $PSScriptRoot "Install-Arbeitszeit-Rust.ps1"
$icon = Join-Path $PSScriptRoot "Arbeitszeit.ico"
$setupPackage = Join-Path $OutputDir "Arbeitszeit-OneClick.zip"
Compress-Archive -LiteralPath $binary, $readme, $setup, $installer, $icon, $notices -DestinationPath $setupPackage -Force
Write-Host $setupPackage

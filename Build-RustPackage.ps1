param(
    [string]$Toolchain = "",
    [string]$OutputDir = "",
    [string]$WixPath = (Join-Path $PSScriptRoot "target\wix\wix.exe"),
    [string]$VerifiedBinary,
    [string]$SignToolPath,
    [ValidatePattern('^[0-9A-Fa-f]{40}$')][string]$SigningThumbprint,
    [uri]$TimestampUrl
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
$version = [regex]::Match((Get-Content -Raw -LiteralPath $manifest), '(?m)^version = "(\d+\.\d+\.\d+)"\r?$').Groups[1].Value
if (-not $version) { throw 'Cargo-Version fehlt.' }
if (-not $OutputDir) { $OutputDir = Join-Path $PSScriptRoot "dist\$version" }
$OutputDir = [IO.Path]::GetFullPath($OutputDir)
$WixPath = (Resolve-Path -LiteralPath $WixPath).ProviderPath
$wixVersion = & $WixPath --version
if ($LASTEXITCODE -ne 0 -or $wixVersion -notmatch '^5\.0\.2\+') { throw 'WiX 5.0.2 ist erforderlich.' }
if ($SignToolPath -or $SigningThumbprint -or $TimestampUrl) {
    if (-not ($SignToolPath -and $SigningThumbprint -and $TimestampUrl -and
        $TimestampUrl.Scheme -in @('http','https') -and $TimestampUrl.IsAbsoluteUri)) {
        throw 'SignTool, Zertifikatsfingerabdruck und RFC-3161-URL gemeinsam angeben.'
    }
    $SignToolPath = (Resolve-Path -LiteralPath $SignToolPath).ProviderPath
}
function Sign-Artifact([string]$Path) {
    if (-not $SignToolPath) { return }
    & $SignToolPath sign /sha1 $SigningThumbprint /fd SHA256 /tr $TimestampUrl.AbsoluteUri /td SHA256 $Path
    if ($LASTEXITCODE -ne 0) { throw "Signierung oder Zeitstempel fehlgeschlagen: $Path" }
    & $SignToolPath verify /pa /all /tw $Path
    if ($LASTEXITCODE -ne 0) { throw "Signaturpruefung fehlgeschlagen: $Path" }
}

$targetDir = Join-Path $PSScriptRoot "target"
$builtBinary = Join-Path $targetDir "release\arbeitszeit.exe"
if ($VerifiedBinary) {
    if (-not $SignToolPath) { throw 'Ein verifiziertes Binary nur fuer einen Signierlauf uebergeben.' }
    $builtBinary = (Resolve-Path -LiteralPath $VerifiedBinary).ProviderPath
} else {
    & $cargo.Source @toolchainArguments build --release --locked --target-dir $targetDir --manifest-path $manifest
    if ($LASTEXITCODE -ne 0) {
        throw "Der Rust-Build ist fehlgeschlagen ($LASTEXITCODE)."
    }
}

$readme = Join-Path $PSScriptRoot "README-Rust.md"
$null = New-Item -ItemType Directory -Path $OutputDir -Force
$portableStage = Join-Path $OutputDir 'arbeitszeit.exe'
Copy-Item -LiteralPath $builtBinary -Destination $portableStage -Force
Sign-Artifact $portableStage

$hostLine = & $cargo.Source @toolchainArguments version --verbose |
    Where-Object { $_ -like "host:*" } | Select-Object -First 1
if (-not $hostLine) { throw "Cargo-Host konnte nicht bestimmt werden." }
$target = $hostLine.Substring(5).Trim()
if ($target -notin @('x86_64-pc-windows-msvc', 'x86_64-pc-windows-gnu')) {
    throw "Der x64-Windows-Installer unterstuetzt das Build-Ziel $target nicht."
}
$metadata = & $cargo.Source @toolchainArguments metadata --locked --format-version 1 --filter-platform $target --manifest-path $manifest |
    Out-String
if ($LASTEXITCODE -ne 0) { throw "Cargo-Abhaengigkeiten konnten nicht gelesen werden." }
$graph = $metadata | ConvertFrom-Json
$dependencies = $graph.packages |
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

$icon = Join-Path $PSScriptRoot "Arbeitszeit.ico"
$msi = Join-Path $OutputDir "Arbeitszeit-OneClick-$version-x64.msi"
$wxs = Join-Path $PSScriptRoot 'installer\Arbeitszeit.wxs'
& $WixPath build -arch x64 -pdbtype none -d "Version=$version" -d "Executable=$portableStage" -d "Icon=$icon" -d "Notices=$notices" -o $msi $wxs
if ($LASTEXITCODE -ne 0) { throw "MSI-Build fehlgeschlagen ($LASTEXITCODE)." }
Sign-Artifact $msi

$sbom = Join-Path $OutputDir 'SBOM.cdx.json'
$references = @{}
$components = foreach ($dependency in $dependencies) {
    $ref = "pkg:cargo/$($dependency.name)@$($dependency.version)"
    $references[$dependency.id] = $ref
    $component = [ordered]@{
        type = 'library'; name = $dependency.name; version = $dependency.version
        'bom-ref' = $ref; purl = $ref
    }
    if ($dependency.license) { $component.licenses = @(@{ expression = $dependency.license.Replace('/', ' OR ') }) }
    $component
}
$appRef = "pkg:cargo/arbeitszeit@$version"
$references[$graph.resolve.root] = $appRef
$edges = foreach ($node in ($graph.resolve.nodes | Sort-Object { $references[$_.id] })) {
    @{ ref = $references[$node.id]; dependsOn = @($node.dependencies | ForEach-Object { $references[$_] } | Sort-Object -Unique) }
}
[ordered]@{
    bomFormat = 'CycloneDX'; specVersion = '1.6'; version = 1
    metadata = @{ component = @{ type = 'application'; name = 'arbeitszeit'; version = $version; 'bom-ref' = $appRef; purl = $appRef } }
    components = @($components); dependencies = @($edges)
} | ConvertTo-Json -Depth 10 | Set-Content -LiteralPath $sbom -Encoding UTF8

$buildInfo = Join-Path $OutputDir 'BUILD-INFO.json'
$git = (Get-Command git.exe).Source
$revision = & $git -C $PSScriptRoot rev-parse HEAD
if ($LASTEXITCODE -ne 0) { throw 'Git-Revision konnte nicht ermittelt werden.' }
$changes = & $git -C $PSScriptRoot status --porcelain --untracked-files=normal
[ordered]@{
    version = $version; commit = $revision; dirty = [bool]$changes; target = $target
    cargo = (& $cargo.Source @toolchainArguments --version)
    wix = $wixVersion
    lock_sha256 = (Get-FileHash -LiteralPath (Join-Path $PSScriptRoot 'Cargo.lock')).Hash
    authenticode = if ($SignToolPath) { "SIGNED ($SigningThumbprint)" } else { 'UNSIGNED' }
} | ConvertTo-Json | Set-Content -LiteralPath $buildInfo -Encoding UTF8

$package = Join-Path $OutputDir "Arbeitszeit-Portable-$version-x64.zip"
$docs = @('PRIVACY.md', 'ENTERPRISE-DEPLOYMENT.md', 'CODE-SIGNING.md', 'CHANGELOG.md') |
    ForEach-Object { Join-Path $PSScriptRoot $_ }
Compress-Archive -LiteralPath (@($portableStage, $readme, $notices, $sbom, $buildInfo) + $docs) -DestinationPath $package -Force

$assets = @($msi, $package, $portableStage, $notices, $sbom, $buildInfo)
$checksums = Join-Path $OutputDir 'SHA256SUMS.txt'
$assets | Sort-Object | ForEach-Object {
    '{0}  {1}' -f (Get-FileHash -LiteralPath $_ -Algorithm SHA256).Hash.ToLowerInvariant(), (Split-Path -Leaf $_)
} | Set-Content -LiteralPath $checksums -Encoding Ascii
Write-Output ($assets + $checksums)

param(
    [Parameter(Mandatory)][string]$PackageDirectory,
    [Parameter(Mandatory)][string]$WixPath
)
$ErrorActionPreference = 'Stop'
$root = Split-Path -Parent $PSScriptRoot
$WixPath = (Resolve-Path -LiteralPath $WixPath).ProviderPath
$package = (Resolve-Path -LiteralPath $PackageDirectory).ProviderPath
$assets = & "$PSScriptRoot\Test-ReleaseFiles.ps1" -Directory $package
$msi = $assets | Where-Object { $_ -like '*.msi' }
$version = (Get-Content -Raw -LiteralPath (Join-Path $package 'BUILD-INFO.json') | ConvertFrom-Json).version
$app = Join-Path ([Environment]::GetFolderPath('ProgramFiles')) 'Arbeitszeit\arbeitszeit.exe'
$testRoot = Join-Path $root ('target\tests\msi-' + [guid]::NewGuid().ToString('N'))
$null = New-Item -ItemType Directory -Path $testRoot
$installer = Join-Path ([Environment]::SystemDirectory) 'msiexec.exe'
$key = 'HKLM:\SOFTWARE\Arbeitszeit\Installer'
if ((Test-Path -LiteralPath (Split-Path -Parent $app)) -or (Test-Path -LiteralPath $key)) {
    throw 'The destructive MSI lifecycle test requires a machine without an existing Arbeitszeit MSI installation.'
}

function Invoke-Msi([string]$Operation, [string]$PackagePath, [string]$LogName, [int]$Expected = 0) {
    $log = Join-Path $testRoot "$LogName.log"
    $proc = Start-Process -FilePath $installer -ArgumentList "$Operation `"$PackagePath`" /qn /norestart /l*v `"$log`"" -Wait -PassThru
    $code = $proc.ExitCode
    $proc.Dispose()
    if ($code -ne $Expected) { throw "$LogName returned $code, expected $Expected. See $log." }
}

function Invoke-App([string]$Arguments) {
    $proc = Start-Process -FilePath $app -ArgumentList $Arguments -Wait -PassThru
    $code = $proc.ExitCode
    $proc.Dispose()
    if ($code -ne 0) { throw "Arbeitszeit returned $code" }
}

function Assert-Version([string]$Expected) {
    if ((Get-ItemPropertyValue -Path $key -Name Version) -ne $Expected) { throw "Expected installed MSI version $Expected" }
    if ((Get-FileHash -LiteralPath $app).Hash -ne (Get-FileHash -LiteralPath (Join-Path $package 'arbeitszeit.exe')).Hash) {
        throw 'Installed EXE digest mismatch'
    }
}

$source = Join-Path $testRoot 'old-data'
$data = Join-Path $testRoot 'current-data'
$null = New-Item -ItemType Directory -Path $source
$oldCsv = Join-Path $source 'Arbeitszeiten.csv'
Set-Content -LiteralPath $oldCsv -Encoding UTF8 -Value @('Datum;Start;Ende;Brutto;Netto;Notiz', '2025-01-03;08:00:00;09:00:00;01:00:00;01:00:00;Test')
$digest = (Get-FileHash -LiteralPath $oldCsv).Hash
$oldVersion = '2.1.99'
$old = Join-Path $testRoot 'previous.msi'
$failed = Join-Path $testRoot 'rollback.msi'
$wxs = Join-Path $root 'installer\Arbeitszeit.wxs'
$fixture = Join-Path $testRoot 'rollback.wxs'
$sourceXml = Get-Content -Raw -LiteralPath $wxs
$sourceXml.Replace('</Package>', @'
    <CustomAction Id="TestRollback" Error="Arbeitszeit intentional test rollback" />
    <InstallExecuteSequence>
      <Custom Action="TestRollback" Before="InstallFinalize" Condition="NOT Installed" />
    </InstallExecuteSequence>
  </Package>
'@) | Set-Content -LiteralPath $fixture -Encoding UTF8

$payload = Join-Path $package 'arbeitszeit.exe'
$icon = Join-Path $root 'Arbeitszeit.ico'
$notice = Join-Path $package 'THIRD-PARTY-NOTICES.txt'
$buildArgs = @('build', '-arch', 'x64', '-pdbtype', 'none', '-d', "Executable=$payload", '-d', "Icon=$icon", '-d', "Notices=$notice")
& $WixPath @buildArgs -d "Version=$oldVersion" -o $old $wxs
if ($LASTEXITCODE) { throw 'Previous MSI fixture build failed' }
& $WixPath @buildArgs -d 'Version=2.2.99' -o $failed $fixture
if ($LASTEXITCODE) { throw 'Rollback MSI fixture build failed' }

$current = $null
try {
    Invoke-Msi '/i' $old 'install'
    $current = $old
    Assert-Version $oldVersion
    Invoke-App "--managed --data-dir `"$data`" --import-dir `"$source`" --import-only"
    Invoke-App "--managed --data-dir `"$data`" --check-data"

    Invoke-Msi '/i' $msi 'upgrade'
    $current = $msi
    Assert-Version $version
    Invoke-Msi '/i' $failed 'rollback' 1603
    if (-not (Select-String -LiteralPath (Join-Path $testRoot 'rollback.log') -SimpleMatch 'Arbeitszeit intentional test rollback' -Quiet)) {
        throw 'The rollback fixture did not reach its intentional failure'
    }
    Assert-Version $version
    Invoke-App "--managed --data-dir `"$data`" --check-data"
    Invoke-Msi '/x' $msi 'uninstall'
    $current = $null
    if ((Test-Path -LiteralPath $app) -or (Test-Path -LiteralPath $key)) { throw 'MSI left installed program state' }
    if ((Get-FileHash -LiteralPath (Join-Path $data 'Arbeitszeiten.csv')).Hash -ne $digest -or
        (Get-FileHash -LiteralPath $oldCsv).Hash -ne $digest) { throw 'Existing time data changed' }
    Write-Output 'MSI installation, import, upgrade, rollback and uninstall passed.'
} finally {
    if ($current) { Invoke-Msi '/x' $current 'cleanup' }
}

[CmdletBinding(DefaultParameterSetName = "Publisher")]
param(
    [Parameter(Mandatory)][string]$Path,
    [Parameter(Mandatory, ParameterSetName = "Publisher")]
    [ValidatePattern('^[0-9A-Fa-f]{40}$')][string]$PublisherThumbprint,
    [Parameter(Mandatory, ParameterSetName = "Digest")]
    [ValidatePattern('^[0-9A-Fa-f]{64}$')][string]$TrustedSha256,
    [switch]$Install
)

$ErrorActionPreference = 'Stop'
$file = Get-Item -LiteralPath $Path
if ($file.PSIsContainer -or ($file.Attributes -band [IO.FileAttributes]::ReparsePoint)) {
    throw "Eine regulaere lokale Datei ist erforderlich."
}
if ($Install -and $file.Extension -ne '.msi') { throw 'Installation erfordert ein MSI.' }
$root = [IO.Path]::GetPathRoot($file.FullName)
if ($root -notmatch '^[A-Za-z]:\\$' -or
    [IO.DriveInfo]::new($root).DriveType -notin @('Fixed', 'Removable', 'Ram')) {
    throw 'Die Datei muss auf einem lokalen Laufwerk liegen.'
}
for ($parent = $file.Directory; $null -ne $parent; $parent = $parent.Parent) {
    if ($parent.Attributes -band [IO.FileAttributes]::ReparsePoint) {
        throw 'Bereitstellungspfade duerfen keine Reparse Points enthalten.'
    }
}
$handle = [IO.File]::Open($file.FullName, 'Open', 'Read', 'Read')
try {
    if ($PSCmdlet.ParameterSetName -eq 'Publisher') {
        $signature = Get-AuthenticodeSignature -LiteralPath $file.FullName
        if ($signature.Status -ne 'Valid' -or $signature.SignerCertificate.Thumbprint -ne $PublisherThumbprint -or
            -not $signature.TimeStamperCertificate) {
            throw 'Die Windows-Signatur, der Zeitstempel oder der freigegebene Herausgeber ist ungueltig.'
        }
    } elseif ((Get-FileHash -InputStream $handle -Algorithm SHA256).Hash -ne $TrustedSha256) {
        throw 'Die Datei stimmt nicht mit dem vertrauenswuerdigen SHA-256-Wert ueberein.'
    }
    if ($Install) {
        $installer = Join-Path ([Environment]::SystemDirectory) 'msiexec.exe'
        $process = Start-Process -FilePath $installer -ArgumentList ('/i "{0}" /qn /norestart' -f $file.FullName) -Wait -PassThru
        $code = $process.ExitCode
        $process.Dispose()
        if ($code -notin @(0, 3010)) { throw "Windows Installer meldet Fehler $code." }
        Write-Output "Windows Installer: $code"
    } else {
        Write-Output "Integritaet bestaetigt."
    }
} finally {
    $handle.Dispose()
}

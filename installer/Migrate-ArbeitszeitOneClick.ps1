[CmdletBinding(SupportsShouldProcess)]
param()

$ErrorActionPreference = 'Stop'
$local = [Environment]::GetFolderPath('LocalApplicationData')
$legacyProgram = Join-Path $local 'Programs\Arbeitszeit'
$configuration = Join-Path $legacyProgram 'installation.json'
$program = Join-Path ([Environment]::GetFolderPath('ProgramFiles')) 'Arbeitszeit\arbeitszeit.exe'
$files = @('Arbeitszeiten.csv', 'Arbeitszeit_Taetigkeiten.csv', 'state.json', 'state.json.bak',
    'settings.json', 'taetigkeiten.json', 'todos.json', 'control.json', 'notification.json', 'notification-state.json')

function Assert-LocalPath([string]$Path) {
    if ($Path -notmatch '^[A-Za-z]:\\' -or $Path.Substring(2).Contains(':')) { throw 'Ein lokaler Pfad ist erforderlich.' }
    $itemPath = [IO.Path]::GetFullPath($Path)
    if ([IO.DriveInfo]::new([IO.Path]::GetPathRoot($itemPath)).DriveType -notin @('Fixed', 'Removable', 'Ram')) {
        throw 'Das Laufwerk muss lokal sein.'
    }
    while ($itemPath) {
        if (Test-Path -LiteralPath $itemPath) {
            $item = Get-Item -LiteralPath $itemPath -Force
            if ($item.Attributes -band [IO.FileAttributes]::ReparsePoint) { throw 'Umgeleiteter Pfad.' }
        }
        $itemPath = [IO.Path]::GetDirectoryName($itemPath)
    }
}

Assert-LocalPath $configuration
Assert-LocalPath $program
if (-not (Test-Path -LiteralPath $configuration -PathType Leaf)) {
    throw 'Keine OneClick-Installation mit installation.json im aktuellen Profil gefunden.'
}
if (-not (Test-Path -LiteralPath $program -PathType Leaf)) { throw 'Zuerst das verifizierte Arbeitszeit-MSI installieren.' }
$previous = Get-Content -Raw -LiteralPath $configuration | ConvertFrom-Json
$pattern = '^' + [regex]::Escape($legacyProgram) + '\\app-[0-9a-f]{16}\\arbeitszeit\.exe$'
if ($previous.Executable -notmatch $pattern) { throw 'Ungueltige 2.1-Programminformation.' }
Assert-LocalPath $previous.Executable
Assert-LocalPath $previous.DataDir
if (-not (Test-Path -LiteralPath $previous.DataDir -PathType Container)) { throw 'Der vorhandene Datenordner fehlt.' }
if (Get-Process -Name arbeitszeit,ArbeitszeitTracker,ArbeitszeitAnzeige -ErrorAction SilentlyContinue) {
    throw 'Arbeitszeit im Infobereich mit "Erfassung und Anzeige beenden" beenden und erneut ausfuehren.'
}
$runKey = 'HKCU:\Software\Microsoft\Windows\CurrentVersion\Run'
$runNames = @('ArbeitszeitOneClick', 'ArbeitszeitRust')
$oldValues = @{}
$registry = Get-Item -LiteralPath $runKey -ErrorAction SilentlyContinue
foreach ($name in $runNames) {
    if ($registry -and $name -in $registry.GetValueNames()) {
        $value = $registry.GetValue($name, $null, [Microsoft.Win32.RegistryValueOptions]::DoNotExpandEnvironmentNames)
        if ($value -is [string] -and $value -match '^"([^"]+)"\s' -and
            ($Matches[1] -eq $previous.Executable -or $Matches[1] -match $pattern)) {
            $oldValues[$name] = $value
        } else {
            throw "Der Autostarteintrag $name verweist auf einen anderen Installationspfad."
        }
    }
}
$backupRoot = Join-Path $local 'Arbeitszeit-Backups'
$backup = Join-Path $backupRoot ('Vor-MSI-' + [guid]::NewGuid().ToString('N'))
Assert-LocalPath $backup
if (-not $PSCmdlet.ShouldProcess('Arbeitszeit 2.1 im aktuellen Profil', 'Daten sichern und alte Startpunkte umstellen')) {
    return
}

$check = Start-Process -FilePath $program -ArgumentList '--managed --check-data' -PassThru -Wait
try {
    if ($check.ExitCode) { throw 'Die neue Anwendung konnte den bestehenden Datenordner nicht lesen.' }
} finally {
    $check.Dispose()
}

$null = New-Item -Path $backup -ItemType Directory
foreach ($name in $files) {
    $file = Join-Path $previous.DataDir $name
    Assert-LocalPath $file
    if (Test-Path -LiteralPath $file -PathType Leaf) {
        $copy = Join-Path $backup $name
        Copy-Item -LiteralPath $file -Destination $copy
        if ((Get-FileHash -LiteralPath $file).Hash -ne (Get-FileHash -LiteralPath $copy).Hash) {
            throw 'Die Datensicherung stimmt nicht mit der Quelle ueberein.'
        }
    }
}
Copy-Item -LiteralPath $configuration -Destination (Join-Path $backup 'installation.json')
$shell = New-Object -ComObject WScript.Shell
$shortcuts = @(
    (Join-Path ([Environment]::GetFolderPath('DesktopDirectory')) 'Arbeitszeit.lnk'),
    (Join-Path ([Environment]::GetFolderPath('Programs')) 'Arbeitszeit\Arbeitszeit.lnk')
)
$changed = @()
try {
    foreach ($link in $shortcuts) {
        Assert-LocalPath $link
        if (Test-Path -LiteralPath $link -PathType Leaf) {
            $shortcut = $shell.CreateShortcut($link)
            if ($shortcut.TargetPath -ne $previous.Executable) { continue }
            $saved = Join-Path $backup ("shortcut-" + $changed.Count + ".lnk")
            Copy-Item -LiteralPath $link -Destination $saved
            $changed += @{ Link = $link; Backup = $saved }
            $shortcut.TargetPath = $program
            $shortcut.Arguments = '--managed'
            $shortcut.WorkingDirectory = Split-Path -Parent $program
            $shortcut.IconLocation = ''
            $shortcut.Save()
        }
    }
    foreach ($name in $oldValues.Keys) {
        Remove-ItemProperty -LiteralPath $runKey -Name $name
    }
    @{ event = 'legacy_migration_completed'; timestamp_utc = [DateTime]::UtcNow.ToString('o'); version = '2.2.0' } |
        ConvertTo-Json -Compress | Set-Content -LiteralPath (Join-Path $backup 'migration.jsonl') -Encoding UTF8
} catch {
    foreach ($name in $oldValues.Keys) { Set-ItemProperty -LiteralPath $runKey -Name $name -Value $oldValues[$name] }
    foreach ($item in $changed) { Copy-Item -LiteralPath $item.Backup -Destination $item.Link -Force }
    throw
}
Write-Output "Datensicherung: $backup"

param([string]$Package = (Join-Path (Split-Path -Parent $PSScriptRoot) "dist\Arbeitszeit-OneClick.zip"))

$ErrorActionPreference = "Stop"
$temp = [IO.Path]::GetFullPath([IO.Path]::GetTempPath())
$id = [guid]::NewGuid().ToString("N")
$root = [IO.Path]::GetFullPath((Join-Path $temp "ArbeitszeitSetupTest-$id"))
if (-not $root.StartsWith($temp, [StringComparison]::OrdinalIgnoreCase)) { throw "Ungueltiger Testpfad." }

$currentLocal = $env:LOCALAPPDATA
$currentRoaming = $env:APPDATA
$testKey = "HKCU:\Software\ArbeitszeitSetupTest-$id"
$taskNames = @("ArbeitszeitTest-Erfassung-$id", "ArbeitszeitTest-Anzeige-$id")
$packageDir = Join-Path $root "OneClick Paket"
$fixtureDir = Join-Path $root "Bisherige Installation"
$legacyScripts = Join-Path $root "Alter Programmordner"
$installerPath = Join-Path $packageDir "Install-Arbeitszeit-Rust.ps1"
$taskDirectory = "\"

function Assert-Test {
    param([bool]$Condition, [string]$Description)
    if (-not $Condition) { throw $Description }
}

function Set-TestProfile {
    param([string]$Profile)
    $env:LOCALAPPDATA = Join-Path $root "$Profile\Local"
    $env:APPDATA = Join-Path $root "$Profile\Roaming"
    New-Item -ItemType Directory -Path $env:LOCALAPPDATA, $env:APPDATA -Force | Out-Null
}

function Invoke-TestSetup {
    param([string]$Folder, [switch]$ExpectFailure)
    $arguments = @("-NoProfile", "-ExecutionPolicy", "Bypass", "-File", $installerPath, "-NoDesktopShortcut")
    if ($Folder) { $arguments += @("-DataDir", $Folder) }
    & powershell.exe @arguments
    if ($ExpectFailure) {
        Assert-Test ($LASTEXITCODE -ne 0) "Ein absichtlich blockierter Setup-Schritt wurde nicht als Fehler erkannt."
    }
    else {
        Assert-Test ($LASTEXITCODE -eq 0) "Das Installationsprogramm meldet einen Fehler."
    }
}

function Assert-Installation {
    param([string]$Folder)
    $config = Get-Content -LiteralPath (Join-Path $env:LOCALAPPDATA "Programs\Arbeitszeit\installation.json") -Raw | ConvertFrom-Json
    Assert-Test ($config.DataDir -eq $Folder) "Der gewaehlte Datenordner wurde nicht beibehalten."
    $command = Get-ItemPropertyValue -LiteralPath $testKey -Name "ArbeitszeitOneClick"
    $expectedCommand = '"' + $config.Executable + '" --installed --data-dir "' + $Folder + '" --tray'
    Assert-Test ($command -eq $expectedCommand) "Der Autostart zeigt nicht auf die installierte EXE und ihre Daten."
    Assert-Test (Test-Path -LiteralPath $config.Executable -PathType Leaf) "Die installierte EXE fehlt."
    $link = Join-Path $env:APPDATA "Microsoft\Windows\Start Menu\Programs\Arbeitszeit\Arbeitszeit.lnk"
    Assert-Test (Test-Path -LiteralPath $link -PathType Leaf) "Die Startmenue-Verknuepfung fehlt."
    $shell = New-Object -ComObject WScript.Shell
    $shortcut = $shell.CreateShortcut($link)
    Assert-Test ($shortcut.TargetPath -eq $config.Executable -and $shortcut.Arguments -like "*--installed*") "Die Startmenue-Verknuepfung zeigt falsch."

    $statePath = Join-Path $Folder "state.json"
    for ($poll = 0; $poll -lt 20 -and -not (Test-Path -LiteralPath $statePath); $poll++) {
        Start-Sleep -Milliseconds 250
    }
    Assert-Test (Test-Path -LiteralPath $statePath -PathType Leaf) "Der neue Tracker hat keinen Zustand gespeichert."
    $state = Get-Content -LiteralPath $statePath -Raw | ConvertFrom-Json
    Assert-Test ([bool]$state.LastTimestamp) "Der Zustand ist unter PowerShell 5.1 nicht lesbar."
}

try {
    New-Item -ItemType Directory -Path $root, $fixtureDir, $legacyScripts -Force | Out-Null
    Expand-Archive -LiteralPath $Package -DestinationPath $packageDir
    $installer = [IO.File]::ReadAllText($installerPath)
    $installer = $installer.Replace('HKCU:\Software\Microsoft\Windows\CurrentVersion\Run', $testKey).
        Replace("Arbeitszeit-Erfassung", $taskNames[0]).Replace("Arbeitszeit-Anzeige", $taskNames[1])
    [IO.File]::WriteAllText($installerPath, $installer, [Text.UTF8Encoding]::new($true))
    New-Item -Path $testKey -Force | Out-Null

    Set-TestProfile "Erstinstallation"
    $fresh = Join-Path $root "Neuer Datenordner"
    Invoke-TestSetup -Folder $fresh
    Assert-Installation $fresh

    $dailyFile = Join-Path $fixtureDir "Arbeitszeiten.csv"
    $entryFile = Join-Path $fixtureDir "Arbeitszeit_Taetigkeiten.csv"
    [PSCustomObject]@{ Datum = "27.08.2026"; Start = "08:00:00"; Ende = "16:30:00"; Netto = "08:00:00"; Alte_Spalte = "bleibt" } |
        Export-Csv -LiteralPath $dailyFile -Delimiter ";" -Encoding UTF8 -NoTypeInformation
    [PSCustomObject]@{ Id = "123"; Datum = "2026-08-27"; ErfasstAm = "2026-08-27T13:00:00"; Stunden = "1,25"; Projekt = "4711"; Beschreibung = [string]([char]0xFC) } |
        Export-Csv -LiteralPath $entryFile -Delimiter ";" -Encoding UTF8 -NoTypeInformation
    $fixtureHashes = @(Get-FileHash -LiteralPath $dailyFile, $entryFile | Select-Object -ExpandProperty Hash)

    $account = [Security.Principal.WindowsIdentity]::GetCurrent().Name
    foreach ($index in 0..1) {
        $scriptName = if ($index -eq 0) { "Arbeitszeit.ps1" } else { "ArbeitszeitAnzeige.ps1" }
        $source = Join-Path $legacyScripts $scriptName
        'param([string]$BaseDir); Start-Sleep -Seconds 90' | Set-Content -LiteralPath $source -Encoding UTF8
        $arguments = '-NoProfile -ExecutionPolicy Bypass -WindowStyle Hidden -File "' + $source + '" -BaseDir "' + $fixtureDir + '"'
        $action = New-ScheduledTaskAction -Execute (Join-Path $PSHOME "powershell.exe") -Argument $arguments
        $trigger = New-ScheduledTaskTrigger -AtLogOn -User $account
        Register-ScheduledTask -TaskName $taskNames[$index] -TaskPath $taskDirectory -Action $action -Trigger $trigger -User $account | Out-Null
        Start-ScheduledTask -TaskName $taskNames[$index] -TaskPath $taskDirectory
    }

    Set-TestProfile "Fehlerfall"
    $env:APPDATA = Join-Path $root "Blockierter Pfad"
    [IO.File]::WriteAllText($env:APPDATA, "Verknuepfung kann hier nicht angelegt werden")
    $beforeFailure = Get-ItemPropertyValue -LiteralPath $testKey -Name "ArbeitszeitOneClick"
    Invoke-TestSetup -ExpectFailure
    Assert-Test ((Get-ItemPropertyValue -LiteralPath $testKey -Name "ArbeitszeitOneClick") -eq $beforeFailure) "Der vorherige Autostart wurde nach einem Fehler nicht wiederhergestellt."
    foreach ($name in $taskNames) {
        $task = Get-ScheduledTask -TaskName $name -TaskPath $taskDirectory
        Assert-Test $task.Settings.Enabled "Eine bisherige Aufgabe wurde nach einem fehlgeschlagenen Setup nicht wieder aktiviert."
    }

    Set-TestProfile "Upgrade"
    Invoke-TestSetup
    Assert-Installation $fixtureDir
    foreach ($name in $taskNames) {
        $task = Get-ScheduledTask -TaskName $name -TaskPath $taskDirectory
        Assert-Test (-not $task.Settings.Enabled) "Eine bisherige Aufgabe ist noch aktiviert."
    }
    $backupRoot = Join-Path $env:LOCALAPPDATA "Arbeitszeit-Backups"
    $backup = Get-ChildItem -LiteralPath $backupRoot -Directory | Select-Object -First 1
    $backupFiles = @("Arbeitszeiten.csv", "Arbeitszeit_Taetigkeiten.csv" | ForEach-Object { Join-Path $backup.FullName $_ })
    $backupHashes = @(Get-FileHash -LiteralPath $backupFiles | Select-Object -ExpandProperty Hash)
    Assert-Test (-not (Compare-Object $fixtureHashes $backupHashes)) "Die Datensicherung stimmt nicht mit den Altdateien ueberein."
    $legacy = Import-Csv -LiteralPath $dailyFile -Delimiter ";" | Where-Object Datum -eq "27.08.2026"
    Assert-Test ($legacy.Alte_Spalte -eq "bleibt") "Die alte Tageszeile oder Zusatzspalte fehlt."
    $activity = Import-Csv -LiteralPath $entryFile -Delimiter ";" | Where-Object Id -eq "123"
    Assert-Test ($activity.Stunden -eq "1,25" -and $activity.Beschreibung -eq [string]([char]0xFC)) "Alter Taetigkeitseintrag oder Zeichensatz stimmen nicht."

    Invoke-TestSetup
    Assert-Installation $fixtureDir
    Write-Host "Erstinstallation, Upgrade, erneutes Setup und Wiederherstellung erfolgreich."
}
finally {
    $env:LOCALAPPDATA = $currentLocal
    $env:APPDATA = $currentRoaming
    foreach ($name in $taskNames) {
        Stop-ScheduledTask -TaskName $name -TaskPath $taskDirectory -ErrorAction SilentlyContinue
        Unregister-ScheduledTask -TaskName $name -TaskPath $taskDirectory -Confirm:$false -ErrorAction SilentlyContinue
    }
    Get-Process -Name "arbeitszeit" -ErrorAction SilentlyContinue |
        Where-Object { $_.Path -and $_.Path.StartsWith($root + '\', [StringComparison]::OrdinalIgnoreCase) } |
        Stop-Process -Force -ErrorAction SilentlyContinue
    Remove-Item -LiteralPath $testKey -ErrorAction SilentlyContinue
    if ((Test-Path -LiteralPath $root) -and (Get-Item -LiteralPath $root).FullName.StartsWith($temp, [StringComparison]::OrdinalIgnoreCase)) {
        Remove-Item -LiteralPath $root -Recurse -Force -ErrorAction SilentlyContinue
    }
}

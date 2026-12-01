param(
    [string]$DataDir = "",
    [switch]$NoDesktopShortcut
)

$ErrorActionPreference = "Stop"
$runKey = "HKCU:\Software\Microsoft\Windows\CurrentVersion\Run"
$runName = "ArbeitszeitOneClick"
$previewRunName = "ArbeitszeitRust"
$programDir = Join-Path $env:LOCALAPPDATA "Programs\Arbeitszeit"
$installFile = Join-Path $programDir "installation.json"
$legacyTaskNames = @("Arbeitszeit-Erfassung", "Arbeitszeit-Anzeige")
$dataFiles = @(
    "Arbeitszeiten.csv", "Arbeitszeit_Taetigkeiten.csv", "taetigkeiten.json", "todos.json", "settings.json",
    "state.json", "state.json.bak", "control.json", "notification.json", "notification-state.json"
)
$legacyProgramFiles = @(
    "ArbeitszeitTracker.exe", "ArbeitszeitAnzeige.exe", "Arbeitszeit.ps1", "ArbeitszeitAnzeige.ps1",
    "ArbeitszeitAnzeige.hta", "ArbeitszeitSettings.ps1", "ArbeitszeitTrackerHost.cs", "ArbeitszeitAnzeigeHost.cs",
    "Install-Arbeitszeit.ps1", "Install-ArbeitszeitTask.ps1", "Install-Arbeitszeit-OneClick.ps1",
    "Arbeitszeit-Setup.cmd", "Start-Arbeitszeit.vbs", "Start-ArbeitszeitAnzeige.vbs", "Arbeitszeit.ico"
)

function Get-AbsoluteDirectory {
    param([string]$Path)
    if ($Path) {
        return [IO.Path]::GetFullPath([Environment]::ExpandEnvironmentVariables($Path))
    }
}

function Get-LegacyTaskLocation {
    param($Task)

    foreach ($action in $Task.Actions) {
        $execute = ([string]$action.Execute).Trim('"')
        $arguments = [string]$action.Arguments
        $directHost = [IO.Path]::IsPathRooted($execute) -and
            [IO.Path]::GetFileName($execute) -in @("ArbeitszeitTracker.exe", "ArbeitszeitAnzeige.exe")
        $script = [regex]::Match($arguments, '(?i)(?:"(?<script>[A-Z]:\\[^"]*\\Arbeitszeit(?:Anzeige)?\.(?:ps1|hta))"|(?<script>[A-Z]:\\[^\s]*\\Arbeitszeit(?:Anzeige)?\.(?:ps1|hta))(?:\s|$))')
        if ($directHost -or $script.Success) {
            $executable = if ($directHost) { $execute } else { $script.Groups["script"].Value }
            $appDirectory = Get-AbsoluteDirectory ([IO.Path]::GetDirectoryName($executable))
            $baseArg = [regex]::Match($arguments, '(?i)(?:^|\s)-BaseDir\s+(?:"(?<dir>[^"]+)"|(?<dir>\S+))')
            return [PSCustomObject]@{
                Directory = if ($baseArg.Success) { Get-AbsoluteDirectory $baseArg.Groups["dir"].Value } else { $appDirectory }
                ProgramDirectory = $appDirectory
            }
        }
    }
}

function Get-LegacyTasks {
    $account = [Security.Principal.WindowsIdentity]::GetCurrent()
    foreach ($taskName in $legacyTaskNames) {
        $tasks = @(Get-ScheduledTask -TaskName $taskName -TaskPath "\" -ErrorAction SilentlyContinue)
        foreach ($task in $tasks) {
            $owner = [string]$task.Principal.UserId
            if ($owner -notin @($account.Name, $account.User.Value, $env:USERNAME)) {
                continue
            }
            $location = Get-LegacyTaskLocation $task
            if ($location) {
                [PSCustomObject]@{
                    Name = $task.TaskName
                    Path = $task.TaskPath
                    Directory = $location.Directory
                    ProgramDirectory = $location.ProgramDirectory
                    Enabled = [bool]$task.Settings.Enabled
                    Running = ($task.State -eq "Running")
                    Xml = Export-ScheduledTask -TaskName $task.TaskName -TaskPath $task.TaskPath
                }
            }
        }
    }
}

function Get-LegacyProgramDirectories {
    param([string]$Selected, [object[]]$Legacy)

    $known = @((Join-Path $env:LOCALAPPDATA "Arbeitszeit"), "C:\Arbeitszeit")
    $hostNames = @("ArbeitszeitTracker.exe", "ArbeitszeitAnzeige.exe")
    $candidates = @($known) + @($Legacy.ProgramDirectory)
    if ($hostNames | Where-Object { Test-Path -LiteralPath (Join-Path $Selected $_) -PathType Leaf }) {
        $candidates += $Selected
    }

    foreach ($directory in ($candidates | Where-Object { $_ } | Sort-Object -Unique)) {
        if (-not (Test-Path -LiteralPath $directory -PathType Container) -or
            (Test-Path -LiteralPath (Join-Path $directory ".git"))) {
            continue
        }
        if ($directory -in $Legacy.ProgramDirectory -or ($legacyProgramFiles | Where-Object {
            $_ -ne "Arbeitszeit.ico" -and (Test-Path -LiteralPath (Join-Path $directory $_) -PathType Leaf)
        } | Select-Object -First 1)) {
            $directory
        }
    }
}

function Get-ProgramFileArchive {
    param([string]$Directory, [string[]]$Names, [string]$Archive)

    foreach ($name in $Names) {
        if ($Directory -eq $PSScriptRoot -and $name -in @("Arbeitszeit-Setup.cmd", "Arbeitszeit.ico")) {
            continue
        }
        $source = Join-Path $Directory $name
        if (Test-Path -LiteralPath $source -PathType Leaf) {
            [PSCustomObject]@{ Source = $source; Backup = (Join-Path $Archive $name) }
        }
    }
}

function Resolve-DataDirectory {
    param($Previous, [object[]]$Legacy)

    if ($Previous) {
        $previousDir = Get-AbsoluteDirectory $Previous.DataDir
        if ($DataDir -and (Get-AbsoluteDirectory $DataDir) -ne $previousDir) {
            throw "Diese Installation verwendet bereits den Datenordner $previousDir."
        }
        return $previousDir
    }
    if ($DataDir) {
        return Get-AbsoluteDirectory $DataDir
    }
    $active = $Legacy | Where-Object { $_.Enabled -and $_.Name -eq $legacyTaskNames[0] } | Select-Object -First 1
    if ($active -and (Test-Path -LiteralPath $active.Directory -PathType Container)) {
        return $active.Directory
    }

    $defaultDir = Join-Path $env:LOCALAPPDATA "Arbeitszeit"
    $scored = foreach ($folder in @($defaultDir, "C:\Arbeitszeit") + @($Legacy.Directory) | Select-Object -Unique) {
        if (-not $folder -or -not (Test-Path -LiteralPath $folder -PathType Container)) {
            continue
        }
        if (-not ($dataFiles | Where-Object { Test-Path -LiteralPath (Join-Path $folder $_) } | Select-Object -First 1)) {
            continue
        }
        $csv = Join-Path $folder "Arbeitszeiten.csv"
        $count = if (Test-Path -LiteralPath $csv) { @(Import-Csv -LiteralPath $csv -Delimiter ";").Count } else { 0 }
        [PSCustomObject]@{ Directory = $folder; Count = $count }
    }
    $best = $scored | Sort-Object Count -Descending | Select-Object -First 1
    if ($best) {
        return $best.Directory
    }
    $previewDir = Join-Path $env:LOCALAPPDATA "Arbeitszeit-Rust"
    if ($dataFiles | Where-Object { Test-Path -LiteralPath (Join-Path $previewDir $_) } | Select-Object -First 1) {
        return $previewDir
    }
    return $defaultDir
}

function Invoke-DataCheck {
    param([string]$Executable, [string]$Folder, [switch]$CheckLegacy)

    $info = New-Object Diagnostics.ProcessStartInfo
    $info.FileName = $Executable
    $quoted = [regex]::Replace($Folder, '\\+$', '$0$0')
    $info.Arguments = '--check-data --data-dir "' + $quoted + '"'
    if ($CheckLegacy) {
        $info.Arguments += " --installed"
    }
    $info.UseShellExecute = $false
    $info.CreateNoWindow = $true
    $info.RedirectStandardOutput = $true
    $info.RedirectStandardError = $true
    $info.StandardOutputEncoding = [Text.Encoding]::UTF8
    $info.StandardErrorEncoding = [Text.Encoding]::UTF8
    $process = [Diagnostics.Process]::Start($info)
    try {
        if (-not $process.WaitForExit(15000)) {
            $process.Kill()
            throw "Die Datenpruefung hat das Zeitlimit erreicht."
        }
        $details = $process.StandardError.ReadToEnd().Trim()
        if ($process.ExitCode -ne 0) {
            throw "Die Arbeitszeitdaten konnten nicht geprueft werden. $details"
        }
        Write-Host $process.StandardOutput.ReadToEnd().Trim()
    }
    finally {
        $process.Dispose()
    }
}

function Stop-AppProcesses {
    param([string[]]$Executables, [string[]]$LegacyFolders)

    $nameFilter = "Name='arbeitszeit.exe' OR Name='ArbeitszeitTracker.exe' OR Name='ArbeitszeitAnzeige.exe' OR Name='powershell.exe' OR Name='mshta.exe'"
    $paths = @($Executables | Where-Object { $_ })
    foreach ($folder in $LegacyFolders) {
        $paths += Join-Path $folder "ArbeitszeitTracker.exe"
        $paths += Join-Path $folder "ArbeitszeitAnzeige.exe"
    }
    foreach ($process in (Get-CimInstance Win32_Process -Filter $nameFilter)) {
        $matchesApp = $process.ExecutablePath -and $process.ExecutablePath -in $paths
        if (-not $matchesApp -and $process.Name -in @("powershell.exe", "mshta.exe")) {
            foreach ($folder in $LegacyFolders) {
                $sourcePattern = [regex]::Escape($folder.TrimEnd('\')) + '\\Arbeitszeit(?:Anzeige)?\.(?:ps1|hta)'
                $argumentPattern = if ($process.Name -eq "powershell.exe") { '(?i)(?:^|\s)-File\s+"?' } else { '(?i)(?:^|\s)"?' }
                if ($process.CommandLine -match ($argumentPattern + $sourcePattern + '(?:"|\s|$)')) {
                    $matchesApp = $true
                    break
                }
            }
        }
        if ($matchesApp) {
            $running = Get-Process -Id $process.ProcessId -ErrorAction SilentlyContinue
            if ($running) {
                try {
                    if (-not $running.HasExited) {
                        try { $running.Kill() }
                        catch [InvalidOperationException] { if (-not $running.HasExited) { throw } }
                    }
                    if (-not $running.WaitForExit(8000)) {
                        throw "Die alte Arbeitszeitinstanz konnte nicht beendet werden."
                    }
                }
                finally { $running.Dispose() }
            }
        }
    }
}

function New-WorkShortcut {
    param([string]$Path, [string]$Target, [string]$Arguments, [string]$WorkingDirectory, [string]$Icon)

    $null = New-Item -ItemType Directory -Path (Split-Path -Parent $Path) -Force
    $shell = New-Object -ComObject WScript.Shell
    $shortcut = $shell.CreateShortcut($Path)
    $shortcut.TargetPath = $Target
    $shortcut.Arguments = $Arguments
    $shortcut.WorkingDirectory = $WorkingDirectory
    $shortcut.IconLocation = "$Icon,0"
    $shortcut.Save()
}

function Set-RunValue {
    param([string]$Name, [AllowNull()][string]$Value)

    if ($Value) {
        if (-not (Test-Path -LiteralPath $runKey)) {
            New-Item -Path $runKey -Force | Out-Null
        }
        New-ItemProperty -LiteralPath $runKey -Name $Name -PropertyType String -Value $Value -Force | Out-Null
    }
    elseif (Test-Path -LiteralPath $runKey) {
        $key = Get-Item -LiteralPath $runKey
        if ($Name -in $key.GetValueNames()) {
            Remove-ItemProperty -LiteralPath $runKey -Name $Name
        }
    }
}

function Get-LaunchArguments {
    param([string]$Folder, [switch]$Tray)

    $quoted = [regex]::Replace($Folder, '\\+$', '$0$0')
    $arguments = '--installed --data-dir "' + $quoted + '"'
    if ($Tray) {
        $arguments += " --tray"
    }
    return $arguments
}

$setupLock = New-Object Threading.Mutex($false, "ArbeitszeitOneClickSetup")
$locked = $false
$disabledTasks = @()
$removedTasks = @()
$archivedFiles = @()
$shortcuts = [ordered]@{}
$registryChanged = $false
$restartPrevious = $false
$launched = $null
$previous = $null
$configurationTemp = $null

try {
    try { $locked = $setupLock.WaitOne(0) }
    catch [Threading.AbandonedMutexException] { $locked = $true }
    if (-not $locked) {
        throw "Ein Arbeitszeit-Setup laeuft bereits."
    }
    $payload = Join-Path $PSScriptRoot "arbeitszeit.exe"
    if (-not (Test-Path -LiteralPath $payload -PathType Leaf)) {
        throw "arbeitszeit.exe fehlt. Bitte das komplette OneClick-ZIP entpacken."
    }
    $payloadHash = (Get-FileHash -LiteralPath $payload -Algorithm SHA256).Hash
    $versionDir = Join-Path $programDir ("app-" + $payloadHash.Substring(0, 16))
    $executable = Join-Path $versionDir "arbeitszeit.exe"
    $icon = Join-Path $versionDir "Arbeitszeit.ico"
    $null = New-Item -ItemType Directory -Path $versionDir -Force
    if (-not (Test-Path -LiteralPath $executable)) {
        Copy-Item -LiteralPath $payload -Destination $executable
    }
    if ((Get-FileHash -LiteralPath $executable -Algorithm SHA256).Hash -ne $payloadHash) {
        throw "Die Pruefsumme der EXE stimmt nicht."
    }
    Unblock-File -LiteralPath $executable
    Copy-Item -LiteralPath (Join-Path $PSScriptRoot "Arbeitszeit.ico") -Destination $icon -Force

    if (Test-Path -LiteralPath $installFile) {
        $previous = Get-Content -LiteralPath $installFile -Raw | ConvertFrom-Json
        $previousExecutable = [IO.Path]::GetFullPath([string]$previous.Executable)
        $managedPath = '^' + [regex]::Escape($programDir) + '\\app-[0-9a-f]{16}\\arbeitszeit\.exe$'
        if ($previousExecutable -notmatch $managedPath) {
            throw "Der bisherige Programmpfad ist ungueltig."
        }
    }
    $legacy = @(Get-LegacyTasks)
    $selectedDir = Resolve-DataDirectory -Previous $previous -Legacy $legacy
    $legacyFolders = @(Get-LegacyProgramDirectories -Selected $selectedDir -Legacy $legacy)
    $null = New-Item -ItemType Directory -Path $selectedDir -Force
    $probe = Join-Path $selectedDir (".setup-" + [guid]::NewGuid().ToString("N") + ".tmp")
    try { [IO.File]::WriteAllText($probe, "") }
    finally { Remove-Item -LiteralPath $probe -ErrorAction SilentlyContinue }
    Invoke-DataCheck -Executable $executable -Folder $selectedDir

    if (Test-Path -LiteralPath $runKey) {
        $registry = Get-Item -LiteralPath $runKey
        $oldRun = $registry.GetValue($runName)
        $oldPreviewRun = $registry.GetValue($previewRunName)
    }
    foreach ($task in $legacy | Where-Object Enabled) {
        Disable-ScheduledTask -TaskName $task.Name -TaskPath $task.Path | Out-Null
        $disabledTasks += $task
        if ($task.Running) {
            Stop-ScheduledTask -TaskName $task.Name -TaskPath $task.Path -ErrorAction SilentlyContinue
        }
    }
    $restartPrevious = $previous -and (Get-Process -Name "arbeitszeit" -ErrorAction SilentlyContinue |
        Where-Object Path -eq $previousExecutable | Select-Object -First 1)
    Stop-AppProcesses -Executables @($previousExecutable, $executable) -LegacyFolders $legacyFolders
    Invoke-DataCheck -Executable $executable -Folder $selectedDir -CheckLegacy

    $existingFiles = @($dataFiles | ForEach-Object { Join-Path $selectedDir $_ } | Where-Object { Test-Path -LiteralPath $_ -PathType Leaf })
    $previousRustDirectory = if ($previous -and $previousExecutable -ne $executable) { Split-Path -Parent $previousExecutable }
    if ($existingFiles.Count -gt 0 -or $legacy.Count -gt 0 -or $legacyFolders.Count -gt 0 -or $previousRustDirectory) {
        $backupRoot = Join-Path $env:LOCALAPPDATA "Arbeitszeit-Backups"
        $backup = Join-Path $backupRoot ("Vor-OneClick-" + (Get-Date -Format "yyyyMMdd-HHmmss") + "-" + [guid]::NewGuid().ToString("N").Substring(0, 8))
        $null = New-Item -ItemType Directory -Path $backup -Force
        if ($existingFiles.Count -gt 0) {
            Copy-Item -LiteralPath $existingFiles -Destination $backup
        }
        Write-Host "Datensicherung: $backup"
    }

    $arguments = Get-LaunchArguments $selectedDir
    $trayArguments = Get-LaunchArguments $selectedDir -Tray
    $registryChanged = $true
    Set-RunValue $runName ('"' + $executable + '" ' + $trayArguments)
    Set-RunValue $previewRunName $null
    $menuDir = Join-Path $env:APPDATA "Microsoft\Windows\Start Menu\Programs\Arbeitszeit"
    $menuShortcut = Join-Path $menuDir "Arbeitszeit.lnk"
    $folderShortcut = Join-Path $menuDir "Arbeitszeit Ordner.lnk"
    $shortcutPaths = @($menuShortcut, $folderShortcut)
    if (-not $NoDesktopShortcut) {
        $shortcutPaths += Join-Path ([Environment]::GetFolderPath("DesktopDirectory")) "Arbeitszeit.lnk"
    }
    foreach ($shortcut in $shortcutPaths) {
        $shortcuts[$shortcut] = if (Test-Path -LiteralPath $shortcut) { [IO.File]::ReadAllBytes($shortcut) } else { $null }
        if ($shortcut -eq $folderShortcut) {
            New-WorkShortcut -Path $shortcut -Target "explorer.exe" -Arguments ('"' + $selectedDir + '"') -WorkingDirectory $selectedDir -Icon $icon
        }
        else {
            New-WorkShortcut -Path $shortcut -Target $executable -Arguments $arguments -WorkingDirectory $versionDir -Icon $icon
        }
    }

    $launched = Start-Process -FilePath $executable -ArgumentList $trayArguments -WindowStyle Hidden -PassThru
    if ($launched.WaitForExit(1500)) {
        throw "Arbeitszeit konnte nicht gestartet werden. Falls die portable Arbeitszeit noch laeuft, bitte im Infobereich beenden und das Setup wiederholen."
    }

    if ($legacy.Count -gt 0) {
        $taskBackup = Join-Path $backup "Aufgaben"
        $null = New-Item -ItemType Directory -Path $taskBackup -Force
        foreach ($task in $legacy) {
            Set-Content -LiteralPath (Join-Path $taskBackup ($task.Name + ".xml")) -Value $task.Xml -Encoding Unicode
            $removedTasks += $task
            Unregister-ScheduledTask -TaskName $task.Name -TaskPath $task.Path -Confirm:$false
        }
    }

    $archivePlan = @()
    for ($index = 0; $index -lt $legacyFolders.Count; $index++) {
        $archiveFolder = Join-Path $backup ("PowerShell-" + ($index + 1))
        $folder = $legacyFolders[$index]
        $names = $legacyProgramFiles
        $readme = Join-Path $folder "README.md"
        if ((Test-Path -LiteralPath $readme -PathType Leaf) -and
            (Get-Content -LiteralPath $readme -TotalCount 1) -eq "# Arbeitszeit OneClick") {
            $names += "README.md"
        }
        $archivePlan += @(Get-ProgramFileArchive -Directory $folder -Names $names -Archive $archiveFolder)
    }
    if ($previousRustDirectory) {
        $archiveFolder = Join-Path $backup "Vorgaenger-Rust"
        $archivePlan += @(Get-ProgramFileArchive -Directory $previousRustDirectory -Names @("arbeitszeit.exe", "Arbeitszeit.ico") -Archive $archiveFolder)
    }
    if ($archivePlan.Count -gt 0) {
        $archivePlan | Export-Csv -LiteralPath (Join-Path $backup "Programmdateien.csv") -Delimiter ";" -Encoding UTF8 -NoTypeInformation
        foreach ($file in $archivePlan) {
            $null = New-Item -ItemType Directory -Path (Split-Path -Parent $file.Backup) -Force
            Copy-Item -LiteralPath $file.Source -Destination $file.Backup
            $archivedFiles += $file
            Remove-Item -LiteralPath $file.Source -Force
        }
    }

    $configurationTemp = Join-Path $programDir ("installation-" + [guid]::NewGuid().ToString("N") + ".tmp")
    [PSCustomObject]@{ Executable = $executable; DataDir = $selectedDir } |
        ConvertTo-Json | Set-Content -LiteralPath $configurationTemp -Encoding UTF8
    if (Test-Path -LiteralPath $installFile) {
        [IO.File]::Replace($configurationTemp, $installFile, [NullString]::Value)
    }
    else {
        [IO.File]::Move($configurationTemp, $installFile)
    }
    Write-Host "Arbeitszeit ist installiert. Autostart und Infobereich sind aktiv."
    if ($removedTasks.Count -gt 0 -or $archivedFiles.Count -gt 0) {
        Write-Host "Die bisherige Arbeitszeit-Version wurde deinstalliert."
    }
    Write-Host "Datenordner: $selectedDir"
}
catch {
    $failure = $_
    if ($launched) {
        try { Stop-AppProcesses -Executables @($executable) -LegacyFolders @() }
        catch { Write-Warning $_.Exception.Message }
    }
    foreach ($file in $archivedFiles) {
        try {
            if (-not (Test-Path -LiteralPath $file.Source)) {
                Copy-Item -LiteralPath $file.Backup -Destination $file.Source
            }
        }
        catch { Write-Warning $_.Exception.Message }
    }
    foreach ($item in $shortcuts.GetEnumerator()) {
        try {
            if ($null -eq $item.Value) {
                Remove-Item -LiteralPath $item.Key -ErrorAction SilentlyContinue
            }
            else {
                [IO.File]::WriteAllBytes($item.Key, [byte[]]$item.Value)
            }
        }
        catch { Write-Warning $_.Exception.Message }
    }
    if ($registryChanged) {
        try {
            Set-RunValue $runName $oldRun
            Set-RunValue $previewRunName $oldPreviewRun
        }
        catch { Write-Warning $_.Exception.Message }
    }
    foreach ($task in $removedTasks) {
        try {
            if (-not (Get-ScheduledTask -TaskName $task.Name -TaskPath $task.Path -ErrorAction SilentlyContinue)) {
                Register-ScheduledTask -TaskName $task.Name -TaskPath $task.Path -Xml $task.Xml | Out-Null
            }
        }
        catch { Write-Warning $_.Exception.Message }
    }
    foreach ($task in $disabledTasks) {
        try {
            Enable-ScheduledTask -TaskName $task.Name -TaskPath $task.Path | Out-Null
            if ($task.Running) {
                Start-ScheduledTask -TaskName $task.Name -TaskPath $task.Path
            }
        }
        catch { Write-Warning $_.Exception.Message }
    }
    if ($restartPrevious) {
        try {
            Start-Process -FilePath $previousExecutable -ArgumentList (Get-LaunchArguments $previous.DataDir -Tray) -WindowStyle Hidden
        }
        catch { Write-Warning $_.Exception.Message }
    }
    throw $failure
}
finally {
    if ($configurationTemp) { Remove-Item -LiteralPath $configurationTemp -ErrorAction SilentlyContinue }
    if ($locked) { $setupLock.ReleaseMutex() }
    $setupLock.Dispose()
}

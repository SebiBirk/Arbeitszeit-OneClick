param(
    [string]$BaseDir = "C:\Arbeitszeit",
    [int]$IntervalSeconds = 5,
    [int]$IdleThresholdSeconds = 20,
    [switch]$Once
)

# Arbeitszeit-Erfassung fuer Windows
# Ziel: C:\Arbeitszeit\Arbeitszeit.ps1

$ErrorActionPreference = "Stop"

$CsvPath = Join-Path $BaseDir "Arbeitszeiten.csv"
$ActivityCsvPath = Join-Path $BaseDir "Arbeitszeit_Taetigkeiten.csv"
$ActivityJsonPath = Join-Path $BaseDir "taetigkeiten.json"
$StatePath = Join-Path $BaseDir "state.json"
$ControlPath = Join-Path $BaseDir "control.json"
$SettingsPath = Join-Path $BaseDir "settings.json"
$TrackerLogPath = Join-Path $BaseDir "ArbeitszeitTracker.log"
$SharedPath = Join-Path $PSScriptRoot "ArbeitszeitSettings.ps1"

if (!(Test-Path $BaseDir)) {
    New-Item -ItemType Directory -Path $BaseDir | Out-Null
}

if (!(Test-Path $SharedPath)) {
    throw "Gemeinsame Settings-Datei nicht gefunden: $SharedPath"
}

. $SharedPath

function Write-TrackerLog {
    param(
        [string]$Message
    )

    try {
        Add-Content -LiteralPath $TrackerLogPath -Value ((Get-Date).ToString("yyyy-MM-dd HH:mm:ss") + " " + $Message) -Encoding UTF8
    }
    catch {}
}

# Verhindert, dass der Tracker parallel doppelt laeuft.
$mutexCreated = $false
$mutex = [System.Threading.Mutex]::new($true, "ArbeitszeitTrackerLocal", [ref]$mutexCreated)

if (-not $mutexCreated) {
    exit
}

if (-not ("IdleTimeHelper" -as [type])) {
    Add-Type @"
using System;
using System.Runtime.InteropServices;

public static class IdleTimeHelper
{
    [StructLayout(LayoutKind.Sequential)]
    struct LASTINPUTINFO
    {
        public uint cbSize;
        public uint dwTime;
    }

    [DllImport("user32.dll")]
    static extern bool GetLastInputInfo(ref LASTINPUTINFO plii);

    public static uint GetIdleTimeMilliseconds()
    {
        LASTINPUTINFO lii = new LASTINPUTINFO();
        lii.cbSize = (uint)Marshal.SizeOf(typeof(LASTINPUTINFO));

        if (!GetLastInputInfo(ref lii))
        {
            return 0;
        }

        return ((uint)Environment.TickCount - lii.dwTime);
    }

    public static uint GetIdleTimeSeconds()
    {
        return GetIdleTimeMilliseconds() / 1000;
    }
}
"@
}

function Get-IdleMilliseconds {
    return [IdleTimeHelper]::GetIdleTimeMilliseconds()
}

function Get-IdleSeconds {
    return [IdleTimeHelper]::GetIdleTimeMilliseconds() / 1000.0
}

function Format-Duration {
    param(
        [double]$Seconds
    )

    if ($Seconds -lt 0) {
        $Seconds = 0
    }

    $ts = [TimeSpan]::FromSeconds($Seconds)
    $hours = [math]::Floor($ts.TotalHours)

    return "{0:00}:{1:00}:{2:00}" -f $hours, $ts.Minutes, $ts.Seconds
}

function Get-MinDate {
    param(
        [datetime[]]$Dates
    )

    $sorted = @($Dates | Sort-Object)
    return $sorted[0]
}

function Get-MaxDate {
    param(
        [datetime[]]$Dates
    )

    $sorted = @($Dates | Sort-Object)
    return $sorted[$sorted.Count - 1]
}

function Get-TodayDateTime {
    param(
        [datetime]$Now,
        [string]$TimeText
    )

    $dateText = $Now.ToString("yyyy-MM-dd")

    return [datetime]::ParseExact(
        "$dateText $TimeText",
        "yyyy-MM-dd HH:mm",
        [System.Globalization.CultureInfo]::InvariantCulture
    )
}

function Get-StateDateTime {
    param(
        $State,
        [string]$TimeText
    )

    $normalized = Convert-ToTimeText -TimeText $TimeText

    if ([string]::IsNullOrWhiteSpace($normalized)) {
        return $null
    }

    return [datetime]::ParseExact(
        "$($State.Date) $normalized",
        "yyyy-MM-dd HH:mm:ss",
        [System.Globalization.CultureInfo]::InvariantCulture
    )
}

function Convert-ToTimeText {
    param(
        [string]$TimeText
    )

    if ([string]::IsNullOrWhiteSpace($TimeText)) {
        return $null
    }

    $formats = @("HH:mm:ss", "H:mm:ss", "HH:mm", "H:mm")
    $parsed = [datetime]::MinValue

    foreach ($format in $formats) {
        if ([datetime]::TryParseExact(
            $TimeText.Trim(),
            $format,
            [System.Globalization.CultureInfo]::InvariantCulture,
            [System.Globalization.DateTimeStyles]::None,
            [ref]$parsed
        )) {
            return $parsed.ToString("HH:mm:ss")
        }
    }

    return $null
}

function Get-OffsetStartDateTime {
    param(
        [datetime]$StartCandidate,
        [datetime]$Now,
        [int]$StartOffsetMinutes
    )

    $effectiveStart = $StartCandidate.AddMinutes(-1 * [math]::Max(0, $StartOffsetMinutes))

    if ($effectiveStart.Date -ne $Now.Date) {
        return $Now.Date
    }

    return $effectiveStart
}

function Get-WorkDate {
    param(
        [string]$DateText
    )

    if ([string]::IsNullOrWhiteSpace($DateText)) {
        return $null
    }

    $date = [datetime]::MinValue

    foreach ($format in @("yyyy-MM-dd", "dd.MM.yyyy")) {
        if ([datetime]::TryParseExact(
            $DateText.Trim(),
            $format,
            [System.Globalization.CultureInfo]::InvariantCulture,
            [System.Globalization.DateTimeStyles]::None,
            [ref]$date
        )) {
            return $date.Date
        }
    }

    return $null
}

function Convert-DurationTextToSeconds {
    param(
        [string]$Text
    )

    if ([string]::IsNullOrWhiteSpace($Text)) {
        return 0.0
    }

    $parts = $Text.Trim().Split(":")

    if ($parts.Count -lt 2) {
        return 0.0
    }

    try {
        $hours = [int]$parts[0]
        $minutes = [int]$parts[1]
        $seconds = 0

        if ($parts.Count -ge 3) {
            $seconds = [int]$parts[2]
        }

        return [double](($hours * 3600) + ($minutes * 60) + $seconds)
    }
    catch {
        return 0.0
    }
}

function New-DayState {
    param(
        [datetime]$Now
    )

    return [PSCustomObject]@{
        Date                     = $Now.ToString("yyyy-MM-dd")
        StartTime                = ""
        EndTime                  = ""
        StartPending             = $true
        StartCandidateAt         = ""

        GrossSeconds             = 0

        PauseMorningSeconds      = 0
        PauseNoonSeconds         = 0
        ManualPauseSeconds       = 0

        PauseMorningCountedUntil = ""
        PauseNoonCountedUntil    = ""

        ManualPauseActive        = $false
        ManualPauseStartedAt     = ""
        ManualPauseCountedUntil  = ""
        PauseIntervals           = @()

        Note                     = ""
        LastControlId            = ""
        LastTimestamp            = $Now.ToString("o")
        PendingDays              = @()
    }
}

function Ensure-Property {
    param(
        $Object,
        [string]$Name,
        $Value
    )

    if ($Object.PSObject.Properties.Name -notcontains $Name) {
        $Object | Add-Member -NotePropertyName $Name -NotePropertyValue $Value
    }

    return $Object
}

function Ensure-StateProperties {
    param($State)

    $State = Ensure-Property -Object $State -Name "PauseMorningSeconds" -Value 0
    $State = Ensure-Property -Object $State -Name "PauseNoonSeconds" -Value 0
    $State = Ensure-Property -Object $State -Name "ManualPauseSeconds" -Value 0
    $State = Ensure-Property -Object $State -Name "PauseMorningCountedUntil" -Value ""
    $State = Ensure-Property -Object $State -Name "PauseNoonCountedUntil" -Value ""
    $State = Ensure-Property -Object $State -Name "ManualPauseActive" -Value $false
    $State = Ensure-Property -Object $State -Name "ManualPauseStartedAt" -Value ""
    $State = Ensure-Property -Object $State -Name "ManualPauseCountedUntil" -Value ""
    $State = Ensure-Property -Object $State -Name "PauseIntervals" -Value @()
    $State = Ensure-Property -Object $State -Name "StartPending" -Value $false
    $State = Ensure-Property -Object $State -Name "StartCandidateAt" -Value ""
    $State = Ensure-Property -Object $State -Name "Note" -Value ""
    $State = Ensure-Property -Object $State -Name "LastControlId" -Value ""
    $State = Ensure-Property -Object $State -Name "PendingDays" -Value @()

    $State.ManualPauseActive = [System.Convert]::ToBoolean($State.ManualPauseActive)
    $State.StartPending = [System.Convert]::ToBoolean($State.StartPending)

    return $State
}

function Ensure-PauseStateProperties {
    param(
        $State,
        $Settings
    )

    if ($null -eq $Settings) {
        return $State
    }

    foreach ($pause in (Get-ArbeitszeitPauseWindows -Settings $Settings -IncludeDisabled)) {
        $State = Ensure-Property -Object $State -Name $pause.SecondsProperty -Value 0
        $State = Ensure-Property -Object $State -Name $pause.CountedProperty -Value ""
    }

    return $State
}

function Repair-PauseStateForCurrentDay {
    param(
        $State,
        $Settings
    )

    if ($null -eq $Settings) {
        return $State
    }

    foreach ($pause in (Get-ArbeitszeitPauseWindows -Settings $Settings -IncludeDisabled)) {
        $secondsProperty = [string]$pause.SecondsProperty
        $countedProperty = [string]$pause.CountedProperty

        $State = Ensure-Property -Object $State -Name $secondsProperty -Value 0
        $State = Ensure-Property -Object $State -Name $countedProperty -Value ""

        $seconds = 0.0

        try {
            $seconds = [double]$State.$secondsProperty
        }
        catch {
            $seconds = 0
        }

        if ($seconds -gt 0 -and [string]::IsNullOrWhiteSpace([string]$State.$countedProperty)) {
            $State.$secondsProperty = 0
        }
    }

    if ($State.PSObject.Properties.Name -contains "PauseIntervals") {
        $State.PauseIntervals = @(Merge-PauseIntervals -Intervals $State.PauseIntervals)
    }

    return $State
}

function Get-AutoPauseSeconds {
    param(
        $State,
        $Settings
    )

    $seconds = 0.0

    foreach ($pause in (Get-ArbeitszeitPauseWindows -Settings $Settings -IncludeDisabled)) {
        $property = [string]$pause.SecondsProperty

        if ($State.PSObject.Properties.Name -contains $property) {
            $seconds += [double]$State.$property
        }
    }

    return $seconds
}

function Get-PauseCsvColumnName {
    param($Pause)

    if ($Pause.Key -eq "Morning") {
        return "Pause_08_55_09_35"
    }

    if ($Pause.Key -eq "Noon") {
        return "Pause_11_55_12_45"
    }

    $key = Convert-ArbeitszeitPauseKey -Key ([string]$Pause.Key) -Fallback ([string]$Pause.Label)
    return "Pause_$key"
}

function Get-PauseIntervalDateTime {
    param(
        $Interval,
        [string]$Name
    )

    if ($null -eq $Interval -or $Interval.PSObject.Properties.Name -notcontains $Name) {
        return $null
    }

    try {
        $value = $Interval.$Name

        if ($value -is [datetime]) {
            return [datetime]$value
        }

        return [datetime]::Parse(
            [string]$value,
            [System.Globalization.CultureInfo]::InvariantCulture,
            [System.Globalization.DateTimeStyles]::RoundtripKind
        )
    }
    catch {
        return $null
    }
}

function Merge-PauseIntervals {
    param(
        $Intervals
    )

    $parsed = @()

    foreach ($interval in @($Intervals)) {
        if ($null -eq $interval) {
            continue
        }

        $start = Get-PauseIntervalDateTime -Interval $interval -Name "Start"
        $end = Get-PauseIntervalDateTime -Interval $interval -Name "End"

        if ($null -eq $start -or $null -eq $end -or $end -le $start) {
            continue
        }

        $parsed += [PSCustomObject][ordered]@{
            Kind  = if ($interval.PSObject.Properties.Name -contains "Kind") { [string]$interval.Kind } else { "Manual" }
            Key   = if ($interval.PSObject.Properties.Name -contains "Key") { [string]$interval.Key } else { "Manual" }
            Label = if ($interval.PSObject.Properties.Name -contains "Label") { [string]$interval.Label } else { "Manuell" }
            Start = $start
            End   = $end
        }
    }

    $parsed = @($parsed | Sort-Object Start, End)
    $merged = @()

    foreach ($interval in $parsed) {
        $last = $merged | Select-Object -Last 1
        $sameCategory = $null -ne $last -and
            [string]$last.Kind -eq [string]$interval.Kind -and
            [string]$last.Key -eq [string]$interval.Key

        if ($sameCategory -and $interval.Start -le $last.End.AddSeconds(1)) {
            if ($interval.End -gt $last.End) {
                $last.End = $interval.End
            }

            continue
        }

        $merged += [PSCustomObject][ordered]@{
            Kind  = [string]$interval.Kind
            Key   = [string]$interval.Key
            Label = [string]$interval.Label
            Start = $interval.Start
            End   = $interval.End
        }
    }

    return @($merged | ForEach-Object {
        [PSCustomObject][ordered]@{
            Kind  = [string]$_.Kind
            Key   = [string]$_.Key
            Label = [string]$_.Label
            Start = $_.Start.ToString("o")
            End   = $_.End.ToString("o")
        }
    })
}

function Add-PauseInterval {
    param(
        $State,
        [string]$Kind,
        [string]$Key,
        [string]$Label,
        [datetime]$From,
        [datetime]$To
    )

    if ($To -le $From) {
        return $State
    }

    $State = Ensure-Property -Object $State -Name "PauseIntervals" -Value @()
    $intervals = @($State.PauseIntervals | Where-Object { $null -ne $_ })
    $intervals += [PSCustomObject][ordered]@{
        Kind  = $Kind
        Key   = $Key
        Label = $Label
        Start = $From.ToString("o")
        End   = $To.ToString("o")
    }

    $State.PauseIntervals = @(Merge-PauseIntervals -Intervals $intervals)
    return $State
}

function Format-PauseIntervals {
    param(
        $Intervals
    )

    $parts = @()

    foreach ($interval in @($Intervals)) {
        $start = Get-PauseIntervalDateTime -Interval $interval -Name "Start"
        $end = Get-PauseIntervalDateTime -Interval $interval -Name "End"

        if ($null -eq $start -or $null -eq $end -or $end -le $start) {
            continue
        }

        $label = if ($interval.PSObject.Properties.Name -contains "Label") { [string]$interval.Label } else { "" }

        if ([string]::IsNullOrWhiteSpace($label)) {
            $label = if ($interval.PSObject.Properties.Name -contains "Kind") { [string]$interval.Kind } else { "Pause" }
        }

        $endText = if ($end -eq $start.Date.AddDays(1)) { "23:59:59" } else { $end.ToString("HH:mm") }
        $parts += ("{0}-{1} ({2})" -f $start.ToString("HH:mm"), $endText, $label)
    }

    return ($parts -join "; ")
}

function ConvertFrom-PauseIntervalsText {
    param(
        [string]$Text,
        [datetime]$Date
    )

    $intervals = @()

    if ([string]::IsNullOrWhiteSpace($Text)) {
        return $intervals
    }

    foreach ($part in @($Text -split ";")) {
        if ($part -notmatch '^\s*(?<start>\d{1,2}:\d{2}(?::\d{2})?)\s*-\s*(?<end>\d{1,2}:\d{2}(?::\d{2})?)(?:\s*\((?<label>[^)]*)\))?\s*$') {
            continue
        }

        $startText = Convert-ToTimeText -TimeText $matches.start
        $endText = Convert-ToTimeText -TimeText $matches.end

        if ([string]::IsNullOrWhiteSpace($startText) -or [string]::IsNullOrWhiteSpace($endText)) {
            continue
        }

        $start = [datetime]::ParseExact(
            ($Date.ToString("yyyy-MM-dd") + " " + $startText),
            "yyyy-MM-dd HH:mm:ss",
            [System.Globalization.CultureInfo]::InvariantCulture
        )
        $end = [datetime]::ParseExact(
            ($Date.ToString("yyyy-MM-dd") + " " + $endText),
            "yyyy-MM-dd HH:mm:ss",
            [System.Globalization.CultureInfo]::InvariantCulture
        )

        if ($end -le $start) {
            continue
        }

        $label = [string]$matches.label

        if ([string]::IsNullOrWhiteSpace($label)) {
            $label = "Pause"
        }

        $intervals += [PSCustomObject][ordered]@{
            Kind  = "Imported"
            Key   = "Imported"
            Label = $label.Trim()
            Start = $start.ToString("o")
            End   = $end.ToString("o")
        }
    }

    return $intervals
}

function Save-State {
    param($State)

    Write-ArbeitszeitDataFile -Path $StatePath -Backup -Write {
        param($tmpPath)
        $State | ConvertTo-Json -Depth 8 | Set-Content -LiteralPath $tmpPath -Encoding UTF8
    }
}

function Recover-StateFromCsv {
    param(
        [datetime]$Now
    )

    if (!(Test-Path $CsvPath)) {
        return $null
    }

    try {
        $today = $Now.ToString("yyyy-MM-dd")
        $row = Import-Csv -LiteralPath $CsvPath -Delimiter ";" |
            Where-Object {
                $rowDate = Get-WorkDate -DateText ([string]$_.Datum)
                $null -ne $rowDate -and $rowDate.ToString("yyyy-MM-dd") -eq $today
            } |
            Select-Object -Last 1

        if ($null -eq $row) {
            return $null
        }

        $state = New-DayState -Now $Now
        $state.Date = $today
        $state.Note = [string]$row.Notiz
        if ([string]::IsNullOrWhiteSpace([string]$row.Start)) {
            return $state
        }
        $state.StartTime = [string]$row.Start
        $state.EndTime = $Now.ToString("HH:mm:ss")
        $state.StartPending = $false
        $state.StartCandidateAt = ""
        $state.GrossSeconds = Convert-DurationTextToSeconds ([string]$row.Brutto)
        $state.PauseMorningSeconds = Convert-DurationTextToSeconds ([string]$row.Pause_08_55_09_35)
        $state.PauseNoonSeconds = Convert-DurationTextToSeconds ([string]$row.Pause_11_55_12_45)
        $state.ManualPauseSeconds = Convert-DurationTextToSeconds ([string]$row.Pause_Manuell)
        $state.PauseIntervals = @(ConvertFrom-PauseIntervalsText -Text ([string]$row.Pausen_Zeitraeume) -Date $Now.Date)
        $state.LastTimestamp = $Now.ToString("o")

        return Ensure-StateProperties $state
    }
    catch {
        return $null
    }
}

function Load-State {
    if (Test-Path $StatePath) {
        try {
            $item = Get-Item -LiteralPath $StatePath -ErrorAction SilentlyContinue

            if ($null -eq $item -or $item.Length -le 0) {
                return Recover-StateFromCsv -Now (Get-Date)
            }

            $loaded = Get-Content -LiteralPath $StatePath -Raw | ConvertFrom-Json
            return Ensure-StateProperties $loaded
        }
        catch {
            $recovered = Recover-StateFromCsv -Now (Get-Date)

            if ($null -ne $recovered) {
                return $recovered
            }

            return $null
        }
    }

    return Recover-StateFromCsv -Now (Get-Date)
}

function Load-ControlCommand {
    if (!(Test-Path $ControlPath)) {
        return $null
    }

    try {
        return Get-Content $ControlPath -Raw | ConvertFrom-Json
    }
    catch {
        return $null
    }
}

function Clear-ControlCommand {
    try {
        Remove-Item -LiteralPath $ControlPath -Force -ErrorAction SilentlyContinue
    }
    catch {}
}

function Get-ControlTime {
    param(
        $Command,
        [datetime]$Now
    )

    if ($null -ne $Command.CreatedAt -and -not [string]::IsNullOrWhiteSpace($Command.CreatedAt)) {
        try {
            $commandTime = [datetime]::Parse($Command.CreatedAt)

            if ($commandTime -le $Now) {
                return $commandTime
            }
        }
        catch {
            return $Now
        }
    }

    return $Now
}

function Add-PauseOverlap {
    param(
        $State,
        [datetime]$Now,
        [datetime]$IdleStart,
        [datetime]$MeasurementStart,
        [bool]$LimitToMeasurementStart,
        $Pause
    )

    $windowStart = Get-TodayDateTime -Now $Now -TimeText $Pause.Start
    $windowEnd = Get-TodayDateTime -Now $Now -TimeText $Pause.End

    if ($Now -le $windowStart) {
        return $State
    }

    if ($IdleStart -ge $windowEnd) {
        return $State
    }

    $secondsProperty = $Pause.SecondsProperty
    $countedProperty = $Pause.CountedProperty
    $State = Ensure-Property -Object $State -Name $secondsProperty -Value 0
    $State = Ensure-Property -Object $State -Name $countedProperty -Value ""
    $countedUntilText = $State.$countedProperty

    if ([string]::IsNullOrWhiteSpace($countedUntilText)) {
        $countedUntil = $windowStart
    }
    else {
        $countedUntil = [datetime]::Parse($countedUntilText)
    }

    # Normalfall: Sobald die Idle-Schwelle erreicht ist, wird rueckwirkend
    # ab Beginn der Inaktivitaet gezaehlt. Bei Standby-/Ruhezustand-Luecken
    # begrenzen wir weiterhin auf den wirklich gemessenen Zeitraum.
    if ($LimitToMeasurementStart) {
        $from = Get-MaxDate @($IdleStart, $windowStart, $countedUntil, $MeasurementStart)
    }
    else {
        $from = Get-MaxDate @($IdleStart, $windowStart, $countedUntil)
    }

    $to = Get-MinDate @($Now, $windowEnd)

    if ($to -gt $from) {
        $addSeconds = ($to - $from).TotalSeconds

        $State.$secondsProperty = [double]$State.$secondsProperty + $addSeconds
        $State.$countedProperty = $to.ToString("o")
        $State = Add-PauseInterval `
            -State $State `
            -Kind "Auto" `
            -Key ([string]$Pause.Key) `
            -Label ([string]$Pause.Label) `
            -From $from `
            -To $to
    }

    return $State
}

function Add-ManualPauseUntil {
    param(
        $State,
        [datetime]$Until,
        [datetime]$MeasurementStart
    )

    if (-not [bool]$State.ManualPauseActive) {
        return $State
    }

    if ([string]::IsNullOrWhiteSpace($State.ManualPauseStartedAt)) {
        $State.ManualPauseStartedAt = $Until.ToString("o")
        $State.ManualPauseCountedUntil = $Until.ToString("o")
        return $State
    }

    $startedAt = [datetime]::Parse($State.ManualPauseStartedAt)

    if ([string]::IsNullOrWhiteSpace($State.ManualPauseCountedUntil)) {
        $countedUntil = $startedAt
    }
    else {
        $countedUntil = [datetime]::Parse($State.ManualPauseCountedUntil)
    }

    $from = Get-MaxDate @($startedAt, $countedUntil, $MeasurementStart)
    $to = $Until

    if ($to -gt $from) {
        $State.ManualPauseSeconds = [double]$State.ManualPauseSeconds + ($to - $from).TotalSeconds
        $State.ManualPauseCountedUntil = $to.ToString("o")
        $State = Add-PauseInterval `
            -State $State `
            -Kind "Manual" `
            -Key "Manual" `
            -Label "Manuell" `
            -From $from `
            -To $to
    }

    return $State
}

function Get-EditedPauseCountedUntil {
    param(
        [datetime]$Now,
        $Pause
    )

    $windowStart = Get-TodayDateTime -Now $Now -TimeText $Pause.Start
    $windowEnd = Get-TodayDateTime -Now $Now -TimeText $Pause.End

    if ($Now -lt $windowStart) {
        return ""
    }

    if ($Now -gt $windowEnd) {
        return $windowEnd.ToString("o")
    }

    return $Now.ToString("o")
}

function Apply-CorrectedPauseIntervals {
    param(
        $State,
        $Intervals,
        [datetime]$Now,
        $Settings
    )

    $workDate = Get-WorkDate -DateText ([string]$State.Date)

    if ($null -eq $workDate) {
        return $State
    }

    $pauseWindows = @(Get-ArbeitszeitPauseWindows -Settings $Settings -IncludeDisabled)
    $normalized = @()

    foreach ($source in @($Intervals)) {
        if ($null -eq $source) {
            continue
        }

        $startText = Convert-ToTimeText -TimeText ([string]$source.Start)
        $endText = Convert-ToTimeText -TimeText ([string]$source.End)

        if ([string]::IsNullOrWhiteSpace($startText) -or [string]::IsNullOrWhiteSpace($endText)) {
            return $State
        }

        $start = [datetime]::ParseExact(
            ($workDate.ToString("yyyy-MM-dd") + " " + $startText),
            "yyyy-MM-dd HH:mm:ss",
            [System.Globalization.CultureInfo]::InvariantCulture
        )
        $end = [datetime]::ParseExact(
            ($workDate.ToString("yyyy-MM-dd") + " " + $endText),
            "yyyy-MM-dd HH:mm:ss",
            [System.Globalization.CultureInfo]::InvariantCulture
        )

        if ($end -le $start -or $end -gt $Now) {
            return $State
        }

        $kind = [string]$source.Kind
        $key = [string]$source.Key
        $pause = $null

        if ($kind -eq "Auto") {
            $pause = $pauseWindows | Where-Object { [string]$_.Key -eq $key } | Select-Object -First 1
        }

        if ($null -eq $pause) {
            $kind = "Manual"
            $key = "Manual"
            $label = "Manuell"
        }
        else {
            $kind = "Auto"
            $key = [string]$pause.Key
            $label = [string]$pause.Label
        }

        $normalized += [PSCustomObject][ordered]@{
            Kind  = $kind
            Key   = $key
            Label = $label
            Start = $start
            End   = $end
        }
    }

    $normalized = @(Merge-PauseIntervals -Intervals $normalized | ForEach-Object {
        [PSCustomObject][ordered]@{
            Kind  = [string]$_.Kind
            Key   = [string]$_.Key
            Label = [string]$_.Label
            Start = Get-PauseIntervalDateTime -Interval $_ -Name "Start"
            End   = Get-PauseIntervalDateTime -Interval $_ -Name "End"
        }
    })

    for ($index = 1; $index -lt $normalized.Count; $index++) {
        if ($normalized[$index].Start -lt $normalized[$index - 1].End) {
            return $State
        }
    }

    foreach ($pause in $pauseWindows) {
        $State = Ensure-Property -Object $State -Name $pause.SecondsProperty -Value 0
        $State = Ensure-Property -Object $State -Name $pause.CountedProperty -Value ""
        $State.($pause.SecondsProperty) = 0
        $State.($pause.CountedProperty) = Get-EditedPauseCountedUntil -Now $Now -Pause $pause
    }

    $State.ManualPauseSeconds = 0
    $storedIntervals = @()

    foreach ($interval in $normalized) {
        $seconds = ($interval.End - $interval.Start).TotalSeconds

        if ($interval.Kind -eq "Auto") {
            $pause = $pauseWindows | Where-Object { [string]$_.Key -eq [string]$interval.Key } | Select-Object -First 1

            if ($null -ne $pause) {
                $State.($pause.SecondsProperty) = [double]$State.($pause.SecondsProperty) + $seconds
            }
        }
        else {
            $State.ManualPauseSeconds = [double]$State.ManualPauseSeconds + $seconds
        }

        $storedIntervals += [PSCustomObject][ordered]@{
            Kind  = [string]$interval.Kind
            Key   = [string]$interval.Key
            Label = [string]$interval.Label
            Start = $interval.Start.ToString("o")
            End   = $interval.End.ToString("o")
        }
    }

    $State.PauseIntervals = @($storedIntervals)

    if ([bool]$State.ManualPauseActive) {
        $State.ManualPauseStartedAt = $Now.ToString("o")
        $State.ManualPauseCountedUntil = $Now.ToString("o")
    }

    return $State
}

function Get-NumberValue {
    param(
        $Values,
        [string]$Name,
        [double]$DefaultValue
    )

    if ($null -eq $Values -or $Values.PSObject.Properties.Name -notcontains $Name) {
        return $DefaultValue
    }

    try {
        $value = [double]$Values.$Name

        if ($value -lt 0) {
            return 0
        }

        return $value
    }
    catch {
        return $DefaultValue
    }
}

function Get-TextValue {
    param(
        $Values,
        [string]$Name
    )

    if ($null -eq $Values -or $Values.PSObject.Properties.Name -notcontains $Name) {
        return ""
    }

    return ([string]$Values.$Name).Trim()
}

function Convert-ToWorkEntryHours {
    param(
        $Value
    )

    if ($null -eq $Value) {
        return 0.0
    }

    $text = ([string]$Value).Trim().Replace(",", ".")
    $hours = 0.0

    if ([double]::TryParse(
        $text,
        [System.Globalization.NumberStyles]::Float,
        [System.Globalization.CultureInfo]::InvariantCulture,
        [ref]$hours
    )) {
        if ($hours -gt 0) {
            return $hours
        }
    }

    return 0.0
}

function Add-WorkEntry {
    param(
        [datetime]$Now,
        $Values,
        [string]$Id
    )

    $hours = Convert-ToWorkEntryHours -Value (Get-TextValue -Values $Values -Name "Hours")
    $description = Get-TextValue -Values $Values -Name "Description"
    $project = Get-TextValue -Values $Values -Name "Project"

    if ($hours -le 0 -or [string]::IsNullOrWhiteSpace($description)) {
        return
    }

    $entry = [PSCustomObject][ordered]@{
        Id           = $Id
        Datum        = $Now.ToString("yyyy-MM-dd")
        ErfasstAm    = $Now.ToString("o")
        Stunden      = [math]::Round($hours, 2)
        Projekt      = $project
        Beschreibung = $description
    }

    Invoke-ArbeitszeitDataWrite {
        $entries = @(Read-WorkEntries)
        if ($entry.Id -notin $entries.Id) {
            Save-WorkEntries -Entries ($entries + $entry)
        }
    }
}

function Apply-ControlCommand {
    param(
        $State,
        [datetime]$Now,
        [datetime]$MeasurementStart,
        $Settings
    )

    $command = Load-ControlCommand

    if ($null -eq $command -or [string]::IsNullOrWhiteSpace($command.Id)) {
        return $State
    }

    if ($State.LastControlId -eq $command.Id) {
        Clear-ControlCommand
        return $State
    }

    $commandTime = Get-ControlTime -Command $command -Now $Now

    if ($commandTime.Date -ne $Now.Date -and $command.Action -ne "AddWorkEntry") {
        Clear-ControlCommand
        return $State
    }

    switch ($command.Action) {
        "StartManualPause" {
            if (-not [bool]$State.ManualPauseActive) {
                $State.ManualPauseActive = $true
                $State.ManualPauseStartedAt = $commandTime.ToString("o")
                $State.ManualPauseCountedUntil = $commandTime.ToString("o")
            }
        }

        "StopManualPause" {
            if ([bool]$State.ManualPauseActive) {
                $State = Add-ManualPauseUntil -State $State -Until $commandTime -MeasurementStart $MeasurementStart
                $State.ManualPauseActive = $false
                $State.ManualPauseStartedAt = ""
                $State.ManualPauseCountedUntil = ""
            }
        }

        "UpdateToday" {
            $values = $command.Values

            if ($null -ne $values) {
                if ($values.PSObject.Properties.Name -contains "StartTime") {
                    $startTime = Convert-ToTimeText -TimeText ([string]$values.StartTime)

                    if (-not [string]::IsNullOrWhiteSpace($startTime)) {
                        $State.StartTime = $startTime
                        $State.StartPending = $false
                        $startDateTime = Get-StateDateTime -State $State -TimeText $startTime
                        $grossSeconds = ($Now - $startDateTime).TotalSeconds

                        if ($grossSeconds -lt 0) {
                            $grossSeconds = 0
                        }

                        $State.GrossSeconds = $grossSeconds
                    }
                }

                if ($values.PSObject.Properties.Name -contains "PauseIntervals") {
                    $State = Apply-CorrectedPauseIntervals `
                        -State $State `
                        -Intervals $values.PauseIntervals `
                        -Now $Now `
                        -Settings $Settings
                }
                else {
                    # Kompatibilität mit älteren Anzeige-Versionen, die nur Summen senden.
                    $State.PauseMorningSeconds = Get-NumberValue -Values $values -Name "PauseMorningSeconds" -DefaultValue ([double]$State.PauseMorningSeconds)
                    $State.PauseNoonSeconds = Get-NumberValue -Values $values -Name "PauseNoonSeconds" -DefaultValue ([double]$State.PauseNoonSeconds)
                    $State.ManualPauseSeconds = Get-NumberValue -Values $values -Name "ManualPauseSeconds" -DefaultValue ([double]$State.ManualPauseSeconds)
                }

                if ($values.PSObject.Properties.Name -contains "Note") {
                    $State.Note = [string]$values.Note
                }

                foreach ($pause in (Get-ArbeitszeitPauseWindows -Settings $Settings -IncludeDisabled)) {
                    $State = Ensure-Property -Object $State -Name $pause.SecondsProperty -Value 0
                    $State = Ensure-Property -Object $State -Name $pause.CountedProperty -Value ""
                    $State.($pause.CountedProperty) = Get-EditedPauseCountedUntil -Now $Now -Pause $pause
                }

                if ([bool]$State.ManualPauseActive) {
                    $State.ManualPauseCountedUntil = $Now.ToString("o")
                }
            }
        }

        "AddWorkEntry" {
            Add-WorkEntry -Now $commandTime -Values $command.Values -Id $command.Id
        }
    }

    $State.LastControlId = [string]$command.Id
    Clear-ControlCommand

    return $State
}

function Convert-ToCsvRow {
    param(
        $Row,
        [string[]]$Columns
    )

    $normalized = [ordered]@{}
    $rowColumns = @()

    if ($null -ne $Row) {
        $rowColumns = $Row.PSObject.Properties.Name
    }

    foreach ($column in $Columns) {
        if ($rowColumns -contains $column) {
            $normalized[$column] = $Row.$column
        }
        else {
            $normalized[$column] = ""
        }
    }

    return [PSCustomObject]$normalized
}

function Write-DayToCsv {
    param(
        $State,
        $Settings
    )

    $State = Ensure-PauseStateProperties -State $State -Settings $Settings
    $pauseAuto = Get-AutoPauseSeconds -State $State -Settings $Settings
    $pauseManual = [double]$State.ManualPauseSeconds
    $pauseTotal = $pauseAuto + $pauseManual

    $grossSeconds = [double]$State.GrossSeconds
    $netSeconds = $grossSeconds - $pauseTotal

    if ($netSeconds -lt 0) {
        $netSeconds = 0
    }

    $status = "Arbeit"

    if ([bool]$State.StartPending) {
        $status = "Wartet auf Aktivität"
    }
    elseif ([bool]$State.ManualPauseActive) {
        $status = "Manuelle Pause"
    }


    $netDecimal = $netSeconds / 3600
    $deCulture = [System.Globalization.CultureInfo]::GetCultureInfo("de-DE")
    $pauseColumns = @()

    foreach ($pause in (Get-ArbeitszeitPauseWindows -Settings $Settings -IncludeDisabled)) {
        $pauseColumns += Get-PauseCsvColumnName -Pause $pause
    }

    $columns = @(
        "Datum",
        "Start",
        "Ende",
        "Brutto"
    ) + $pauseColumns + @(
        "Pause_Manuell",
        "Pause_Gesamt",
        "Netto",
        "Netto_Stunden_Dezimal",
        "Taetigkeiten_Stunden",
        "Taetigkeiten_Anzahl",
        "Taetigkeiten_Details",
        "Status",
        "Notiz",
        "Pausen_Zeitraeume"
    )

    $rowValues = [ordered]@{
        Datum                 = $State.Date
        Start                 = $State.StartTime
        Ende                  = $State.EndTime

        Brutto                = Format-Duration $grossSeconds
    }

    foreach ($pause in (Get-ArbeitszeitPauseWindows -Settings $Settings -IncludeDisabled)) {
        $column = Get-PauseCsvColumnName -Pause $pause
        $rowValues[$column] = Format-Duration ([double]$State.($pause.SecondsProperty))
    }

    $rowValues["Pause_Manuell"] = Format-Duration $pauseManual
    $rowValues["Pause_Gesamt"] = Format-Duration $pauseTotal
    $rowValues["Netto"] = Format-Duration $netSeconds
    $rowValues["Netto_Stunden_Dezimal"] = $netDecimal.ToString("N2", $deCulture)
    $rowValues["Taetigkeiten_Stunden"] = "0,00"
    $rowValues["Taetigkeiten_Anzahl"] = "0"
    $rowValues["Taetigkeiten_Details"] = ""
    $rowValues["Status"] = $status
    $rowValues["Notiz"] = [string]$State.Note
    $rowValues["Pausen_Zeitraeume"] = Format-PauseIntervals -Intervals $State.PauseIntervals

    $row = [PSCustomObject]$rowValues

    Invoke-ArbeitszeitDataWrite {
        $columns = @($columns)
        $hasActivitySource = Test-WorkEntriesSource
        $entries = if ($hasActivitySource) { @(Read-WorkEntries) }
        $existing = @()

        if (Test-Path $CsvPath) {
            $existing = Import-Csv -Path $CsvPath -Delimiter ";"
            foreach ($existingRow in @($existing)) {
                foreach ($existingColumn in @($existingRow.PSObject.Properties.Name)) {
                    if ($columns -notcontains $existingColumn) {
                        $columns += $existingColumn
                    }
                }
            }
            $sameDay = $existing | Where-Object {
                $rowDate = Get-WorkDate -DateText ([string]$_.Datum)
                $null -ne $rowDate -and $rowDate.ToString("yyyy-MM-dd") -eq $State.Date
            } | Select-Object -Last 1
            if ($null -ne $sameDay) {
                $updatedRow = Convert-ToCsvRow -Row $sameDay -Columns $columns
                foreach ($property in $row.PSObject.Properties) {
                    if ($property.Name -like "Taetigkeiten_*") {
                        continue
                    }
                    $updatedRow.($property.Name) = $property.Value
                }
                $row = $updatedRow
            }

            $existing = $existing | Where-Object {
                $rowDate = Get-WorkDate -DateText ([string]$_.Datum)
                $null -eq $rowDate -or $rowDate.ToString("yyyy-MM-dd") -ne $State.Date
            }
            $existing = @($existing | ForEach-Object { Convert-ToCsvRow -Row $_ -Columns $columns })
        }

        $all = @($existing) + @($row)
        $dedupedByDate = [ordered]@{}
        $rowsWithoutDate = @()

        foreach ($csvRow in $all) {
            $rowDate = Get-WorkDate -DateText ([string]$csvRow.Datum)

            if ($null -eq $rowDate) {
                $rowsWithoutDate += $csvRow
            }
            else {
                $dedupedByDate[$rowDate.ToString("yyyy-MM-dd")] = $csvRow
            }
        }

        $all = @($rowsWithoutDate) + @($dedupedByDate.Values)
        $all = @($all | ForEach-Object {
            $csvRow = Convert-ToCsvRow -Row $_ -Columns $columns
            $rowDate = Get-WorkDate -DateText ([string]$csvRow.Datum)

            if ($hasActivitySource -and $null -ne $rowDate) {
                $summary = Get-WorkEntrySummaryForDate -DateText $rowDate.ToString("yyyy-MM-dd") -Entries $entries
                $csvRow.Taetigkeiten_Stunden = ([double]$summary.Hours).ToString("N2", $deCulture)
                $csvRow.Taetigkeiten_Anzahl = [string]$summary.Count
                $csvRow.Taetigkeiten_Details = [string]$summary.Details
            }

            $csvRow
        })

        $sortedRows = @($all |
            Sort-Object {
                $rowDate = Get-WorkDate -DateText ([string]$_.Datum)

                if ($null -eq $rowDate) {
                    return [datetime]::MaxValue
                }

                return $rowDate
            })
        Write-ArbeitszeitCsv -Path $CsvPath -Rows $sortedRows -Backup
    }
}

function Initialize-State {
    $now = Get-Date
    $loadedState = Load-State

    if ($null -eq $loadedState) {
        return New-DayState -Now $now
    }

    if ($loadedState.Date -ne $now.ToString("yyyy-MM-dd")) {
        $newState = Recover-StateFromCsv -Now $now
        if ($null -eq $newState) {
            $newState = New-DayState -Now $now
        }
        $newState.PendingDays = @($loadedState.PendingDays)
        $loadedState.PSObject.Properties.Remove("PendingDays")
        if (-not [bool]$loadedState.StartPending) {
            $newState.PendingDays += $loadedState
        }
        return $newState
    }

    # Ausgeschaltete Zeit wird bei Neustart nicht nachtraeglich als Arbeit gezaehlt.
    $loadedState.LastTimestamp = $now.ToString("o")

    if ([bool]$loadedState.StartPending) {
        $loadedState.EndTime = ""
    }
    else {
        $loadedState.EndTime = $now.ToString("HH:mm:ss")
    }

    if ([bool]$loadedState.ManualPauseActive) {
        if ([string]::IsNullOrWhiteSpace($loadedState.ManualPauseStartedAt)) {
            $loadedState.ManualPauseStartedAt = $now.ToString("o")
        }

        $loadedState.ManualPauseCountedUntil = $now.ToString("o")
    }

    return $loadedState
}

function Update-StateOnce {
    param(
        $State,
        $Settings,
        [datetime]$Now = (Get-Date)
    )

    $State = Ensure-PauseStateProperties -State $State -Settings $Settings
    $State = Repair-PauseStateForCurrentDay -State $State -Settings $Settings
    $effectiveIntervalSeconds = [math]::Max(1, [int]$Settings.IntervalSeconds)
    $effectiveIdleThresholdSeconds = [math]::Max(1, [int]$Settings.IdleThresholdSeconds)
    $startConfirmSeconds = [math]::Min($effectiveIdleThresholdSeconds, [math]::Max(5, $effectiveIntervalSeconds * 2))
    $idleMilliseconds = Get-IdleMilliseconds
    $idleSeconds = $idleMilliseconds / 1000.0

    if ($State.Date -ne $now.ToString("yyyy-MM-dd")) {
        return Move-ToNextWorkDay -State $State -Now $now -IdleSeconds $idleSeconds -Settings $Settings
    }

    if ([bool]$State.StartPending) {
        $State = Apply-ControlCommand -State $State -Now $now -MeasurementStart $now -Settings $Settings

        $hasStartCandidate = -not [string]::IsNullOrWhiteSpace([string]$State.StartCandidateAt)

        if ($idleSeconds -ge $effectiveIdleThresholdSeconds -and -not $hasStartCandidate) {
            $State.StartCandidateAt = ""
            $State.EndTime = ""
            $State.LastTimestamp = $now.ToString("o")
            return $State
        }

        $startCandidate = $now.AddMilliseconds(-1 * [math]::Max(0, [double]$idleMilliseconds))

        if ($startCandidate.Date -ne $now.Date) {
            $startCandidate = $now
        }

        if ([string]::IsNullOrWhiteSpace([string]$State.StartCandidateAt)) {
            $State.StartCandidateAt = $startCandidate.ToString("o")
            $State.EndTime = ""
            $State.LastTimestamp = $now.ToString("o")
            return $State
        }

        try {
            $storedCandidate = [datetime]::Parse([string]$State.StartCandidateAt)

            # Fuer den Tagesstart zaehlt der erste echte Input nach der Idle-Phase.
            # Spaetere Maus-/Tastaturereignisse duerfen diesen Zeitpunkt nicht nach vorne schieben.
            $startCandidate = $storedCandidate
        }
        catch {
            $State.StartCandidateAt = $startCandidate.ToString("o")
            $State.EndTime = ""
            $State.LastTimestamp = $now.ToString("o")
            return $State
        }

        # Tagesstart schnell bestaetigen; die lange Idle-Schwelle gilt nur fuer Pausen.
        if (($now - $startCandidate).TotalSeconds -lt $startConfirmSeconds) {
            $State.EndTime = ""
            $State.LastTimestamp = $now.ToString("o")
            return $State
        }

        $effectiveStart = Get-OffsetStartDateTime `
            -StartCandidate $startCandidate `
            -Now $now `
            -StartOffsetMinutes ([int]$Settings.StartOffsetMinutes)

        $State.StartPending = $false
        $State.StartCandidateAt = ""
        $State.StartTime = $effectiveStart.ToString("HH:mm:ss")
        $State.EndTime = $now.ToString("HH:mm:ss")
        $State.GrossSeconds = [math]::Max(0, ($now - $effectiveStart).TotalSeconds)
        $State.LastTimestamp = $now.ToString("o")
        return $State
    }

    return Add-DayMeasurement -State $State -Now $now -IdleSeconds $idleSeconds -Settings $Settings
}

function Add-DayMeasurement {
    param(
        $State,
        [datetime]$Now,
        [double]$IdleSeconds,
        $Settings,
        [switch]$AtMidnight,
        [switch]$SkipControl
    )

    $effectiveIntervalSeconds = [math]::Max(1, [int]$Settings.IntervalSeconds)
    $effectiveIdleThresholdSeconds = [math]::Max(1, [int]$Settings.IdleThresholdSeconds)
    $last = [datetime]::Parse($State.LastTimestamp)
    $rawDeltaSeconds = ($now - $last).TotalSeconds
    $measurementStart = $last
    $deltaSeconds = $rawDeltaSeconds
    $limitPauseToMeasurementStart = $false

    # Schutz gegen Standby/Ruhezustand: lange Luecken werden nicht als Arbeitszeit
    # und auch nicht als Pause nachgezaehlt.
    if ($rawDeltaSeconds -gt ($effectiveIntervalSeconds * 4)) {
        $deltaSeconds = $effectiveIntervalSeconds
        $measurementStart = $now.AddSeconds(-1 * $effectiveIntervalSeconds)
        $limitPauseToMeasurementStart = $true
    }

    if ($deltaSeconds -lt 0) {
        $deltaSeconds = 0
    }

    if (-not $AtMidnight -and -not $SkipControl) {
        $State = Apply-ControlCommand -State $State -Now $now -MeasurementStart $measurementStart -Settings $Settings
    }

    $State.GrossSeconds = [double]$State.GrossSeconds + $deltaSeconds

    if ($idleSeconds -ge $effectiveIdleThresholdSeconds) {
        $idleStart = $now.AddSeconds(-1 * $idleSeconds)
        $pauseSample = if ($AtMidnight) { $now.AddTicks(-1) } else { $now }

        foreach ($pause in (Get-ArbeitszeitPauseWindows -Settings $Settings)) {
            $State = Add-PauseOverlap `
                -State $State `
                -Now $pauseSample `
                -IdleStart $idleStart `
                -MeasurementStart $measurementStart `
                -LimitToMeasurementStart $limitPauseToMeasurementStart `
                -Pause $pause
        }
    }

    if ([bool]$State.ManualPauseActive) {
        $State = Add-ManualPauseUntil -State $State -Until $now -MeasurementStart $measurementStart
    }

    $State.EndTime = if ($AtMidnight) { "23:59:59" } else { $now.ToString("HH:mm:ss") }
    $State.LastTimestamp = $now.ToString("o")

    return $State
}

function Move-ToNextWorkDay {
    param(
        $State,
        [datetime]$Now,
        [double]$IdleSeconds,
        $Settings
    )

    $midnight = $Now.Date
    $last = [datetime]::Parse($State.LastTimestamp)
    $duration = ($Now - $last).TotalSeconds
    $continuous = $last.Date -eq $midnight.AddDays(-1) -and
        $duration -le (4 * [math]::Max(1, [int]$Settings.IntervalSeconds))
    $newState = Ensure-PauseStateProperties -State (New-DayState -Now $Now) -Settings $Settings
    $newState.PendingDays = @($State.PendingDays)
    $newState.LastControlId = $State.LastControlId

    if ([bool]$State.ManualPauseActive) {
        $pauseStart = if ($continuous -and -not [bool]$State.StartPending) { $midnight } else { $Now }
        $newState.ManualPauseActive = $true
        $newState.ManualPauseStartedAt = $pauseStart.ToString("o")
        $newState.ManualPauseCountedUntil = $pauseStart.ToString("o")
    }

    if (-not [bool]$State.StartPending) {
        if ($continuous) {
            $idleAtMidnight = [math]::Max(0, $IdleSeconds - ($Now - $midnight).TotalSeconds)
            $State = Add-DayMeasurement -State $State -Now $midnight -IdleSeconds $idleAtMidnight -Settings $Settings -AtMidnight

            if ([bool]$State.ManualPauseActive -or $IdleSeconds -lt [math]::Max(1, [int]$Settings.IdleThresholdSeconds)) {
                $newState.StartPending = $false
                $newState.StartTime = "00:00:00"
                $newState.LastTimestamp = $midnight.ToString("o")
                $newState = Add-DayMeasurement -State $newState -Now $Now -IdleSeconds $IdleSeconds -Settings $Settings -SkipControl
            }
        }

        $State.PSObject.Properties.Remove("PendingDays")
        $newState.PendingDays += $State
    }

    return $newState
}

function Save-TrackerUpdate {
    param($State, $Settings)

    Save-State $State
    $pendingCount = @($State.PendingDays).Count
    foreach ($day in @($State.PendingDays)) {
        try {
            Write-DayToCsv -State $day -Settings $Settings
            $State.PendingDays = @($State.PendingDays | Where-Object { $_.Date -ne $day.Date })
        }
        catch {
            Write-TrackerLog ("CSV-Schreibfehler fuer " + $day.Date + ": " + $_.Exception.Message)
        }
    }
    if (@($State.PendingDays).Count -ne $pendingCount) {
        Save-State $State
    }

    try {
        Sync-WorkEntriesCsv
    }
    catch {
        Write-TrackerLog ("Taetigkeiten-CSV-Schreibfehler: " + $_.Exception.Message)
    }

    try {
        Write-DayToCsv -State $State -Settings $Settings
    }
    catch {
        Write-TrackerLog ("CSV-Schreibfehler: " + $_.Exception.Message)
    }
}

try {
    $settings = Read-ArbeitszeitSettings `
        -BaseDir $BaseDir `
        -IntervalSeconds $IntervalSeconds `
        -IdleThresholdSeconds $IdleThresholdSeconds

    $state = Initialize-State
    $state = Ensure-PauseStateProperties -State $state -Settings $settings

    Save-TrackerUpdate -State $state -Settings $settings

    if ($Once) {
        $settings = Read-ArbeitszeitSettings `
            -BaseDir $BaseDir `
            -IntervalSeconds $IntervalSeconds `
            -IdleThresholdSeconds $IdleThresholdSeconds

        $state = Update-StateOnce -State $state -Settings $settings
        Save-TrackerUpdate -State $state -Settings $settings
        exit
    }

    while ($true) {
        try {
            $settings = Read-ArbeitszeitSettings `
                -BaseDir $BaseDir `
                -IntervalSeconds $IntervalSeconds `
                -IdleThresholdSeconds $IdleThresholdSeconds

            Start-Sleep -Seconds ([math]::Max(1, [int]$settings.IntervalSeconds))

            $settings = Read-ArbeitszeitSettings `
                -BaseDir $BaseDir `
                -IntervalSeconds $IntervalSeconds `
                -IdleThresholdSeconds $IdleThresholdSeconds

            $state = Update-StateOnce -State $state -Settings $settings
            Save-TrackerUpdate -State $state -Settings $settings
        }
        catch {
            Write-TrackerLog ("Tracker-Loop-Fehler: " + $_.Exception.ToString())
            Start-Sleep -Seconds ([math]::Max(1, [int]$IntervalSeconds))

            if ($null -eq $state) {
                $state = Initialize-State
            }
        }
    }
}
catch {
    Write-TrackerLog ("Tracker-Fatal-Fehler: " + $_.Exception.ToString())
    throw
}
finally {
    if ($null -ne $mutex) {
        $mutex.ReleaseMutex()
        $mutex.Dispose()
    }
}

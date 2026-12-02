# Arbeitszeit für Windows

## Installieren oder aktualisieren

Das ZIP `Arbeitszeit-OneClick.zip` entpacken und `Arbeitszeit-Setup.cmd` starten. Ein Upgrade nutzt den bisherigen Datenordner und sichert die vorhandenen Daten unter `%LOCALAPPDATA%\Arbeitszeit-Backups`. Das Setup aktualisiert die Verknüpfungen und registriert den Autostart für den aktuellen Benutzer. Nach dem Start der neuen Version entfernt es die Aufgaben und Programmdateien der bisherigen Installation. Die entfernten Dateien und Aufgabendefinitionen werden im Sicherungsordner archiviert. Nach der Installation erscheint Arbeitszeit im Windows-Infobereich.

## Portabel ausprobieren

`arbeitszeit.exe` aus `Arbeitszeit-Rust-x64.zip` entpacken und starten. Beim ersten Start prüft die portable App die üblichen Installationsordner und übernimmt vorhandene Daten in einer Kopie unter `%LOCALAPPDATA%\Arbeitszeit-Rust`.

Wer nur die portable Variante verwendet hat, kann den Tracker im Infobereich beenden und danach das Setup starten. Es verwendet dann den bisherigen portablen Datenordner.

## Bedienung

- **Übersicht** zeigt erfasste Nettozeit, Tagesziel, voraussichtliche Zielzeit, Pause und den Wochenverlauf.
- **Historie** erlaubt Tageskorrekturen samt Pausenzeiten. Tage mit Tätigkeiten ohne Arbeitszeitzeile sind markiert. Wochen- und Monatsberichte öffnen im Browser und lassen sich dort drucken oder als PDF speichern.
- **Tätigkeiten** bietet Suche, Monats- und Projektfilter sowie Projektstunden. Einträge lassen sich rückwirkend anlegen, bearbeiten und löschen. Projekte aus **Aufgaben** stehen zur Auswahl. Projektnamen und Projektnummern können auch frei eingegeben werden.
- **Aufgaben** verwaltet Projekte und Aufgabenlisten mit mehreren To-dos. Für einzelne To-dos lassen sich Datum, Uhrzeit und eine einmalige Windows-Erinnerung einstellen. Der Hintergrundtracker verschickt fällige Erinnerungen auch bei geschlossener Anzeige und holt sie beim nächsten Start nach.
- **Einstellungen** enthält ein helles und dunkles Design, Ziele, Start-Offset, Inaktivitätsschwelle, Pausenfenster und optionalen Windows-Autostart.

Die Erfassung läuft in einem eigenen Hintergrundprozess. Das Schließen des Fensters blendet die Anzeige in den Infobereich aus. Über das Symbol im Infobereich lässt sie sich wieder öffnen oder zusammen mit der Erfassung beenden.

Der Tracker sichert den aktuellen Stand bei jeder Messung. Beim laufenden Erfassen aktualisiert er die Tages-CSV ungefähr einmal pro Minute. Arbeitsbeginn, Tageswechsel und reguläres Beenden lösen zusätzlich einen Export aus.

## Daten aus einem anderen Ordner übernehmen

Für einen zusätzlichen Datenbestand einen leeren Zielordner verwenden. Die Dateien werden kopiert.

```powershell
.\arbeitszeit.exe --import-dir "D:\Arbeitszeit-Alt" --data-dir "$env:LOCALAPPDATA\Arbeitszeit-Rust-Test"
```

Später dieselbe Installation mit `--data-dir` öffnen. Die Tages- und Tätigkeitsdateien verwenden weiterhin Semikolon-CSV mit Dezimalkomma. Fehlende Tageszeiten müssen anhand der tatsächlichen Arbeitszeiten nachgetragen werden.

## Aus Quellcode bauen

Mit Rust und Windows-C++-Buildtools im Projektordner ausführen.

```powershell
cargo test --locked
.\Build-RustPackage.ps1
```

Mit einer vollständigen MinGW-Umgebung im `PATH` kann alternativ der GNU-Toolchain verwendet werden.

```powershell
.\Build-RustPackage.ps1 -Toolchain stable-x86_64-pc-windows-gnu
```

Die ZIPs `Arbeitszeit-OneClick.zip` und `Arbeitszeit-Rust-x64.zip` werden in `dist` erstellt.

# Arbeitszeit für Windows

## Installieren oder aktualisieren

Das verifizierte x64-MSI installieren und Arbeitszeit im Startmenü öffnen. Neue Daten liegen unter `%LOCALAPPDATA%\Arbeitszeit`. Für den Wechsel von Version 2.1 das vorhandene Profil sichern, prüfen und umstellen. [Enterprise-Deployment](ENTERPRISE-DEPLOYMENT.md)

## Portabel ausprobieren

`arbeitszeit.exe` aus dem versionierten Portable-ZIP entpacken und starten. Beim ersten Start prüft die portable App die üblichen Installationsordner und übernimmt vorhandene Daten in einer Kopie unter `%LOCALAPPDATA%\Arbeitszeit-Rust`.

Wer nur die portable Variante verwendet hat, kann den Tracker im Infobereich beenden und danach das Setup starten. Es verwendet dann den bisherigen portablen Datenordner.

## Bedienung

- **Übersicht** zeigt erfasste Nettozeit, Tagesziel, voraussichtliche Zielzeit, Pause und den Wochenverlauf.
- **Historie** erlaubt Tageskorrekturen samt Pausenzeiten. Tage mit Tätigkeiten ohne Arbeitszeitzeile sind markiert. Wochen- und Monatsberichte öffnen im Browser und lassen sich dort drucken oder als PDF speichern.
- **Tätigkeiten** bietet Suche, Monats- und Projektfilter sowie Projektstunden. Einträge lassen sich rückwirkend anlegen, bearbeiten und löschen. Projekte aus **Aufgaben** stehen zur Auswahl. Projektnamen und Projektnummern können auch frei eingegeben werden.
- **Aufgaben** verwaltet Projekte und Aufgabenlisten mit mehreren To-dos. Für einzelne To-dos lassen sich Datum, Uhrzeit und eine einmalige Windows-Erinnerung einstellen. Der Hintergrundtracker verschickt fällige Erinnerungen auch bei geschlossener Anzeige und holt sie beim nächsten Start nach.
- **Einstellungen** enthält ein helles und dunkles Design, Ziele, Start-Offset, Inaktivitätsschwelle, Pausenfenster und optionalen Windows-Autostart.

Die Erfassung läuft in einem eigenen Hintergrundprozess. Das Schließen des Fensters blendet die Anzeige in den Infobereich aus. Über das Symbol im Infobereich lässt sie sich wieder öffnen oder zusammen mit der Erfassung beenden.

Der Tracker sichert Zustandsänderungen während der Erfassung und prüft ungefähr einmal pro Minute, ob der Tagesexport aktualisiert werden muss. Arbeitsbeginn, Tageswechsel und reguläres Beenden lösen zusätzlich eine Exportprüfung aus.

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
dotnet tool install wix --version 5.0.2 --tool-path target/wix
.\Build-RustPackage.ps1
```

Mit einer vollständigen MinGW-Umgebung im `PATH` kann alternativ der GNU-Toolchain verwendet werden.

```powershell
.\Build-RustPackage.ps1 -Toolchain stable-x86_64-pc-windows-gnu
```

Das versionierte MSI, das Portable-ZIP, die EXE, das SHA-256-Manifest und die SBOM werden unter `dist\<Version>` erstellt. Der lokale Standardbuild ist unsigniert. [Code Signing](CODE-SIGNING.md)

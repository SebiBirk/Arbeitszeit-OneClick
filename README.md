# Arbeitszeit OneClick

Arbeitszeit OneClick ist eine native Rust-Anwendung für Windows. Bedienung und Build stehen in [README-Rust.md](README-Rust.md).

Arbeitszeit OneClick ist eine lokale Arbeitszeiterfassung für Windows. Das Tool
zeichnet Arbeitsbeginn, Arbeitsende und Nettoarbeitszeit auf, berücksichtigt
Inaktivität innerhalb frei konfigurierbarer Pausenfenster und stellt den
aktuellen Tages-, Wochen- und Monatsstand in einer Desktop-Anzeige dar.

Alle Arbeitszeitdaten bleiben lokal auf dem Rechner. Die Anwendung benötigt
keinen Cloud-Dienst und kein Benutzerkonto.

## Funktionen

- automatische Erfassung nach der Windows-Anmeldung bei aktiviertem Autostart
- frei einstellbarer Start-Offset vor der ersten Aktivität des Tages
- konfigurierbare Tages- und Wochenziele
- automatische Pausenerkennung in definierbaren Zeitfenstern
- absolute Pausenintervalle, zum Beispiel `09:01-09:12 (Frühstück)`
- manuelle Pausen und nachträgliche Tageskorrekturen mit genauen Von-bis-Zeiten
- rückwirkende Bearbeitung vergangener Arbeitstage inklusive Start, Ende, Pausen und Notiz
- Erfassung und Nachtragung von Tätigkeiten und Projektbuchungen für ein auswählbares Datum
- Projekte und Aufgabenlisten mit To-dos, Fälligkeit und optionalen Windows-Erinnerungen
- Tages-, Wochen- und Monatsstatistik
- Monats- und Gesamtüberstundensaldo auf Basis der Wochenarbeitszeit
- Export eines erweiterten Arbeitszeitberichts als HTML beziehungsweise PDF
- Benachrichtigung beim Erreichen des Tagesziels
- Autostart beim Windows-Login mit Anzeige im Infobereich
- maschinenweites MSI und Betrieb mit normalen Benutzerrechten

## Schnellinstallation

1. Das versionierte x64-MSI aus der Freigabe beziehen und über [Code Signing und Herkunftsprüfung](CODE-SIGNING.md) verifizieren.
2. MSI mit Installationsrechten bereitstellen und Arbeitszeit anschließend im Startmenü öffnen.
3. Für eine vorhandene 2.1-Installation den beschriebenen Wechsel vorbereiten. [Enterprise-Deployment](ENTERPRISE-DEPLOYMENT.md)

Die OneClick-Installation verwendet standardmäßig diesen Ordner:

```text
%LOCALAPPDATA%\Arbeitszeit
```

Das MSI installiert die Programmdateien unter `%ProgramFiles%\Arbeitszeit`. Der Autostart lässt sich in den Einstellungen aktivieren oder administrativ verwalten.

## Bedienung

Die Anzeige zeigt die aktuelle Nettoarbeitszeit, Pausen und den Fortschritt zum
Tagesziel. Über die Oberfläche lassen sich:

- manuelle Pausen starten und beenden,
- Arbeitsbeginn, Arbeitsende und einzelne Pausenintervalle für heute oder einen vergangenen Tag korrigieren,
- Tätigkeiten für heute oder rückwirkend für einen ausgewählten Tag erfassen,
- Tages- und Wochenziele ändern,
- Start-Offset, Messintervall, Idle-Schwelle und Pausenfenster konfigurieren sowie
- Wochen- und Monatsberichte erzeugen.

Der Start-Offset wird beim ersten erkannten Arbeitsbeginn eines Tages
abgezogen. Bei einem Offset von drei Minuten und einer ersten Aktivität um
`07:05` beginnt die erfasste Zeit somit um `07:02`.

In der Tageskorrektur werden Pausen nicht als Minutensumme bearbeitet. Jede
Pause besitzt eine Kategorie sowie eine genaue Von- und Bis-Zeit. Mehrere
Pausen können hinzugefügt oder einzeln entfernt werden; überlappende und in der
Zukunft endende Intervalle werden abgewiesen. Die Dauerfelder in der CSV werden
anschließend automatisch aus diesen Zeiträumen berechnet.

Über **Korrigieren** wird zuerst der gewünschte Arbeitstag ausgewählt. Vergangene
Tage können vollständig geändert oder, falls sie noch fehlen, neu angelegt
werden. Start, Ende, Pausen, Nettozeit und Überstundenberichte werden danach
automatisch neu berechnet. Im Bereich **Tätigkeiten** bestimmt die Datumsauswahl,
für welchen Tag neue Projekt- und Tätigkeitszeiten gespeichert werden.

## Berichte und Überstunden

Der Arbeitszeitbericht enthält die aktuelle Woche und den laufenden Monat. Er
zeigt Nettozeit, Sollzeit, Monats- beziehungsweise Wochensaldo, Tätigkeiten,
Pausen und die absoluten Pausenintervalle. Zusätzlich wird der Gesamtsaldo ab
dem ersten vorhandenen Datensatz berechnet.

Die Regelarbeitszeit beträgt standardmäßig 40 Stunden pro Woche und kann im
Setup geändert werden. Für Sollzeit und Überstunden wird sie gleichmäßig auf
Montag bis Freitag verteilt. Feiertage und Abwesenheiten werden nicht
automatisch abgezogen.

## Lokale Daten

Die wichtigsten Dateien im Installationsordner sind:

| Datei | Inhalt |
| --- | --- |
| `Arbeitszeiten.csv` | tägliche Arbeitszeiten und Pausen |
| `Arbeitszeit_Taetigkeiten.csv` | erfasste Tätigkeiten und Projektzeiten |
| `taetigkeiten.json` | Tätigkeitsdaten für die Anzeige |
| `todos.json` | Projekte, Aufgabenlisten, To-dos und Erinnerungen |
| `settings.json` | persönliche Einstellungen |
| `state.json` | aktueller Zustand des Trackers |

Die bestehende Struktur von `Arbeitszeiten.csv` bleibt erhalten. Neue Versionen
ergänzen am Ende die Spalte `Pausen_Zeitraeume`; vorhandene Zeilen und auch
unbekannte zusätzliche Spalten werden beim nächsten Speichern übernommen.
Alte CSV- und Settings-Dateien bleiben damit lesbar.

Die CSV-Dateien sollten in Excel nur kurz geöffnet und danach wieder
geschlossen werden, da Excel sie während der Bearbeitung sperren kann.

## Voraussetzungen

- Windows 10 oder 11 (x64)
- Windows PowerShell 5.1 für das Setup

## Paket bauen

Das verteilbare Paket wird mit folgendem Befehl erstellt:

```powershell
.\Build-RustPackage.ps1
```

Das Ergebnis liegt anschließend unter:

```text
dist\2.2.0\Arbeitszeit-OneClick-2.2.0-x64.msi
```

## Tests

```powershell
cargo test --locked
.\tests\Test-Features.ps1
.\tests\Test-Msi.ps1 -PackageDirectory .\dist\2.2.0 -WixPath .\target\wix\wix.exe
```

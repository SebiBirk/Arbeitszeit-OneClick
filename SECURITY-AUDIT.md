# Sicherheitsprüfung 2.2.0

Geprüfter Ausgangsstand ist `0cebfdb` aus der 2.1.6-Entwicklungslinie. Die gemeldete ESET-Inspect-Erkennung C0614 im Arctic-Wolf-Incident 18826651 nennt Registry-Autostart. Der Quellcode bestätigt diesen Mechanismus. Für eine Bewertung der konkret erkannten Datei wären deren Hash, Signatur und Ereignisdaten aus dem SOC erforderlich.

| Priorität | Befund im Ausgangsstand | Maßnahme für 2.2.0 |
|---|---|---|
| Hoch | `Arbeitszeit-Setup.cmd` überschreibt die PowerShell-Ausführungsrichtlinie. `Install-Arbeitszeit-Rust.ps1` entfernt die Herkunftsmarkierung und prüft beim Kopieren lediglich Gleichheit mit der mitgelieferten EXE. | MSI mit Windows-Installer-Transaktion, Authenticode-Option und Herkunftsprüfung vor dem Rollout. |
| Hoch | Der alte Installer registriert eine benutzerbeschreibbare EXE unter HKCU Run und startet sie bei jeder Anmeldung. `platform.rs` startet `reg.exe` und `explorer.exe` über die Programmsuche. | Benutzerautostart per Startup-Verknüpfung, Maschinenrichtlinie, native Windows-Aufrufe und MSI-Programmdateien unter Program Files. |
| Hoch | `store.rs` folgt Verzeichnis- und Dateiumleitungen. `main.rs` schreibt Fehler über einen fest benannten Pfad. | Lokale Pfade und Reparse Points prüfen. Reguläre Dateien über geprüfte Handles lesen. Fehlerdiagnose auf strukturierte Ereignisse begrenzen. |
| Mittel | Der alte Installer beendet passende Prozesse sofort. Tracker und Oberfläche laufen getrennt. | Windows Restart Manager für MSI und kontrolliertes Beenden des integrierten Trackers. |
| Mittel | `store.rs` schreibt CSV-Text ohne Schutz vor Formelauswertung in Tabellenkalkulationen. | Neue CSV-Ausgaben absichern und Rohtexte für den internen Import verlustfrei erhalten. |
| Mittel | `main.rs` ersetzt `state.json` bei jedem Poll. Der Tagesexport ersetzt die vollständige CSV auch bei identischem Inhalt. | Ruhende Sitzungen und identische Exporte ohne Ersetzung behandeln. Relevante Zustandswechsel und ausstehende Tagesexporte weiterhin sofort sichern. |
| Mittel | `ui.rs` bietet ein Screenshot-Argument im Produktionsbinary. | Screenshot-Funktion und zugehörige direkte Bildabhängigkeit entfernen. |
| Mittel | Die Release-Erstellung erfolgt ohne verpflichtende automatisierte Prüfung, SBOM oder Provenienz. | Gesperrte Toolversionen und Actions, Abhängigkeitsprüfung, SBOM, SHA-256 und Attestierungen für die Verteilung. |

SQLite könnte mehrere zusammengehörige Änderungen in einer Transaktion sichern und wachsende Historien effizienter aktualisieren. Dafür wären eine Datums- und Schema-Migration, eine zusätzliche Abhängigkeit sowie eine Lösung für die bisherigen CSV-/JSON-Leser nötig. 2.2.0 behält die bestehenden Formate bei. Atomares Ersetzen je Datei und wiederholbare ausstehende Tagesexporte begrenzen die Folgen eines Prozessabbruchs. Änderungen über mehrere Dateien hinweg bleiben separate Operationen.

## Abhängigkeiten

`cargo audit` identifizierte RUSTSEC-2026-0649, RUSTSEC-2026-0650 und RUSTSEC-2026-0659 in `serde_json` 1.0.154. Das Update auf 1.0.157 beseitigt die drei Meldungen. Der Lockfile enthält jetzt auch die aktualisierten, nicht zurückgezogenen Versionen von `pin-project-lite`, `serde` und `owned_ttf_parser`. Letzteres erforderte `ab_glyph` 0.2.33. Der anschließende RustSec-Lauf meldete null bekannte Schwachstellen. [RustSec zu serde_json](https://rustsec.org/advisories/RUSTSEC-2026-0650.html)

RustSec meldet weiterhin den Wartungsstatus von `chrono` und `ttf-parser`. Die Ausnahmen in `deny.toml` gelten nur für diese beiden Advisory-IDs. Chrono ist Teil der bestehenden Datums- und Kompatibilitätslogik. Der Fontparser verarbeitet die mitgelieferten Schriften der Oberfläche. Die Hinweise zu `glib` und `proc-macro-error` im plattformübergreifenden Lockfile stammen aus dem Linux-GTK-Zweig der Tray-Abhängigkeit. Sie sind im geprüften x64-Windows-Graph nicht aktiv. Der Windows-Scan mit `cargo deny` hat Advisory-, Lizenz-, Paket- und Quellenrichtlinien bestanden. [Chrono-Advisory](https://rustsec.org/advisories/RUSTSEC-2026-0543.html) · [ttf-parser-Advisory](https://rustsec.org/advisories/RUSTSEC-2026-0192.html)

## Laufzeitgrenzen

- Die FFI-Aufrufe beschränken sich auf Win32-Datei- und Prozessmechanismen, Zeit seit letzter Eingabe, Benutzerordner, Mutex, eine Maschinenrichtlinie, Shell-Verknüpfungen, Tray-Anzeige und Windows-Dialoge. Mutex- und COM-Ressourcen werden nach Gebrauch freigegeben.
- Die Anwendung beschränkt implizite DLL-Ladevorgänge nach dem Start auf System32. Für MSVC aktiviert die Build-Konfiguration Control Flow Guard und das CET-Kompatibilitätsflag. Windows erzwingt die verfügbaren Schutzmechanismen je nach Plattform und Richtlinie. Portable Programmdateien bleiben in der Verantwortung des Benutzers.
- Normale Anwendungsvorgänge verwenden feste Dateinamen unter der Datenwurzel. Exporte verwenden intern generierte Dateinamen. Import und benutzerdefinierte Datenwurzeln sind explizite lokale Eingaben. Die Anwendung prüft Verzeichnis-Handles, sperrt Umbenennungen während kritischer Zugriffe und öffnet Dateireparsepunkte ohne sie zu verfolgen. Profile mit umgeleiteten Datenwurzeln auf UNC oder über Junctions benötigen einen regulären lokalen Datenordner.
- Eine andere Anwendung im gleichen Windows-Konto hat grundsätzlich Zugriff auf dessen Arbeitszeitdaten. Individuelle Profilordner isolieren verschiedene Benutzer über NTFS-ACLs. Historische gemeinsame Verzeichnisse und konkurrierende Legacy-Schreiber bleiben betrieblich zu trennen. Die lokalen Logs sind für Diagnose bestimmt und durch den jeweiligen Benutzer veränderbar.
- Bei einem regulären Trackerstopp werden ausstehende Tagesdaten exportiert. Bei beendetem Prozess durch Stromausfall oder erzwungenen Neustart zählt der letzte erfolgreiche Checkpoint. Eine XP-/Server-Altinstallation, verschiedene parallele Sitzungen desselben Kontos sowie fremde Grafiktreiber gehören zur erweiterten Rollout-Validierung.
- Die PowerShell-Pakete früherer Versionen bleiben als Altquellen und Kompatibilitätsreferenz im Repository. Der 2.2-Build verteilt ausschließlich MSI und portables Rust-Binary.

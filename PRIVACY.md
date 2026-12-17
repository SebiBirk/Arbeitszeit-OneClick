# Datenschutz

Arbeitszeit funktioniert offline und verwendet weder Konten noch Telemetrie oder Cloud-Schnittstellen. Windows meldet über `GetLastInputInfo` ausschließlich den Zeitpunkt der letzten Eingabe in der Anmeldesitzung. Die App speichert keine einzelnen Eingaben, Bildschirmaufnahmen, geöffneten Programme oder Webseiten.

| Datei | Inhalt und Zweck |
|---|---|
| `state.json`, `Arbeitszeiten.csv` | Arbeitsbeginn, Ende, Netto- und Pausenzeiten, Korrekturen und freiwillige Notizen |
| `taetigkeiten.json`, `Arbeitszeit_Taetigkeiten.csv` | Datum, Zeitaufwand, Projekt und Beschreibung der Tätigkeiten |
| `todos.json` | Projekte, Aufgaben, Fälligkeiten und Erinnerungsstatus |
| `settings.json` | Arbeitszeitziele, Pausenfenster, Inaktivitätsschwelle, Erinnerungs- und Anzeigeeinstellungen |
| `reports\` | Auf Anforderung exportierte HTML-Arbeitszeitberichte. PDF-Dateien entstehen bei Auswahl im Browser. |
| `arbeitszeit-events*.jsonl` | UTC-Zeit, Version, Komponente und Ereigniskennung. Dateipfade, Projekt- und Aufgabeninhalte werden ausgelassen. |

Der MSI-Standard ist `%LOCALAPPDATA%\Arbeitszeit`. Die portable Variante verwendet `%LOCALAPPDATA%\Arbeitszeit-Rust`. Bei einem Upgrade hat der in der Vorgängerversion konfigurierte lokale Datenpfad Vorrang. Die Migration legt eine Kopie in `%LOCALAPPDATA%\Arbeitszeit-Backups` ab. Reguläre MSI-Upgrades und Deinstallationen lassen Benutzerdateien bestehen. Die App rotiert ihre Ereignisdatei bei 128 KiB und bewahrt eine vorherige Datei auf.

Die Standardablage erbt die Profil-ACL. Der jeweilige Benutzer, System und berechtigte Administratoren können auf Daten zugreifen. Für benutzerdefinierte und historische Ablagen muss die IT die geerbten Rechte je Benutzer prüfen. Die Daten sind auf Anwendungsebene unverschlüsselt. Der Report wird über die in Windows zugeordnete Anwendung geöffnet. Deren Netzwerkverhalten und der PDF-Speicherort unterliegen ihrer eigenen Konfiguration.

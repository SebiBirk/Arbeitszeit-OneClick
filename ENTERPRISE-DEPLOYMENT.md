# Enterprise-Deployment

Das x64-MSI installiert maschinenweit unter `%ProgramFiles%\Arbeitszeit`. Windows Installer beziehungsweise Intune führt die Pakettransaktion mit Installationsrechten aus. Die EXE läuft im interaktiven Benutzerkonto mit dessen normalen Rechten. Program Files erbt die Windows-ACL, die Standardbenutzern Lese- und Ausführungsrechte gibt. Prüfe bei übernommenen oder angepassten Hosts die effektiven ACLs von Program Files und dem Arbeitszeit-Unterordner vor dem Rollout.

## Intune

Prüfe Herausgeber oder attestierte Prüfsumme vor Aufnahme in Intune. Stelle das MSI als Win32-App im Systemkontext für x64 bereit. Nutze als Erkennung den MSI-Produktcode oder den Versionswert `HKLM\SOFTWARE\Arbeitszeit\Installer\Version` in der 64-Bit-Registrierung. Ermittle den Produktcode aus der Tabelle `Property` des jeweiligen MSI. Ein späterer Release hat einen neuen Produktcode und denselben Upgrade-Code.

```text
msiexec.exe /i "Arbeitszeit-OneClick-2.2.0-x64.msi" /qn /norestart /L*v "%ProgramData%\Arbeitszeit-Install.log"
msiexec.exe /x {PRODUKTCODE} /qn /norestart /L*v "%ProgramData%\Arbeitszeit-Uninstall.log"
```

Für ein Upgrade denselben Installationsaufruf mit dem neuen MSI verwenden. Intune soll `0` als Erfolg, `3010` als Erfolg mit erforderlichem Neustart und `1618` als Wiederholung behandeln. Windows Installer verwendet Restart Manager und führt Major Upgrades innerhalb der Installations- und Rollback-Transaktion aus. Bei einem Wartungsfenster lassen sich Erfassung und Anzeige im Infobereich gemeinsam beenden. Ist nur der Tracker aktiv, kann der angemeldete Benutzer `arbeitszeit.exe --managed --stop-tracker` starten. Ein laufender Prozess in einer anderen Sitzung kann einen aufgeschobenen Dateiaustausch und Neustart erfordern. [Intune Win32 Apps](https://learn.microsoft.com/en-us/intune/app-management/deployment/add-win32) · [Windows Installer und Restart Manager](https://learn.microsoft.com/en-us/windows/win32/msi/using-windows-installer-with-restart-manager)

## Wechsel von OneClick 2.1

1. Über **Erfassung und Anzeige beenden** den alten Prozess regulär schließen.
2. Das geprüfte MSI installieren. Der Windows Installer schreibt keine Dateien in Benutzerprofile.
3. Im betroffenen Benutzerprofil `installer\Migrate-ArbeitszeitOneClick.ps1` aus einer geprüften Kopie des Repositorys ausführen. Der Helfer validiert den bestehenden Datenordner, sichert und prüft die historischen Dateien, aktualisiert passende Anzeigeverknüpfungen und entfernt erkannte Run-Werte der alten Installation. Das alte Programm und seine Installationskonfiguration ermöglichen die Rückkehr auf 2.1. Bei PowerShell-Richtlinien muss die IT den Helfer nach dem üblichen Unternehmensprozess freigeben oder signieren.
4. Arbeitszeit aus dem Startmenü öffnen und vorhandene Tage, Tätigkeiten, Aufgaben und Einstellungen prüfen. Die Ordnerauswahl bleibt über `%LOCALAPPDATA%\Programs\Arbeitszeit\installation.json` erhalten. Der MSI-Standard für neue Profile ist `%LOCALAPPDATA%\Arbeitszeit`. Für alte Daten ohne OneClick-Installationskonfiguration stehen `--data-dir` und `--import-dir` zur Verfügung.

## Autostart und Protokolle

Der Benutzer kann in der App eine Verknüpfung im persönlichen Windows-Autostartordner anlegen oder entfernen. Die App liest die Maschinenrichtlinie `HKLM\SOFTWARE\Policies\Arbeitszeit\DisableAutostart` als DWORD. Wert `1` deaktiviert die Einstellung und beendet Starts mit `--login` vor dem Öffnen des Datenordners. Die IT kann für verwaltete Profile eine Verknüpfung zum installierten Binary mit `--managed --login` im persönlichen Autostartordner verteilen und über dieselbe Richtlinie aussetzen. Die App wertet die Richtlinie auch bei einer vorhandenen Verknüpfung aus. Nach Deinstallation können benutzereigene Verknüpfungen im Profil verbleiben. Verwaltete Verknüpfungen lassen sich über die Verteilung entfernen.

`arbeitszeit.exe` startet bei Bedarf eine zweite Instanz desselben absoluten Programmpfads mit `--tracker`. Der getrennte Tracker erhält die Erfassung bei beendeter Anzeige. Installations-, Upgrade- und Deinstallationsdiagnosen stehen in den mit `/L*v` angegebenen MSI-Protokollen und den Windows-Installer-Ereignissen. Pro Profil protokolliert die Anwendung Start, reguläres Ende, Einstellungen, Autostart, Import und Trackerfehler in `arbeitszeit-events.jsonl`. Für SOC-Korrelation enthalten die Ereignisse die UTC-Zeit und die Programmversion.

# Code Signing und Herkunftsprüfung

Die IT provisioniert das Authenticode-Zertifikat mit Code-Signing-EKU und zugehörigem Schlüssel im Zertifikatspeicher des Build-Kontos oder über einen angebundenen Hardwareanbieter. Der Build akzeptiert den herausgeberbezogenen Zertifikatsfingerabdruck, den absoluten SignTool-Pfad aus dem Windows SDK und den freigegebenen RFC-3161-Dienst. Er signiert die EXE vor dem Einbetten und anschließend das MSI. SignTool überprüft beide Signaturen und den Zeitstempel. [Microsoft SignTool](https://learn.microsoft.com/en-us/dotnet/framework/tools/signtool-exe)

```powershell
.\Build-RustPackage.ps1 -SignToolPath $signTool -SigningThumbprint $publisher -TimestampUrl $timestamp
```

Die Standardausgabe trägt in `BUILD-INFO.json` den Status `UNSIGNED`. Im optionalen CI-Signierlauf prüft ein kurzlebiger GitHub-Runner zuerst das getestete, attestierte Paket. Danach bezieht er per OIDC ein extern bereitgestelltes, exportierbares Unternehmenszertifikat aus Azure Key Vault. Der Workflow importiert es für den Signierlauf und entfernt anschließend PFX und Schlüssel aus dem Runner. Für Hardwarezertifikate bleibt die oben gezeigte Variante mit einem von der IT verwalteten SignTool verfügbar. [Azure Key Vault-Zertifikatexport](https://learn.microsoft.com/en-us/azure/key-vault/certificates/how-to-export-certificate)

Die Umgebung `enterprise-signing` muss vor Nutzung auf freigegebene Release-Tags und manuelle Freigabe beschränkt werden. Konfiguriere `AZURE_SIGNING_CLIENT_ID`, `AZURE_SIGNING_TENANT_ID`, `AZURE_SIGNING_SUBSCRIPTION_ID`, `KEY_VAULT_NAME`, `KEY_VAULT_CERT_SECRET`, `KEY_VAULT_CERT_VERSION`, `SIGNING_THUMBPRINT` und `TIMESTAMP_URL`. Begrenze die Azure-Identität auf den OIDC-Subject dieser Umgebung und auf Lesezugriff für das konkrete Zertifikat-Secret. Für Veröffentlichung verwendet der Workflow die separate Umgebung `release`. Konfiguriere dort ebenfalls die Freigabe durch einen Verantwortlichen. [GitHub OIDC für Azure](https://docs.github.com/en/actions/how-tos/secure-your-work/security-harden-deployments/oidc-in-azure)

## Prüfung vor Installation oder Update

Bei signierten Paketen prüft die IT die Windows-Vertrauenskette und den über einen getrennten IT-Kanal freigegebenen Herausgeberfingerabdruck. Für unsignierte CI-Ausgaben prüft die IT die Attestierung des Manifests gegen Repository und Workflow sowie den zugehörigen Quell-Commit und das freigegebene Tag. Danach vergleicht sie die Paketdatei mit dem attestierten SHA-256. Der Wert aus einem ungeprüften Download dient allein zur Übertragungsprüfung.

```powershell
gh attestation verify .\SHA256SUMS.txt --repo SebiBirk/Arbeitszeit-OneClick --signer-workflow SebiBirk/Arbeitszeit-OneClick/.github/workflows/security-release.yml
.\installer\Verify-ArbeitszeitArtifact.ps1 -Path $msi -TrustedSha256 $verifiedDigest
.\installer\Verify-ArbeitszeitArtifact.ps1 -Path $msi -PublisherThumbprint $publisher
```

Das Prüfsystem führt den Helfer aus einer zuvor geprüften Quelle aus. In Intune wird das verifizierte MSI aus einer administrativ geschützten Ablage aufgenommen. `SHA256SUMS.txt` erfasst MSI, ZIP, eigenständige EXE, SBOM, Lizenzhinweise und Build-Informationen. Der Workflow attestiert das Manifest und die einzelnen Dateien. Ein lokaler Build kann durch Unternehmenssignatur oder einen separat autorisierten Hash freigegeben werden. [GitHub Artifact Attestations](https://docs.github.com/en/actions/how-tos/secure-your-work/use-artifact-attestations/use-artifact-attestations)

Cargo und WiX sind im Workflow fest versioniert. `Cargo.lock`, Build-Informationen und Attestierungen verknüpfen die Binärdateien mit Quellstand und Toolchain. WiX-Paketkennungen, ZIP-Zeitangaben, die Runner-Umgebung und optionale Signaturzeitstempel können die Bytes zwischen Builds verändern.

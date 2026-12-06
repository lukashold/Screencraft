# Windows SmartScreen & Code Signing – Anleitung für Screencraft

## Warum erscheint Windows SmartScreen („Der Computer wurde durch Windows geschützt“)?

Windows prüft jede aus dem Internet heruntergeladene `.exe`-Datei (über das *Mark-of-the-Web*-Attribut) auf eine **vertrauenswürdige Authenticode-Signatur**. Ohne gültiges Zertifikat warnt Windows SmartScreen auf jedem fremden PC – unabhängig vom Programmcode.

Folgende Verbesserungen sind bereits fest in Screencraft v0.2.0 integriert:
- Vollständige Windows-Versionsinfos (`ProductName`, `CompanyName`, `FileDescription`) und Anwendungs-Manifest (`asInvoker`, Per-Monitor-V2 DPI) in `screencraft.exe`.
- UAC-freie Installation (`PrivilegesRequired=lowest`) – kein zusätzlicher orangefarbener Admin-Dialog („Unbekannter Herausgeber“) beim Installieren.
- Gebündeltes `ffmpeg.exe` (x64 & natives ARM64) + statische C-Runtime (`+crt-static`) – keine Nachinstallationen auf fremden PCs nötig.
- Fertige **MSIX**-Pakete und fertige **Code-Signing-Schritte** in `.github/workflows/build.yml`.

Um die SmartScreen-Meldung **dauerhaft auf allen fremden Windows-PCs komplett zu entfernen**, stehen zwei **100 % kostenlose** offizielle Wege bereit:

---

## Weg 1 (Empfohlen, 0 €, sofort 0 SmartScreen-Warnungen): Microsoft Store (MSIX)

Microsoft signiert Apps aus dem Microsoft Store automatisch mit dem eigenen Microsoft-Zertifikat. Einzelentwickler-Konten sind kostenlos.

1. Kostenloses Einzelentwickler-Konto bei [Microsoft Partner Center](https://partner.microsoft.com/dashboard) anlegen und „Screencraft“ reservieren.
2. In den GitHub-Repository-Secrets (`Settings → Secrets and variables → Actions`) eintragen:
   - `MSIX_IDENTITY_NAME`: dein reservierter Paketname aus dem Partner Center
   - `MSIX_PUBLISHER`: deine Publisher-ID (z. B. `CN=...`) aus dem Partner Center
3. Beim nächsten Release baut GitHub Actions automatisch fertige `Screencraft-0.2.0-x64.msix` und `Screencraft-0.2.0-arm64.msix` (inkl. `ffmpeg.exe`).
4. Beide `.msix`-Dateien im Partner Center hochladen → Nutzer auf **jedem Windows-PC** installieren Screencraft direkt aus dem Microsoft Store **ohne eine einzige Sicherheitswarnung**.

---

## Weg 2 (0 € für Open-Source `.exe`-Downloads): SignPath Foundation

Für direkte `.exe`-Installer-Downloads von GitHub Releases bietet die **SignPath Foundation** kostenloses Code-Signing für öffentliche MIT-Open-Source-Projekte:

1. Kostenlosen OSS-Antrag auf [signpath.org](https://signpath.org/) für `https://github.com/lukashold/Screencraft` stellen.
2. Nach Freischaltung im GitHub-Repository folgende Secrets hinterlegen:
   - `SIGNPATH_API_TOKEN`
   - `SIGNPATH_ORG_ID`
3. GitHub Actions signiert `Screencraft-Setup-*-x64.exe` und `Screencraft-Setup-*-arm64.exe` automatisch bei jedem Build.

---

## Weg 3 (Optional, eigenes PFX-Zertifikat)

Falls ein eigenes OV-/EV-Zertifikat vorliegt, einfach diese beiden GitHub-Secrets setzen:
- `WINDOWS_CERT_BASE64`: Base64-kodierte `.pfx`-Datei
- `WINDOWS_CERT_PASSWORD`: Passwort der `.pfx`-Datei

GitHub Actions signiert damit automatisch `screencraft.exe`, den Installer (`Screencraft-Setup-*.exe`) und den Uninstaller inklusive RFC-3161-Zeitstempel.

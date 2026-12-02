# Handoff: Stand der Arbeit (15.10.2026)

Dieses Dokument übergibt den Projektstand an die nächste Session, z. B. eine lokale. Die
verbindlichen Arbeitsregeln stehen in [`CLAUDE.md`](CLAUDE.md): Review-Abnahme, Branches,
Vorgaben des Auftraggebers und technische Regeln. Den vollständigen Review-Verlauf mit allen
offenen Befunden zeigt [`docs/reviews/README.md`](docs/reviews/README.md).

## Kurzüberblick

Tessera ist ein Tiling-Window-Manager für Windows im Stil von komorebi, geschrieben in Rust.

| Bestandteil | Programm | Crates |
|---|---|---|
| Fenster-Manager | `tessera.exe` | `crates/daemon` |
| Kommandozeile | `tesserac.exe` | `crates/cli` |
| Statusleiste | `tessera-bar.exe` | `crates/bar` |
| Wallpaper, RGB, Widgets | `tessera-fx.exe` | `crates/fx`, `crates/rgb` |
| Einstellungen | `tessera-settings.exe` | `crates/settings` |
| Gemeinsame Bibliotheken | – | `crates/core`, `config`, `ipc`, `common` |
| Versionsressourcen beim Build | – | `crates/build` |

Die Doku liegt in `docs/`. Eine Funktionsliste steht im README.

## Branches

- **Release-Kanal:** `main`, der Standard-Branch (seit 15.10.2026, vorher
  `claude/windows-window-manager-multimonitor-c4z0gh`). Releases entstehen per Release-PR
  `dev` → `main` (Merge-Commit), den Claude nach der Release-Regel öffnet und merged; der Push
  auf `main` baut, setzt das Tag `vX.Y.Z` und veröffentlicht. Ein von Hand gepushtes Tag geht
  weiterhin, muss aber auf `main` liegen. Jeder Push auf `dev` baut einen Testbuild (Buildnummer
  = Zahl der Commits, auf helen im Buildordner). Ablauf und Regel in
  [`docs/releasing.md`](docs/releasing.md).
- **Entwicklung:** `dev`. CI läuft bei Pushes auf `main`/`dev` und bei jedem PR mit allen Jobs;
  Dependabot zielt auf `dev`. Die Jobs laufen auf eigenen Runnern auf helen (Windows-Runner in der Sitzung des Nutzers,
  Label `[self-hosted, windows, helen]`; Linux über ARC, `helen-linux`), solange die Repo-Variable
  `CI_RUNNER` den Wert `helen` hat. Ist helen aus, löscht ein Wächter (Homelab) sie, und die Jobs
  laufen auf GitHub (`windows-latest`, `ubuntu-latest`). Jobs, die schon für helen eingereiht
  waren, wechseln nicht nachträglich und warten, bis helen zurück ist (GitHub bricht sie nach 24 h
  ab). Das Linux-Image (`helen/actions-runner`, Dockerfile auf helen) bringt build-essential, curl,
  tar und coreutils mit; jeder Windows-Runner hat eigene Rust-Ordner (`CARGO_HOME`/`RUSTUP_HOME`),
  `dtolnay/rust-toolchain` stellt sich also nicht gegenseitig um. Für den Paketbau braucht der
  Windows-Runner das .NET SDK und Zugang zu `api.nuget.org`: WiX wird je Job von dort in den
  temporären Ordner des Jobs geladen.
- **Übernahme:** Feature-, Fix- und Dependabot-PRs nach `dev`, Releases per PR `dev` → `main`;
  gemergt wird nach bestandenem Review und grüner CI (Automerge, siehe oben).

## Review-Stand

Alle Phasen sind bestanden (Schwelle 8.5). Angegeben ist der letzte Versuch.

| Phase | Note |
|---|---|
| 1 Core | 8.9 |
| 2 Konfiguration, IPC, CLI | 9.0 |
| 3 Daemon | 8.9 |
| 4 Bar | 8.9 |
| 5 Wallpaper/RGB | 9.1 |
| 6 Einstellungen (inkl. Politur und Scry-Design) | 8.8 |
| 7 Doku, CI, Release | 9.2 |
| 8 Community-Regeln (komorebis `applications.json`) | 8.9 |
| 9 Wallpaper-Widgets (Audio-Trace) | 9.0 |
| 10 Desktop-Icons | 9.1 |
| 11 Wallpaper-Canvas über alle Monitore, Bild/Video | 9.3 |
| 12 RGB-Canvas | 9.1 |
| 13 Stapel-Gruppen in Regeln | 9.1 |

Alle Korrekturen nach den ersten Abnahmen sind in Nachtrags-Reviews derselben Phasen geprüft
(Stand 16.10.2026). Offen sind nur niedrige Befunde; sie stehen unter „Offene Punkte“ in
`docs/reviews/README.md` (u. a. P1v8-N1 bis N4, P3v6-N1 bis N3, P13v2-N1 bis N3, P5v9-N2,
P11v4-N1).

## Seit dem letzten Release-Stand neu (alles auf `dev`)

- **Community-Regeln:** komorebis `applications.json` wird automatisch und regelmäßig
  importiert. Steuerung über `[community_rules]`, `tesserac rules community` und
  `tesserac rules update`, in den Einstellungen unter „App rules“.
- **Wallpaper-Widgets:** Audio-Trace im Stil eines Herzmonitors, konfiguriert über
  `[[wallpaper.widgets]]`, mit Beat-Erkennung. In den Einstellungen: Wallpaper → Widgets.
- **Wallpaper über alle Monitore:** `span = "desktop"` legt eine Leinwand über den ganzen
  Desktop; Effekte laufen an Monitorgrenzen nahtlos weiter, ohne zusätzliche GPU-Zeit.
- **Bild- und Video-Hintergründe** (WIC bzw. Media Foundation, GPU-Dekoder mit Rückfall).
- **RGB:**
  - neue native Treiber für Gigabyte RGB Fusion 2 (ITE `048d:8297`) und HyperX QuadCast S;
  - Corsair H115i Platinum über die Platinum-Familie von `corsair-hydro`;
  - RAM und Grafikkarte über OpenRGB, zwei gleiche RAM-Riegel über `match = "Name #2"`;
  - OpenRGB lässt nativ angesteuerte Geräte aus (`auto_add`);
  - **RGB-Canvas:** Geräte in Desktop-Pixeln anordnen (Einstellungen: Editor „Device layout“
    mit Live-Vorschau), damit die Effekte zum Wallpaper passen.
- **Desktop-Icons:**
  - Deckkraft, Ein- und Ausblenden und Auto-Hide, konfiguriert über `[desktop_icons]`;
  - Befehle `toggle-desktop-icons`, `show-desktop-icons` und `hide-desktop-icons`.
- **Einstellungsoberfläche überarbeitet** (16.10.2026, vom Auftraggeber vorgezogen): feste und
  bekannte Wertemengen als Auswahlfelder, nur geltende Felder (RGB je Backend, Bar-Widgets je
  Art), Längen mit `px`/`%`, Gestaltung wie die Einstellungen von Scry, aber kompakt (Tabelle in
  `docs/settings.md`, Abschnitt „Look“).
- **Regeln:** `float` zwingt keine Popups, Menüs oder Tool-Fenster mehr in die Verwaltung (wie
  komorebi); erzwingen geht mit `manage`/`tile`. Winzige Geometrien in Pixeln lösen eine Warnung
  aus („did you mean percent?“).
- **Stapel-Gruppen in Regeln** (Wunsch vom 15.10.2026): `stack = "<gruppe>"` in `[[rules]]`
  legt Fenster derselben Gruppe pro Workspace in einen gemeinsamen Stapel; in den Einstellungen
  das Feld „Stack group“ auf der Seite „App rules“. Abnahme als Phase 13.
- **Autostart-Schalter:** in den Einstellungen unter System → Daemon → Startup; `tesserac
  autostart` weist auf eine erhöhte geplante Aufgabe hin.
- **Upgrade bei laufendem Tessera:** Alle Programme schließen sich für den Restart Manager
  sauber; die Einstellungen lehnen bei ungespeicherten Eingaben ab. Alle EXEs tragen eine
  Versionsressource mit Icon.
- **Tests:** Alle Tests nutzen einen eigenen IPC-Namespace (`TESSERA_IPC_NAMESPACE`) und
  erreichen einen laufenden Tessera nicht mehr; `cargo test --workspace` ist auf dem Rechner des
  Auftraggebers bei laufendem Tessera sicher.
- **Taskbar-Widget der Bar** (Wunsch vom 03.11.2026): `taskbar` zeigt die offenen Fenster als
  Programm-Icons, nach exe gruppiert und gestapelt, auch die von Tessera versteckten; `scope`
  (`all`/`monitor`/`workspace`), `icon_size`; Klick holt das Programm nach vorn, Rechtsklick
  listet seine Fenster. Neuer Befehl `focus-window <handle>`. Abnahme als Phase 4, Versuch 7.
- **Always on top in Regeln** (Wunsch vom 28.11.2026): `always_on_top = true` hält ein Fenster
  über allen anderen, `false` nimmt es einem Fenster, das sich selbst nach oben setzt; ohne den
  Schlüssel bleibt alles wie bisher. Rückgabe beim Freigeben, beim Beenden und nach einem Absturz
  (Recovery-Liste). In den Einstellungen unter „App rules“ → „More options“. Phase 16, Versuch 1
  mit 8.9 bestanden; die vier niedrigen Befunde sind behoben (nicht nachgeprüft). `false` gilt
  nicht für Dialoge (besitzte Fenster), sie folgen ihrem Fenster. Seit 01.12.2026 auf dem
  aktuellen `dev`-Stand (der frühere PR #16 war nie gemergt) und ausdrücklich auch für App-Gruppen.
- **Scratchpad-Optionen** (Wunsch vom 01.12.2026): `[scratchpad]` mit `monitor` (an einen Monitor
  anpinnen), `always_on_top` (Scratchpad-Fenster bleiben oben; eine Regel des Fensters gewinnt) und
  `hide_on_focus_loss` (blendet aus, sobald ein anderes Fenster den Fokus bekommt; eigene Dialoge
  und Popups nicht, ein zweites verwaltetes Fenster desselben Programms schon). In den Einstellungen unter „Layout & gaps“ → „Scratchpad“. Abnahme als
  Nachtrag von Phase 16.
- Die Windows-Taskleiste selbst zu ersetzen (wie TranslucentTB) ist gestrichen, der Auftraggeber
  bleibt bei TranslucentTB.
- **Homelab-Statuskacheln** (Wunsch vom 28.11.2026, Vorlage: Infoleiste der Homepage): sieben
  Wallpaper-Widgets `kubernetes`, `glances`, `crontab-ui`, `backup-ui`, `gatus`, `argocd` und
  `komodo`, jede Kachel frei platzierbar (kein Kombi-Widget). Neue Crate `tessera-homelab`
  (Abfragen über WinHTTP, Auswertung, Layout); fx rastert mit Direct2D und öffnet bei Klick die
  App (Raw Input nur, solange eine Kachel mit Link sichtbar ist). Zugangsdaten aus
  Standardpfaden (`apps/server/<kind>/api-tessera/<FELD>`, gemeinsame Namensregel der
  Latinum-Apps) oder als `vault:`/`credman:`/`env:`-Verweis; der Daemon schreibt die App-Liste
  für Castellan (`%LOCALAPPDATA%\Latinum\credentials\tessera.json`), die Einstellungen haben
  System › Credentials. Doku: `docs/wallpapers.md`, Abschnitt „Widgets: homelab status tiles“.
  Abnahme als Nachtrag zu Phase 9.
- **Stream-Deck-Plugin** (Wunsch vom 01.12.2026): neue Crate `tessera-streamdeck`, ein eigenes
  Programm, das die Stream-Deck-App startet (SDK 2, WebSocket zu 127.0.0.1). Je Taste eine
  Homelab-Kachel der Arten von Tessera, gezeichnet als SVG; kurz drücken öffnet die App, lang
  drücken fragt neu ab. **Eigenständig (Entscheidung vom 02.12.2026):** Jede Taste wird in der
  Stream-Deck-App eingerichtet (Art, Adresse, Name, Spalte, eigener Link, Zugangsdaten-Verweise,
  Erweitert); das Plugin liest nichts aus Tessera. Es fragt selbst ab (Kachel-Quelle von
  `tessera-homelab`, WinHTTP) und liest die Zugangsdaten wie Tessera aus der
  Anmeldeinformationsverwaltung. **Bestätigung je Rechner:** Eine Kachel wird erst abgefragt
  (und bekommt Zugangsdaten), wenn sie auf diesem Rechner bestätigt ist: Adresse auf der
  Einstellungsseite eingetragen, oder die Seite nennt den Host und man drückt „Bestätigen“
  (Schutz gegen Tasten aus fremden Profilen, Befund H1 aus Phase 17 Versuch 3). Die Seite zeigt
  außerdem die Hinweise von `tessera validate`. Eigene App-Liste für Castellan aus den bestätigten
  Kacheln, die in den letzten 30 Tagen auf einer Taste zu sehen waren (gemerkt in den globalen
  Einstellungen des Plugins): `%LOCALAPPDATA%\Latinum\credentials\tessera-streamdeck.json`. Die
  CI baut `Tessera-StreamDeck-<version>-windows-x64.streamDeckPlugin` (Doppelklick installiert).
  Doku: `docs/streamdeck.md`. Abnahme als Phase 17 (Versuch 2: 8.91, bestanden; der Umbau als
  Nachtrag, Versuch 3: 7.98, nicht bestanden).

## Nächste Schritte (in dieser Reihenfolge)

1. **Release-PR `dev` → `main`**, wenn die Release-Regel in `docs/releasing.md` es sagt; Claude
   merged (seit 28.11.2026, vorher der Auftraggeber). Das nächste Release muss größer als 0.6.0
   sein (0.6.0 haben schon Testbuilds getragen).
2. **Hardware-Test** am Rechner des Auftraggebers mit dem lokal gebauten MSI 0.1.0.12 (`dist\`,
   Checkliste unten). Befunde daraus beheben.
3. Die offenen niedrigen Befunde aus `docs/reviews/README.md` abarbeiten.
4. **Release:** Der Merge nach `main` baut und veröffentlicht automatisch (Ablauf in
   `docs/releasing.md`).
5. **Nach dem Release:** Politur der Einstellungsanwendung (laut Auftraggeber kein
   Release-Hindernis, solange sie funktioniert).

Jede wesentliche Änderung braucht wieder einen Review-Agenten (siehe `CLAUDE.md`).

## Test-Checkliste unter Windows (Windows 11 25H2)

Tessera läuft seit dem 14.10.2026 auf dem Rechner des Auftraggebers (MSI-Installation unter
`C:\Program Files\Tessera`, Daemon, Bar, fx und Einstellungen). Rückmeldung vom 15.10.2026:
bisher nur Komfort-Punkte, die bereits geklärt sind. Das Settings-UI braucht optisch noch
Arbeit, das ist aber kein Release-Hindernis, solange es funktioniert. Die Neuerungen auf `dev`
waren dort noch nicht installiert.

**Vor den RGB-Tests SignalRGB beenden** (es steuert dieselben Geräte).

- [ ] `tesserac fx usb-devices`: Werden H115i Platinum (`1b1c:0c17`), Fusion-Controller
  (`048d:8297`) und QuadCast S erkannt? Bitte die **Text**-Ausgabe weitergeben; die JSON-Ausgabe
  enthält Seriennummern.
- [ ] **RGB:**
  - [ ] Gigabyte X570 AORUS ELITE (`backend = "gigabyte-fusion2"`): Zonen und D_LED-Header,
    Farbe, nach Standby/Aufwachen wieder auf dem eigenen Effekt, Rückgabe beim Beenden.
  - [ ] HyperX QuadCast S (`backend = "hyperx-mic"`): Flackern, Verzögerung, Rückkehr zur
    eigenen Beleuchtung beim Beenden, Aufnahme ungestört.
  - [ ] H115i Platinum (`backend = "corsair-hydro"`, Platinum-Familie): Pumpe und beide
    Lüfter, Farbe, Rate, Zurücksetzen beim Beenden.
  - [ ] QMK mit SignalRGB-Firmware (GMMK V2 96 ISO), ggf. mit `layout_file`.
  - [ ] Roccat Kone Aimo (`backend = "roccat"`): LED-Reihenfolge, Rückgabe an den eigenen
    Effekt beim Beenden.
  - [ ] RAM und Grafikkarte über das `openrgb`-Backend (OpenRGB als SDK-Server): Heißen die
    Riegel in OpenRGB gleich, bindet „… #2“ den zweiten? Werden Mikrofon und Mainboard nicht
    doppelt angesteuert?
  - [ ] WLED.
  - [ ] **Gerätestatus** (0.4.0): Zeigt die RGB-Seite (Reiter *Lighting*) unter jedem Gerät den
    passenden Punkt und Grund? WLED „Regal“ (10.3.0.253, schwaches WLAN) sollte „Not answering ·
    network or device – not Tessera“ zeigen, solange es nicht antwortet, und grün werden, wenn
    es wieder antwortet; USB-Kabel eines Geräts ziehen → „Not found“; **Retry now** und
    `tesserac fx rgb-status` / `rgb-retry` ausprobieren.
  - [ ] **RGB-Canvas:** Geräte im Editor „Device layout“ anordnen; passen die Farben zum
    Wallpaper, auch über drei Monitore (`aurora` bleibt rund)? Folgt die Ansicht beim Umordnen
    der Monitore und beim Wechsel des Hauptmonitors, stimmen die Monitornamen?

  Details stehen in `docs/rgb.md` unter „needs hardware verification“.
- [ ] **Wallpaper:**
  - [ ] `span = "desktop"`: nahtlos über alle Monitore (auch gemischte DPI, Hochkant),
    GPU-Last wie vorher;
  - [ ] Bild- und Video-Hintergrund, auch Video nach Standby und über Stunden;
  - [ ] Parallax-Overlay mit echtem Cursor über mehrere Monitore;
  - [ ] Audio-Trace mit echter Musik (Beat-Treue, Glow bei 100 %/200 %, Last bei ruhender Maus).
- [ ] **Transparenz:** Fokuswechsel zwischen GPU-Fenstern (Chromium, Electron, DirectX) ohne
  kurzes Aufblitzen beim Wechsel der Ebene; die Einstellungs-App flackert nach einem
  Fokusverlust nicht mehr (Ursache am 10.11.2026 behoben: Fenster sind nur noch geschichtet,
  solange sie durchscheinend sind).
- [ ] **Desktop-Icons:**
  - [ ] Wird `opacity = 40` wirklich halbtransparent, mit Live- und statischem Wallpaper?
    Erhöhter Desktop (Windows 11 24H2) mit Live-Wallpaper: am 10.11.2026 geprüft
    (durchscheinend, Wallpaper so hell wie ohne Symbole); offen sind statisches Wallpaper,
    Windows 10 und Windows 11 vor 24H2.
  - [ ] Funktionieren Klick, Ziehen, Auswahlrahmen und Umbenennen?
  - [ ] Auto-Hide auf leerem Workspace, mit Win+D und F5.
- [ ] **Community-Regeln:**
  - [ ] Erster Download und das 304-Verhalten;
  - [ ] Proxy;
  - [ ] Einstellungsseite „App rules“.
- [ ] **Autostart:** Schalter in den Einstellungen, Anmeldung, „Fix“ nach dem Verschieben der
  Installation.
- [ ] **Chrome-Popups** (Download-Blase, Menüs) bleiben mit einer `float`-Regel für
  `chrome.exe` unberührt; Bild-im-Bild schwebt mit dem Beispiel aus `docs/configuration.md`.
- [ ] **Einstellungen:** Auswahlfelder, Felder je RGB-Backend, USB-Geräte als `match`-Vorschläge,
  Hell/Dunkel, Schrift (Segoe UI Variable), Dichte.
- [ ] **Stapel-Gruppen:** zwei Anwendungen mit derselben `stack`-Gruppe öffnen; landen sie in
  einem Stapel (auch auf einem anderen Workspace über `workspace = …`)? Bleibt ein herausgezogenes
  Fenster draußen?
- [ ] **Always on top per Regel:** `always_on_top = true` für ein schwebendes Fenster (z. B.
  Editor mit `action = "float"`): bleibt es über anderen Fenstern, auch über einem fokussierten,
  und folgen seine Dialoge? Mit `false` für eine App, die sich selbst nach oben setzt (Option
  „Immer im Vordergrund“ der App): verliert sie es, und nach dem Umschalten in der App spätestens
  beim nächsten Fokuswechsel wieder? Rahmen (`border.implementation = "overlay"`) sichtbar um ein
  solches Fenster? Nach `tesserac stop` und nach einem `taskkill /f` mit Neustart wieder im
  eigenen Zustand?
- [ ] **Scratchpad-Optionen:** mit `monitor = 1` erscheint das Scratchpad auf dem zweiten Monitor,
  auch wenn der erste den Fokus hat; mit `always_on_top = true` bleibt es über einem angeklickten
  Fenster; mit `hide_on_focus_loss = true` verschwindet es beim Klick auf ein anderes Fenster, den
  Desktop oder die Taskleiste, auch bei einem zweiten Fenster desselben Programms (z. B. Windows
  Terminal), aber nicht bei einem eigenen Dialog (z. B. „Datei öffnen“) oder Menü-Flyout, und
  `toggle-scratchpad` holt es zurück.
- [x] **Upgrade per MSI bei laufendem Tessera** mit voller Oberfläche: am 16.10.2026 von 0.1.0.7
  auf 0.1.0.10 erfolgreich (Restart Manager beendet Tessera, 3 s später läuft es wieder mit allen
  Monitoren und der Sitzung). Offen bleiben:
  - [ ] mit `/qn`;
  - [ ] Einstellungen offen, mit und ohne ungespeicherte Änderungen (Ablehnung, „Retry“);
  - [ ] Starten Daemon und Einstellungen danach wieder, und zwar **nicht** erhöht?
  - [ ] ein laufendes `tesserac log -f` (Konsolenprogramm ohne Fenster);
  - [ ] ein lokal gebautes MSI über einem CI-Build derselben Version (Dateiversionsregeln).

  Bis das geprüft ist, Tessera vor dem Upgrade stoppen.
- [ ] **Homelab-Statuskacheln:** je Kachel `url` eintragen (Kubernetes mit `name`); die Einträge
  `apps/server/…/api-tessera/…` legt Castellan aus Vault an (App-Liste
  `%LOCALAPPDATA%\Latinum\credentials\tessera.json` prüfen; ohne Castellan: Einstellungen ›
  System › Credentials › „Store value…“, Zustand „Present“?), k3s-CA in „Vertrauenswürdige
  Stammzertifizierungsstellen“ des Benutzers.
  Zeigen alle sieben Kacheln Werte (alle 15 s neu), gelb ab 85 %, rot ab 95 %? Sehen sie aus wie
  die Info-Leiste der Homepage (keine Karte, Trennstriche gleich hoch)? Öffnet ein Klick
  die App, aber nicht bei einem Fenster oder Desktop-Icon über der Kachel, und bei Doppelklick
  nur einmal? Pausiert die Abfrage bei Vollbild? `tesserac fx status` zeigt `source_error` bei
  abgeschaltetem Dienst.
- [ ] **Stream-Deck-Plugin:** `Tessera-StreamDeck-….streamDeckPlugin` aus dem Buildordner per
  Doppelklick installieren; erscheint die Kategorie „Tessera“ mit „Homelab-Kachel“ (mit Icons)?
  Eine neue Taste belegen: sagt sie „Einrichten / in den Einstellungen“? In den Einstellungen
  Art und Adresse eintragen (Felder für Zugangsdaten passen zur Art, Longhorn nur bei
  Kubernetes, Laufwerke nur bei Glances): Die Seite nennt den Namen und „Castellan füllt diese
  Einträge aus Vault: …“, die Taste zeigt Werte, Farben, Icon und Namen (Schrift Segoe UI, nichts
  abgeschnitten, Prozentzeichen sichtbar)? Spalte 2 bei Glances und Kubernetes. Ein Token direkt
  ins Feld Token schreiben: Feld gelb markiert, „Zugang ungültig“ auf Seite und Taste.
  **Bestätigung:** Ein Profil mit einer eingerichteten Taste exportieren, die Taste löschen und
  das Profil wieder importieren: Zeigt die Taste „in Einstellungen bestätigen“ (ungekürzt) und
  fragt nichts ab? Die Einstellungsseite nennt den Host und die Zugangsdaten, die mitgingen, und
  „Bestätigen“; danach Werte. Liegt die
  Bestätigung *nicht* im exportierten Profil (`.streamDeckProfile` ist ein Zip; die globalen
  Einstellungen des Plugins dürfen darin nicht vorkommen)? Hinweise: `http://` bei Argo CD oder
  ein eigener Link `ftp://x` erscheinen gelb unter den Feldern. Kurz
  drücken öffnet die App, lang drücken (≥ 0,5 s) zeigt den Haken. Liegt
  `%LOCALAPPDATA%\Latinum\credentials\tessera-streamdeck.json` mit den Einträgen vor (auch von
  Tasten einer anderen Seite, die seit dem Start einmal sichtbar war), und übernimmt Castellan
  sie? Stream-Deck-App neu starten: Die Liste bleibt gleich. Seite wechseln und zurück: Werte
  sofort wieder da. Plugin im Task-Manager beenden und *dann* die Einstellungsseite einer Taste
  öffnen: Sie sagt erst „Warte auf das Plugin …“, nach einigen Sekunden „Das Plugin antwortet
  nicht“ und zeigt die Antwort, sobald die App das Plugin neu gestartet hat (eine schon offene
  Seite bemerkt das Ende nicht). Nach dem Aufwachen aus dem Standby sind die Tasten wieder da.
  Log: `%LOCALAPPDATA%\Tessera\logs\tessera-streamdeck.*.log` (Start, Verbindung, erstes
  Ereignis der App, Tasten, Anfragen der Einstellungsseite).

## Lokal bauen und testen (Windows)

```powershell
rustup toolchain install 1.97.0    # CI-Version; MSRV ist 1.89
cargo build --release              # Programme liegen in target\release\
cargo test --workspace             # sicher auch bei laufendem Tessera (eigener IPC-Namespace)
cargo +1.97.0 clippy --workspace --all-targets --locked -- -D warnings
cargo fmt --all -- --check
```

- **Clippy** mit der CI-Version 1.97.0 prüfen; neuere stabile Versionen bringen zusätzliche
  Lints, die in CI nicht gelten.
- **Generierte Dateien** nach Änderungen an Schema, Befehlen oder CLI-Hilfe: `TESSERA_BLESS=1`
  setzen (PowerShell: `$env:TESSERA_BLESS=1`) und
  - `cargo test -p tessera-config` (Schema),
  - `cargo test -p tessera-core commands_reference` (`docs/commands.md`),
  - `cargo test -p tessera-cli cli_reference` (`docs/cli.md`).
- **Größere Zufallstests** des Daemons: `PROPTEST_CASES=20000` setzen und
  `cargo test -p tessera-daemon --release random_desktop_sessions`.
- **Release-Build:** Ein manueller Lauf des Workflows „Release“ (`workflow_dispatch`) baut Zip
  und MSI mit den Release-Namen, ohne zu veröffentlichen; „Testbuild“ von Hand baut sie mit
  Buildnummer im Namen. Veröffentlicht wird nur aus `main` (Push auf `main` oder Tag auf `main`).

## Entscheidungen des Auftraggebers

- Geklärt am 15.10.2026 durch lesendes Auflisten der USB-Geräte: Die AIO ist eine **H115i
  Platinum** (`1b1c:0c17`, nicht H110i/CoolIT), die Maus eine Kone Aimo 16K (`1e7d:2e2c`), das
  Mainboard ein X570 AORUS ELITE mit ITE `048d:8297` (RGB Fusion ist weiterhin gewünscht), das
  Mikrofon ein HyperX QuadCast S (`03f0:028c`/`03f0:0294`).
- Entschieden am 15.10.2026: Die GMMK V2 96 ISO (`320f:505a`) ist die QMK-Tastatur. RAM
  (G.Skill Trident Z Neo) und Grafikkarte (Gigabyte RTX 2070 SUPER, `1458:4001`) laufen über
  OpenRGB. Die MonsGeek-Funktastatur (`3151:5038`, ein TMR-Modell der RongYuan-Plattform RY5088)
  bleibt außen vor. Falls sie doch kommt: Die Werks-Firmware kann nur eine Farbe für die ganze
  Tastatur live setzen (Modus „Screen Sync“, Befehl `0x0E`). Farben pro Taste brauchen eine
  gepatchte Firmware; der öffentliche Patch zielt auf die M1 V5 TMR mit Firmware v407/v408.
- Build-Provenance (`actions/attest-build-provenance`) läuft nur bei öffentlichem Repository;
  private Repositories bräuchten GitHub Enterprise Cloud. Signatur weiter nur über eine
  PFX-Datei (siehe `docs/releasing.md`).

## Hinweise für die nächste Session

- **Agenten:** in der Regel höchstens 5 gleichzeitig, bei Bedarf bis zu 10, Reasoning-Stufe
  `high`; sparsam mit Kontingent.
- **Plattenplatz:** Jeder Agenten-Worktree baut ein eigenes `target` (mehrere GB). Fertige
  Worktrees mit `cargo clean` leeren; ältere leere Worktrees unter `.claude/worktrees/` kann der
  Auftraggeber mit `git worktree remove --force <pfad>` entfernen.
- **Auf dem Rechner des Auftraggebers läuft Tessera:** keine selbst gebauten Programme starten,
  keine `tesserac`-Befehle gegen Daemon oder fx, nichts an echte USB/HID-Geräte senden, ohne
  dass der Auftraggeber zustimmt.
- **Kein Code im Explorer-Prozess:** Eine Sicherheitsprüfung hat das Bauen einer Explorer-DLL
  für die Taskleiste gestoppt. Solche Funktionen nicht erneut versuchen.
- **Reviews:** Reviewer schreiben nur Bericht und Tests (`review-tests/`). Wer Befunde behebt,
  übernimmt deren Tests in die regulären Suites.

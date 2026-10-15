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

Die Doku liegt in `docs/`. Eine Funktionsliste steht im README.

## Branches

- **Release-Kanal:** `main`, der Standard-Branch (seit 15.10.2026, vorher
  `claude/windows-window-manager-multimonitor-c4z0gh`). Releases entstehen nur durch ein
  Versions-Tag dort.
- **Entwicklung:** `dev`. Alles hier ist bis einschließlich dieses Dokuments abgenommen, siehe
  unten.
- **Übernahme:** per Pull Request `dev` → Release-Kanal, erst nach bestandenem Review. Der
  Auftraggeber merged.

## Review-Stand

Alle Phasen sind bestanden (Schwelle 8.5). In Klammern steht der letzte Versuch.

| Phase | Note |
|---|---|
| 1 Core | 8.5 |
| 2 Konfiguration, IPC, CLI | 8.7 |
| 3 Daemon | 8.6 |
| 4 Bar | 8.7 |
| 5 Wallpaper/RGB | 8.7 (Nachtrag: QMK, Roccat, Corsair, Szenen) |
| 6 Einstellungen | 8.9 (Nachtrag: Autostart-Schalter) |
| 7 Doku, CI, Release | 8.7 |
| 8 Community-Regeln (komorebis `applications.json`) | 8.7 |
| 9 Wallpaper-Widgets (Audio-Trace) | 8.7 |
| 10 Desktop-Icons | 8.8 |

## Seit dem letzten Release-Stand neu (alles auf `dev`, alles abgenommen)

- **Community-Regeln:** komorebis `applications.json` wird automatisch und regelmäßig
  importiert. Steuerung über `[community_rules]`, `tesserac rules community` und
  `tesserac rules update`, in den Einstellungen unter „App rules“.
- **Wallpaper-Widgets:** Audio-Trace im Stil eines Herzmonitors, konfiguriert über
  `[[wallpaper.widgets]]`. In den Einstellungen gibt es dafür den Tab Wallpaper → Widgets.
- **Desktop-Icons:**
  - Deckkraft, Ein- und Ausblenden und Auto-Hide, konfiguriert über `[desktop_icons]`;
  - Befehle `toggle-desktop-icons`, `show-desktop-icons` und `hide-desktop-icons`.
- **Autostart-Schalter:** in den Einstellungen unter System → Daemon → Startup.
- **Ablauf und Links:** `dev`-Workflow, Schema-Links über `HEAD`. Die Taskleisten-Funktion ist
  gestrichen, der Auftraggeber bleibt bei TranslucentTB.

## Nächste Schritte (Vorschlag, in dieser Reihenfolge)

1. **Beat-Erkennung, P9v3-N1 (Mittel):**
   - Problem: Offbeat-Hi-Hats lösen bei 90–108 BPM wieder Pulse aus.
   - Korrektur (a) aus `docs/reviews/phase-9-attempt-3.md`: Ein Beat, der nur über die
     1,5×-Regel angenommen wurde, setzt die Periode nicht. Sie ist gemessen und kostet keine
     Kicks.
   - Dazu: in Doku und Editor bei Trance/Trap auf `mode = "level"` hinweisen, und die Doku-Zahlen
     korrigieren (P9v3-N2, N3).
2. **Desktop-Icons, niedrig:**
   - P10v2-N1: Eine Statusabfrage direkt nach einem Explorer-Neustart hebt das Ausblenden auf.
   - P10v2-N3: Bei 1 s Verzögerung flackern die Icons. Minimum auf 2 s anheben oder öfter melden.
3. **Community-Regeln, niedrig:**
   - P8v3-N3: Negierte `exe`-Bedingungen zählen als Abdeckung.
   - P8v3-N1/N2: Wirksame schmale Ausnahmen sind unsichtbar; `exclude` hilft bei JetBrains nicht.
   - P8v3-N6: `overridden_by` wächst quadratisch mit vielen migrierten Regeln.
4. **Autostart, niedrig:** P6v5-N1 (`\\?\UNC\`-Pfade), P6v5-N2 (Hinweis auf die erhöhte
   geplante Aufgabe), P6v5-N4 (der Windows-Test schreibt in den echten Run-Key).
5. **Wallpaper-Hintergrund selbst** (Bild und Video), angekündigt für die nächste Session. Das
   Szenen-Modell ist vorbereitet: `background` ist bisher ein Shader-Paket.
6. Alle übrigen niedrigen Befunde stehen unter „Offene Punkte“ in `docs/reviews/README.md`.

Jede wesentliche Änderung braucht wieder einen Review-Agenten (siehe `CLAUDE.md`).

## Test-Checkliste unter Windows (Windows 11 25H2)

Tessera läuft seit dem 14.10.2026 auf dem Rechner des Auftraggebers (MSI-Installation unter
`C:\Program Files\Tessera`, Daemon, Bar, fx und Einstellungen). Rückmeldung vom 15.10.2026:
bisher nur Komfort-Punkte, die bereits geklärt sind. Das Settings-UI braucht optisch noch
Arbeit, das ist aber kein Release-Hindernis, solange es funktioniert. Die Neuerungen auf `dev`
(Fusion 2, QuadCast, Canvas, Bild/Video-Hintergrund) waren dort noch nicht installiert.

- [ ] `tesserac fx usb-devices`: Werden H115i Platinum (`1b1c:0c17`), Fusion-Controller
  (`048d:8297`) und QuadCast S erkannt? Bitte die **Text**-Ausgabe weitergeben; die JSON-Ausgabe
  enthält Seriennummern.
- [ ] **RGB:**
  - [ ] Roccat Kone Aimo (`backend = "roccat"`): LED-Reihenfolge, Rückgabe an den eigenen
    Effekt beim Beenden.
  - [ ] H115i Platinum (`backend = "corsair-hydro"`, Platinum-Familie): Pumpe und beide
    Lüfter, Farbe, Rate, Zurücksetzen beim Beenden.
  - [ ] QMK mit SignalRGB-Firmware (GMMK V2 96 ISO), ggf. mit `layout_file`.
  - [ ] HyperX QuadCast S (`backend = "hyperx-mic"`): Flackern, Verzögerung, Rückkehr zur
    eigenen Beleuchtung beim Beenden, Aufnahme ungestört.
  - [ ] RAM und Grafikkarte über das `openrgb`-Backend (OpenRGB als SDK-Server).
  - [ ] WLED.

  Details stehen in `docs/rgb.md` unter „needs hardware verification“.
- [ ] **Wallpaper-Szenen und Widgets:**
  - [ ] Parallax-Overlay;
  - [ ] Audio-Trace mit echter Musik (Beat-Treue, Glow bei 100 %/200 %, Last bei ruhender Maus).
- [ ] **Desktop-Icons:**
  - [ ] Wird `opacity = 40` wirklich halbtransparent, mit Live- und statischem Wallpaper?
  - [ ] Funktionieren Klick, Ziehen, Auswahlrahmen und Umbenennen?
  - [ ] Auto-Hide auf leerem Workspace, mit Win+D und F5.
- [ ] **Community-Regeln:**
  - [ ] Erster Download und das 304-Verhalten;
  - [ ] Proxy;
  - [ ] Einstellungsseite „App rules“.
- [ ] **Autostart:** Schalter in den Einstellungen, Anmeldung, „Fix“ nach dem Verschieben der
  Installation.
- [ ] **Upgrade per MSI bei laufendem Tessera** (Phase 7, V2-M1). Bis das geprüft ist, Tessera
  vor dem Upgrade stoppen.

## Lokal bauen und testen (Windows)

```powershell
rustup toolchain install stable   # MSRV ist 1.89; CI nutzt 1.97
cargo build --release              # Programme liegen in target\release\
cargo test --workspace
cargo clippy --workspace --all-targets -- -D warnings
cargo fmt --all -- --check
```

- **Generierte Dateien** nach Änderungen an Schema, Befehlen oder CLI-Hilfe: `TESSERA_BLESS=1`
  setzen (PowerShell: `$env:TESSERA_BLESS=1`) und
  - `cargo test -p tessera-config` (Schema),
  - `cargo test -p tessera-core commands_reference` (`docs/commands.md`),
  - `cargo test -p tessera-cli cli_reference` (`docs/cli.md`).
- **Größere Zufallstests** des Daemons: `PROPTEST_CASES=20000` setzen und
  `cargo test -p tessera-daemon --release random_desktop_sessions`.
- **Release-Build:** Ein manueller Lauf des Workflows „Release“ (`workflow_dispatch`) baut Zip
  und MSI, ohne zu veröffentlichen. Veröffentlicht wird nur durch ein gepushtes Tag.

## Offene Fragen an den Auftraggeber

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

## Hinweise für die nächste Session

- **Agenten:** in der Regel höchstens 5 gleichzeitig, bei Bedarf bis zu 10; sparsam mit
  Kontingent.
- **Kein Code im Explorer-Prozess:** Eine Sicherheitsprüfung hat das Bauen einer Explorer-DLL
  für die Taskleiste gestoppt. Solche Funktionen nicht erneut versuchen.
- **Reviews:** Reviewer schreiben nur Bericht und Tests (`review-tests/`). Wer Befunde behebt,
  übernimmt deren Tests in die regulären Suites.

# Arbeitsregeln für dieses Repository

Den aktuellen Arbeitsstand, die nächsten Schritte und die Test-Checkliste enthält
[`HANDOFF.md`](HANDOFF.md).

## Abnahme durch Review-Agenten (verbindlich)

Jedes neue Feature und jede wesentliche Änderung gilt erst als fertig, wenn ein **unabhängiger
Review-Agent** sie abgenommen hat. Wesentlich sind zum Beispiel neue Module oder Geräte-Treiber,
Umbauten der Oberfläche und geändertes Verhalten. Kleine Doku- oder Tippfehler-Korrekturen
brauchen keine Abnahme.

- **Bewertung:** Der Reviewer vergibt eine Note von 1–10 nach den Kriterien und Gewichten der
  jeweiligen Phase (siehe die bisherigen Berichte). **Bestanden ab 8.5.**
- **Durchgefallen:** Die Befunde werden behoben, dann prüft ein neuer Review-Agent erneut. Nach
  dem ersten Versuch sind bis zu vier weitere Versuche erlaubt.
- **Berichte:** Jeder Bericht wird unverändert als `docs/reviews/phase-<n>-attempt-<m>.md`
  abgelegt (auf Deutsch, mit Kriterientabelle, gewichteter Rechnung, Status der früheren Befunde
  und neuen Befunden mit Schweregrad und Datei:Zeile). In `docs/reviews/README.md` kommen dazu
  eine Zeile in der Tabelle und ein aktueller Stand unter „Offene Punkte“.
- **Nachträge:** Code, der nach einer bestandenen Phase hinzukommt, bekommt einen Nachtrags-Review
  derselben Phase.
- **Unabhängigkeit:** Der Reviewer ändert keinen Produktcode. Seine Tests legt er unter
  `review-tests/` ab; wer die Befunde behebt, übernimmt sie in die regulären Test-Suites.

## Branches und Releases

- **Release-Kanal:** `main` ist der Standard-Branch und der Release-Kanal (seit 15.10.2026; der
  frühere Branch `claude/windows-window-manager-multimonitor-c4z0gh` wird nicht mehr genutzt).
  Releases entstehen durch ein Versions-Tag auf `main`.
- **Entwicklung:** auf dem Branch `dev`. Nichts direkt in den Release-Kanal pushen.
- **Testbuilds:** Jeder Testbuild bekommt eine eigene, sichtbare Version. Vor dem Bauen wird die
  Patch-Version in `Cargo.toml` angehoben (0.6.1, 0.6.2 …) und auf dem Branch des Builds
  committet; eine schon gebaute Version wird nie erneut gebaut (Vorgabe vom 28.11.2026, siehe
  `docs/releasing.md`).
- **Übernahme:** Erst wenn der Review bestanden ist, wird ein Pull Request von `dev` in den
  Release-Kanal geöffnet. Gemergt wird er vom Auftraggeber.
- **Links auf Dateien im Repository** nutzen `HEAD` statt eines Branch-Namens, z. B.
  `https://raw.githubusercontent.com/axelcypher/windowmanager/HEAD/schema/tessera.schema.json`.

## Vorgaben des Auftraggebers

- **Migration nachrangig:** Befunde zur Migration von komorebi, whkd oder yasb zählen höchstens
  als „Niedrig“.
- **RGB-Geräte** (am 15.10.2026 am Rechner des Auftraggebers lesend ermittelt): WLED, QMK
  (eigene Tastatur mit SignalRGB-Firmware: die GMMK V2 96 ISO, `320f:505a`), Roccat
  Kone Aimo 16K (`1e7d:2e2c`), Corsair H115i Platinum (`1b1c:0c17`; die frühere Annahme H110i
  mit CoolIT `0c04` war falsch), Gigabyte X570 AORUS ELITE über RGB Fusion 2 (ITE `048d:8297`)
  und HyperX QuadCast S (`03f0:028c` und `03f0:0294`). Ebenfalls gewünscht: G.Skill-Trident-Z-Neo-RAM
  und die Gigabyte RTX 2070 SUPER (`1458:4001`), beide **über das `openrgb`-Backend** (kein eigener
  SMBus-/I2C-Zugriff in Tessera). Die MonsGeek-Funktastatur (`3151:5038`, TMR) bleibt außen vor
  (Entscheidung vom 15.10.2026). Dazu eine
  Canvas-Ansicht, in der die Geräte räumlich angeordnet werden, damit die Effekte zum Wallpaper
  passen. Nanoleaf, Govee und Razer sind irrelevant.
- **Agenten:** in der Regel höchstens 5 gleichzeitig, bei Bedarf bis zu 10, mit der
  Reasoning-Stufe `high` (Entscheidung vom 15.10.2026). Mit Kontingent sparsam umgehen: keine
  optionale Politur ohne Auftrag.
- **Keine Modellnamen** in Code, Doku oder Commit-Nachrichten. Ausgenommen ist die vorgeschriebene
  `Co-Authored-By`-Zeile am Ende der Commit-Nachrichten.

## Technische Regeln

- **Toolchain:** Rust 2024, MSRV 1.89, `windows` 0.62.
- **Lints:** `unwrap`/`expect` sind verboten. Jeder `unsafe`-Block braucht einen
  `// SAFETY:`-Kommentar.
- **Prüfungen vor jedem Commit:**
  - `cargo fmt --all -- --check`
  - `cargo clippy --workspace --all-targets -- -D warnings`
  - die Tests der betroffenen Crates
  - Windows-Code zusätzlich mit `--target x86_64-pc-windows-gnu` prüfen
- **Generierte Dateien** erzeugt man mit `TESSERA_BLESS=1` neu:
  - Schema: `cargo test -p tessera-config`
  - `docs/commands.md`: `cargo test -p tessera-core commands_reference`
  - `docs/cli.md`: `cargo test -p tessera-cli cli_reference`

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
  Jeder Stand von `main` ist ein Release mit Tag `vX.Y.Z`; `main` bekommt Änderungen nur per
  Release-PR von `dev`, gemergt als Merge-Commit.
- **Entwicklung:** auf dem Branch `dev`. Alle Feature-, Fix- und Dependabot-PRs gehen nach `dev`.
  Nichts direkt auf `main` oder `dev` pushen. Jeder Push auf `dev` baut einen Testbuild (Version
  unverändert, Buildnummer N = Zahl der Commits; auf helen im Buildordner
  `F:\Repositories\Builds`).
- **Übernahme:** Gemergt wird nach bestandenem Review und grüner CI (Automerge). Den Release-PR
  `dev` → `main` öffnet und merged **Claude** nach der Release-Regel in
  [`docs/releasing.md`](docs/releasing.md#when-to-release) (wann ein Release fällig ist, welche
  Version, Ablauf), nicht mehr der Auftraggeber. Der Push auf `main` setzt das Tag und
  veröffentlicht das Release automatisch.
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
  - App-Symbol (`packaging/tessera.ico`, Stream-Deck-`plugin*.png`): `cargo test -p tessera-common --test symbol_files`

## CI: lokal prüfen, einmal pushen, nur grün mergen (verbindlich seit 11.12.2026)

Agenten pushen mit dem Konto des Auftraggebers; jeder rote **oder abgebrochene** CI-Lauf geht
als Mail an ihn. Branch-Schutz mit Pflicht-Checks gibt es nicht, die Regel hängt an jedem
Agenten.

- **Vor jedem Push lokal prüfen**, mit den Prüfungen oben. Was im Container nicht läuft (etwa
  Windows-Teile), vor dem Push nennen und im CI-Lauf abwarten.
- **Commits sammeln und einmal pushen.** Ein weiterer Push kann den laufenden Lauf abbrechen
  (`cancel-in-progress`), auch das gibt eine Mail.
- **Nie Commit und Merge direkt nacheinander.** Gemergt wird erst, wenn alle Checks des letzten
  Commits grün sind.
- Werkzeugversionen in der CI pinnen (Actions, Toolchains, SDKs).

## helen (PC des Auftraggebers)

- Repositories liegen auf helen **nur unter `F:\Repositories\GitHub\<repo>`**. Direkt unter
  `F:\Repositories` sind Repositories verboten, auch temporäre Klone, Test-Klone und Worktrees.
  Vor jedem `git clone`, `gh repo clone` oder `git worktree add` den Zielpfad ausschreiben, auch
  in Anweisungen an andere Sitzungen; Pfade nie raten.
- helen hat kein Wake-on-LAN. Eingeschaltet wird sie über Home Assistant (Homelab-Doku im
  Obsidian-Vault), danach meldet sich der Auftraggeber selbst an.
- Bei Fragen zum Homelab zuerst die Doku im Vault (`homelab-docs/`) lesen, Logs zuerst über den
  zentralen Logserver, erst danach auf den Systemen selbst nachsehen.

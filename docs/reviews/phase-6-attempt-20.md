# Phase 6 – Einstellungsanwendung (Nachtrag: Designsystem „Latinum Glas“, Liniensymbole, App-Symbol T1), Versuch 20
**Note: 8.7 / 10** — **BESTANDEN** (Schwelle 8.5)

## Gegenstand und geprüfter Stand

Branch `claude/project-thread-xfefqm`, `git diff 009d96b..HEAD` (Basis `origin/dev`; Commits
`3c7938a` App-Symbol T1, `7a6cc3d` Latinum Glas, `b9c1f39` Lucide-Symbole und die beiden Merges).
Geprüft habe ich drei Teile:

1. Farben, Größen und Glas: `ui/theme.rs`, `chrome.rs`, `kit.rs`, `widgets.rs`, `mod.rs`, das neue
   `platform/backdrop.rs`, `platform/windows.rs` (`windows_build`, `apply_acrylic`) und
   `docs/settings.md`.
2. Die Liniensymbole: `ui/icons.rs` mit eigenem SVG-Pfad-Parser, die Aufrufstellen in `ui/*.rs`,
   `crates/settings/LICENSE-LUCIDE` und `packaging/licenses/about.hbs`.
3. Das App-Symbol T1: `crates/common/src/symbol.rs`, Tray (`daemon/src/icon.rs`), Fenster
   (`settings/src/icon.rs`), `packaging/tessera.ico`, die Stream-Deck-`plugin*.png` und der
   Bless-Test `crates/common/tests/symbol_files.rs`.

Verbindlich sind `designsystem/tokens-windows.md` und `designsystem/groessen.md` (Abschnitt
Windows), Stand 12.12.2026.

Am Produktcode habe ich nichts geändert. Meine Tests liegen in
`review-tests/phase-6-attempt-20.rs`. Sie liefen vorübergehend über ein `#[path]`-Modul
`review_p6a20` am Ende von `ui/icons.rs`; der Eintrag ist wieder entfernt, `icons.rs` ist
unverändert.

| Prüfung | Ergebnis |
|---|---|
| `cargo fmt --all -- --check` | sauber |
| `cargo clippy -p tessera-settings -p tessera-common -p tessera-daemon --all-targets --no-deps -- -D warnings` | sauber (auch mit meiner Testdatei) |
| dasselbe mit `--target x86_64-pc-windows-gnu` | sauber (nur die bekannte windres-Warnung, mingw fehlt) |
| `cargo test -p tessera-settings -p tessera-common --lib` | grün (common 58; settings 507, 1 ignoriert) |
| `cargo test -p tessera-common --test symbol_files` | grün (2): `tessera.ico` und `plugin*.png` entsprechen dem Symbol |
| `cargo test -p tessera-daemon --lib icon`, `cargo test -p tessera-build` | grün |
| meine 5 Review-Tests | grün |

Windows war nicht verfügbar: Glas, DWM-Aufrufe, Segoe UI und das Verhalten der Titelleiste habe
ich nur im Code und in den Linux-Bildschirmfotos (`/tmp/ts/shot_*.png`, ohne Glas, ohne Segoe UI)
geprüft.

## Vorgaben des Auftraggebers

- **Nur das Einstellungsfenster ändert sich.** Der Diff berührt `crates/config`, `crates/bar`,
  Stackbar, Rahmen, `crates/fx` und die Widgets nicht. Außerhalb von `crates/settings` ändern sich
  nur das App-Symbol (`crates/common/src/symbol.rs`), das Tray-Symbol (`daemon/src/icon.rs`, das
  laut Auftrag zum App-Symbol gehört), die Symboldateien unter `packaging/` und `streamdeck/`, die
  Doku und `CLAUDE.md` (Bless-Befehl). Die Änderungen in `ui/bar.rs`, `ui/fx.rs` und
  `ui/widget_editor.rs` sind Seiten des Einstellungsfensters: Es werden nur Symbole getauscht.
  Geschriebene Schlüssel und angezeigte Vorgaben bleiben gleich.
- **Weiß ist der einzige Akzent.** Es gibt keine Einstellung für eine Akzentfarbe. Akzent, Save,
  Schalter, Fokus und Tab-Unterstrich nutzen `#f2f2f2`, Save unter der Maus `#d9d9d9`, Links `#fff`.
- **Werte der Tokens.** Diese Werte stimmen mit den Tokens überein, und der Test
  `the_dark_theme_is_latinum_glas` prüft sie samt den deckenden Entsprechungen (±1):
  - Weiß-Stufen 4/8/12/16 %
  - Ränder 10/8/14/35 %
  - Schleier `#B8161616`, Menü und Dialog `#F20C0C0C`
  - Textstufen `#f2f2f2`/`#a6a6a6`
  - Statusfarben, Schließen-Knopf `#C42B1C`

  Diese Größen stimmen mit `groessen.md` überein:
  - Knopf, Feld und Aufklappliste 26 hoch, Innenabstand 12 bzw. 8, Ecken 6
  - Titelleiste 36, Fensterknöpfe 44 × 36, App-Symbol 16
  - Tab 30 hoch mit 2 px Unterstrich
  - Einstellungszeile 40
  - Schalter 32 × 18, Kontrollkästchen 16
  - Ecken 4/6/8
  - Seitenrand 16, Karten 12 auseinander
  - Schrift 13/12/14/18
  - Symbole 16/14 mit Strich 1.75
- **Begründete Abweichungen.**
  - *Platzhalter `#9A9A9A` statt `#8B8B8B`*: Die Begründung trägt. Ich habe nachgerechnet:
    `#8b8b8b` hat auf Weiß 8 % 4.27:1 und auf Weiß 12 % 3.76:1, `#9a9a9a` auf 12 % 4.56:1, jeweils
    über `#161616` gemischt. Das ist die Methode, die die Tokens selbst vorgeben.
  - *Gewählte Einträge 12 % statt 16 %*: Die Begründung trägt ebenfalls. `#9a9a9a` hätte auf 16 %
    nur 3.98:1, und die Einstellungen haben keine Seitenleiste, für die Auswahl 16 % gedacht ist.
    Beide Abweichungen stehen in `docs/settings.md` und an `Palette::unset`/`selected`.
  - *Menüeinträge 26 statt 28*: Dafür finde ich keine Begründung, weder im Code noch in der Doku
    (siehe P6v20-N3). Als Folge der einheitlichen Höhe von 26 für alle Bedienelemente ist sie
    vertretbar, sie muss aber vermerkt werden.
  - *Ausschalter als Umgebungsvariable statt Einstellung „Durchscheinender Fensterhintergrund“*:
    Er ist begründet (keine Konfigurationsänderung gewünscht) und dokumentiert. Das trägt.

## Bewertung nach Kriterien

| Kriterium | Gewicht | Teilnote | Begründung |
|---|---|---|---|
| Korrektheit & Robustheit | 35 % | 8.4 | Der unsafe-Code ist korrekt: `DwmSetWindowAttribute` bekommt einen Zeiger auf ein lebendes `DWM_SYSTEMBACKDROP_TYPE` und dessen Größe über `try_from`, `DwmExtendFrameIntoClientArea` einen Zeiger auf lebende `MARGINS` (-1). Beide Aufrufe haben `// SAFETY:`, Fehler werden zu `Err` und führen zum deckenden Rückfall. `decide` ruft die DWM-Aufrufe nur bei Build ≥ 22621 und ohne Ausschalter auf. Das Licht-Theme bleibt deckend (`glass_shown`), `clear_color` ist nur mit Glas transparent. Der SVG-Parser kommt ohne `unwrap`/`expect` und ohne Panik aus (50 000 zufällige Eingaben, Bögen mit Radius 0, 1e30, NaN/Inf). Das App-Symbol ist für alle Größen 0–130 robust. Abzug: Die in den Tokens genannte Falle der nativen Fensterknöpfe hinter dem Schleier ist weder behandelt noch als geprüft vermerkt (M1). Den Dunkelmodus des Acryls setzt das Fenster nicht selbst (N1). Der Kontrast hat mit Glas keinen Spielraum (N2). |
| Feature-Vollständigkeit | 20 % | 8.8 | Alle drei Teile sind vollständig: Glas mit Rückfall, Tokens und Größen, 54 Lucide-Symbole statt Emoji in Kacheln, Titelleiste, Breadcrumb, Knöpfen, Meldungen und Befunden, dazu T1 aus einer Quelle für Fenster, Tray, `.ico` und Stream Deck. Kleinere Lücken: Bildlaufleisten nicht nach Token (Daumen 20/35 %), Menüeinträge 26/Ecken 6 statt 28/4 (N3), 🔒 und 🏢 bleiben Emoji (dokumentiert). |
| Testqualität & Abdeckung | 15 % | 8.9 | Gut abgedeckt: `decide` samt „kein Aufruf ohne Glas“, Schleier nur mit Glas im Dunkel-Theme, Tokens mit deckenden Entsprechungen, Kontrast aller Textstufen auf allen Flächen (auch durchscheinende Vordergründe über die Mischung), Parser (absolut/relativ, Kurven, Bögen, Fehler), Zeichnen im Rechteck, Symbol-Layout (Hinting, Lücken, Punkt) und ein Bless-Test, der `.ico` und PNGs pixelgenau gegen das Symbol prüft. Es fehlen ein Fuzz-Test des Parsers und ein Kontrastfall mit realistischem Grund unter dem Schleier (meine Tests ergänzen den ersten). |
| Performance / geringe Last | 10 % | 9.0 | Die Geometrie wird einmal je Symbol geparst und im `OnceLock` gehalten. Je Frame entstehen nur kleine `Vec`s je Teilpfad. Keine Texturen außer dem einmal geladenen App-Symbol. Das Tray-Symbol wird in kleinen Größen mit 5 × 5 Abtastung gezeichnet, das ist vernachlässigbar. |
| Codequalität | 10 % | 9.0 | Klar getrennt: Entscheidung in `backdrop.rs`, Win32 in `platform/windows.rs`, Farben in `theme.rs`, Symbole in `icons.rs`, Symbol-Geometrie in `tessera-common`. Die alte doppelte Mosaik-Zeichnung (Daemon und Settings) und das Beispiel `write_icon` sind durch eine Quelle ersetzt. Gute Kommentare mit Token-Namen. |
| Dokumentation | 10 % | 8.3 | `docs/settings.md` (Look, Glas, Größen, Farbtabelle mit deckenden Entsprechungen, Abweichungen, Symbole, Lizenz) und `docs/daemon.md` (Tray, Bless) sind aktuell, die Lizenz steht in `LICENSE-LUCIDE` und in `about.hbs` (ISC und Feather-MIT). Abzug: Im CHANGELOG fehlen Latinum Glas, die Umgebungsvariable und das neue App-Symbol (N4). Zwei Kommentare stimmen nicht (N2, N3). |

**Rechnung:** 0.35·8.4 + 0.20·8.8 + 0.15·8.9 + 0.10·9.0 + 0.10·9.0 + 0.10·8.3
= 2.940 + 1.760 + 1.335 + 0.900 + 0.900 + 0.830 = **8.665 ≈ 8.7**

## Status früherer Befunde

- **P6v19-N1** (Zeile „New widget“ ohne Umbruch): behoben. `new_widget_row` nutzt
  `horizontal_wrapped`, und `review_p6a19.rs` prüft auch 560 pt. Der Test ist mit dem jetzt
  breiteren **Add**-Knopf (Symbol + Text) grün.

## Neue Befunde

| ID | Schwere | Ort | Befund |
|---|---|---|---|
| P6v20-M1 | Mittel | `crates/settings/src/platform/windows.rs:590-606`, `platform/titlebar.rs:5-14` | Das Fenster behält `WS_OVERLAPPEDWINDOW` (mit `WS_SYSMENU`). Die Titelleiste ist per `WM_NCCALCSIZE` Client-Fläche, und der Rahmen wird jetzt mit `MARGINS` -1 über das ganze Fenster ausgedehnt. In diesem Fall zeichnet DWM seine eigenen Knöpfe Minimieren, Maximieren und Schließen in den ausgedehnten Rahmen, also hinter den Inhalt. Durch die 28 % des Schleiers wären sie unter den eigenen Knöpfen (44 × 36) sichtbar. Weil der Maximieren-Knopf `HTMAXBUTTON` meldet, zeichnet DWM dort auch seinen Hover-Zustand. Die verbindlichen Tokens nennen genau das als „bekannte Falle“ und empfehlen, `WS_SYSMENU` zu entfernen und danach Snap am eigenen Maximieren-Knopf, Alt+F4 und den Rechtsklick auf die Titelleiste zu prüfen. Im Diff ist die Falle weder behandelt noch als geprüft vermerkt. Hier nicht nachprüfbar (kein Windows). Für 8.5+ ohne Vorbehalt: am Gerät prüfen und entweder beheben oder den Befund in `docs/settings.md` vermerken. |
| P6v20-N1 | Niedrig | `crates/settings/src/platform/windows.rs:590-606` | Das Acryl folgt dem Dunkelmodus des Fensters in DWM. `apply_acrylic` setzt `DWMWA_USE_IMMERSIVE_DARK_MODE` nicht selbst und verlässt sich darauf, dass winit (`WCA_USEDARKMODECOLORS`) es tut. Bliebe das Acryl hell, läge der Schleier (72 % `#161616`) über einem hellen Grund: Die Seite käme auf etwa `#545454`, und fast alle Kontraste fielen unter 4.5:1. Das Attribut 20 im selben Aufruf passend zum Theme zu setzen, kostet eine Zeile und macht es unabhängig von winit. |
| P6v20-N2 | Niedrig | `crates/settings/src/ui/theme.rs:27-28`, `theme.rs:92-97` | Der Kommentar sagt, der Schleier über hellem Desktop sei „darker“; er ist **heller**. Das hat Folgen: `#9a9a9a` auf Weiß 12 % hat über `#161616` 4.56:1 und damit keinen Spielraum. Schon dunkles Acryl (etwa `#2c2c2c`) unter dem Schleier hebt den Grund auf etwa `#1c1c1c`, damit fällt der Wert auf etwa 4.2:1. Die Methode entspricht den Tokens (Prüfung gegen die Mischung über `#161616`), deshalb nur Niedrig. Empfehlung: Kommentar korrigieren und entweder ein etwas helleres Grau oder einen Testfall „Schleier über dunklem Acryl“ ergänzen. |
| P6v20-N3 | Niedrig | `crates/settings/src/ui/theme.rs:258`, `docs/settings.md` (Abweichungen) | Menüeinträge sind 26 hoch (egui-Knöpfe mit `interact_size.y` = 26) und haben Ecken von 6. `groessen.md` verlangt 28 und 4. Der Kommentar an `RADIUS_SMALL` behauptet „the entries of menus (4 px)“, angewendet wird das aber nur auf Kontrollkästchen. Die Abweichung von 26 statt 28 steht nirgends. Ebenso nicht nach Token und nicht vermerkt: die Bildlaufleisten (Daumen Weiß 20 %, unter der Maus 35 %). |
| P6v20-N4 | Niedrig | `CHANGELOG.md:139` | Unter *Changed* steht nur der Tausch der Symbole. Es fehlen das Designsystem (Glas unter Windows 11, neue Farben und Größen), der Ausschalter `TESSERA_SETTINGS_NO_GLASS` und das neue App-Symbol T1 (Tray, Programm- und Installer-Symbol, Stream-Deck-Plugin). Das sehen Nutzer sofort. |
| P6v20-N5 | Niedrig | `crates/settings/src/ui/mod.rs:105-108` | Das Fenster fordert unter Windows immer eine transparente Fläche an, auch wenn Glas schon vor dem Öffnen ausgeschlossen ist (Build < 22621, Ausschalter gesetzt). Der deckende Rückfall hängt dann allein daran, dass jede Fläche deckend malt. Build und Ausschalter vor `run_native` zu prüfen und `with_transparent` nur bei möglichem Glas zu setzen, wäre robuster und spart auf Windows 10 den Blur-behind-Weg von winit. |
| P6v20-N6 | Niedrig | `crates/settings/src/ui/icons.rs:2-3`, `icons.rs:715-741` | Die Doku verspricht „round ends and corners“. Die Enden sind runde Kreise, die Ecken aber die Gehrungsverbindungen von epaint. Bei 1.17 px Strich ist das kaum sichtbar. Bei durchscheinender Farbe (deaktivierte Knöpfe, Deckkraft 0.5) überlagern sich Endkreis und Linie und ergeben dunklere Punkte an den Enden. |

## Was für 8.5 fehlt

Nichts, die Note liegt darüber. Um die Note ohne Vorbehalt zu halten, sollte P6v20-M1 am Gerät
geprüft und entweder behoben oder als geprüft vermerkt werden. N1 bis N6 sind klein: N1, N2 und
N5 brauchen je eine Zeile Code oder einen Testfall, N3 und N4 sind Doku.

## Meine Tests (`review-tests/phase-6-attempt-20.rs`)

- `the_parser_survives_garbage`: 50 000 zufällige Eingaben aus Befehlen, Ziffern, Trennern und
  Fremdbytes. Keine Panik, nur endliche Punkte.
- `arcs_and_numbers_at_the_edges`: Bögen mit Radius 0, 1e30 und 1e38, Start gleich Ende,
  negative Radien, `nan`/`inf`/`1e`/`-`, Zahl nach `Z`, ungültige Flags, Nicht-ASCII.
- `painting_odd_rects`: `paint` mit leeren, negativen, riesigen und `EVERYTHING`-Rechtecken für
  alle Symbole.
- `symbols_stay_inside_their_square`: Jedes Symbol bleibt bei 16 und 14 pt samt halber
  Strichbreite in seinem Quadrat.
- `the_app_symbol_at_every_size`: `symbol::rgba` für 0–130 px in allen drei Varianten, Länge
  stimmt, gerade Alpha (durchsichtige Pixel sind schwarz).

Zum Einbinden als `#[cfg(test)] #[path = "../../../../review-tests/phase-6-attempt-20.rs"] mod
review_p6a20;` am Ende von `crates/settings/src/ui/icons.rs`.

## Nicht geprüft

Kein Windows: Ob das Acryl erscheint und dunkel ist, die nativen Fensterknöpfe (M1), Snap,
Alt+F4, das Verhalten bei inaktivem Fenster, Energiesparmodus oder abgeschalteten
Transparenzeffekten, Segoe UI Variable und die Schärfe der Symbole bei 125–200 % Skalierung prüft
der Auftraggeber am Bildschirm.

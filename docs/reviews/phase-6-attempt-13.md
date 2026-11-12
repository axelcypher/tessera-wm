# Review Phase 6 – Einstellungsanwendung (Nachprüfung: P6v12-M1, P6v12-N1 bis N3) (Versuch 13)
**Note: 8.9 / 10** — **BESTANDEN** (Schwelle 8.5)

## Gegenstand und geprüfter Stand

Geprüft wurde `dev` auf `ac5dc1c` („fix(settings): review findings of phase 6, attempt 12“), also
die Behebung der Befunde aus `phase-6-attempt-12.md`. Kurze Nachprüfung, beschränkt auf die
Änderung. Kriterien und Gewichte wie in Versuch 12.

Im Arbeitsbaum liegen fremde, nicht committete Änderungen einer anderen Sitzung (u. a.
`crates/bar`, `crates/fx`, `crates/config`, Band/Glättung in `widget_editor.rs`). Bewertet habe ich
den committeten Stand (`git show ac5dc1c`, `git show HEAD:<datei>`). Am Produktcode habe ich nichts
geändert. Mein Test liegt in `review-tests/phase-6-attempt-13-settings.rs`. Er lief vorübergehend als
`crates/settings/src/ui/review_p6a13.rs`; Modul und Eintrag in `ui/mod.rs` habe ich danach wieder
entfernt.

**Prüfungen mit `+1.97.0`** (mit dem Arbeitsbaum, die fremden Änderungen inbegriffen; nichts schlug
fehl):

| Prüfung | Ergebnis |
|---|---|
| `cargo clippy -p tessera-settings --all-targets -- -D warnings` | sauber |
| `cargo test -p tessera-settings` | 352 + 87 Tests grün, 3 ignoriert |
| mein Review-Test `desktop_icon_sliders_grey_unset_values` | grün |

Grün sind auch der Kontrasttest (`text_has_enough_contrast_in_both_themes`, jetzt mit „hovered“
≥ 4,5:1 und „active“ ≥ 3:1) und die Dichte-Tests.

### Zusammenfassung

- **P6v12-M1 ist behoben.** `widgets::add_value` ist jetzt `pub(crate)` und gilt auch für Slider.
  Es läuft in allen in Versuch 12 genannten Editoren:
  - Parameter (Float, Int, Vektor) in `fx.rs`, `span_combo`, Paket-Combo
  - Widget-Editor: Slider, Choice, Position, Richtung und Winkel
  - Szenen: Slider, Versatz, Parallaxe
  - Geräte-Inspektor: Paar, Drehung, LED-Form
  - Desktop-Symbole
  - Bar-Aktion „Default“
- **Meine Suche über alle Seiten** (`Slider::new`, `DragValue::new`, `selected_text(`, Textfelder):
  - Die übrigen Combos sind Strukturwahl oder Oberflächenzustand, kein Wert mit Default:
    Anordnung, Hintergrundart, Szenenwahl, Raster, neues Widget, „Add“.
  - Textfelder ohne Wert zeigen einen Platzhalter.
  - Es bleibt nur ein Randfall: die Tastenfelder eines Hotkey-Modus aus den Maschinen-Defaults
    (P6v13-N1).
- **P6v12-N1 ist behoben:**
  - „Monitor“ einer Wallpaper-Zuordnung: `fx.rs:480`
  - „Enter with“: über `row_with` mit dem Schema-`required`
- **P6v12-N2 ist behoben** (die Mindestlösung aus dem Vorschlag): `docs/settings.md:182-190` nennt
  Kontrollkästchen als Ausnahme und erklärt, dass **Reset** den gesetzten Zustand zeigt.
- **P6v12-N3 ist behoben:**
  - Die Modus-Einstellungen laufen jetzt über `widgets::grid` und `row_with` (`hotkeys_page.rs:602`).
  - `RowOpts` (`widgets.rs:558`) ersetzt nebenbei das `#[allow(clippy::too_many_arguments)]` von
    `field_row`. Das war die Kleinigkeit aus Versuch 12.
- **Regressionen: keine gefunden.**
  - `row_with` mit `without_reset` zeigt weiter Sperre, Maschinen-Hinweis und Probleme
    (`status_with`). Das frühere `problem_icon` von „Enter with“ ist also nicht verloren.
  - „Leave with“ zeigt jetzt zusätzlich Probleme und Sperre der ganzen `exit`-Liste.
  - `pages_render_without_changes` zeichnet acht Seiten leer und befüllt, ohne dass sich das
    Dokument ändert. Die neuen Tests prüfen das ebenfalls.

## Bewertung nach Kriterien

| Kriterium | Gewicht | Teilnote | Begründung |
|---|---|---|---|
| Korrektheit & Robustheit (Datenintegrität) | 35 % | 9.0 | <ul><li>Darstellen schreibt nichts: acht Seiten (leer und befüllt), Parameter und Span, Modus-Zeilen, Desktop-Symbole (mein Test).</li><li>`add_value` legt jedes Feld weiter in einen eigenen `scope`. Die Id bleibt gleich, wenn der Wert beim Ziehen gesetzt wird.</li><li>`is_unset` wird je Editor einmal vor der Schleife bestimmt (Paar, Versatz, Vektor). Alle Teilfelder verhalten sich also gleich.</li><li>Kontrast in beiden Themes auch unter dem Zeiger und beim Drücken geprüft.</li></ul> |
| Feature-Vollständigkeit | 20 % | 8.9 | <ul><li>M1, N1, N2 und N3 sind umgesetzt. „Nicht gesetzt“ ist jetzt auf allen Seiten schwach, wie es der Auftraggeber verlangt hat.</li></ul>**Abzug:**<ul><li>P6v13-N1 (niedrig): Randfall bei Hotkey-Modi aus den Maschinen-Defaults.</li></ul> |
| Testqualität & Abdeckung | 15 % | 8.7 | **Gut:**<ul><li>`unset_parameters_and_spans_are_weak` (`fx.rs:852`) prüft Zahlenfeld, Slider und Span, gesetzt gegen ungesetzt, in beiden Themes.</li><li>`mode_settings_are_field_rows_with_the_required_mark` (`hotkeys_page.rs:978`) misst Zeilenabstand, Lage des „*“ und das Fehlen von Reset.</li><li>`pages_render_without_changes` deckt acht Seiten ab.</li></ul>**Lücken:**<ul><li>Die Farbe wird nur für die `fx`-Parameter geprüft, nicht für Widget-Editor, Szenen, Geräte-Inspektor und Desktop-Symbole. Mein Test ergänzt die Desktop-Symbole.</li><li>`required_keys_of_the_fx_pages_are_marked` lässt für RGB-Geräte auch `0` Markierungen gelten (`marks == 0 \|\| marks == 2`). Der RGB-Teil prüft also nichts Zwingendes.</li></ul> |
| Performance / geringe Last | 10 % | 8.9 | Je Editor ein `source`-Aufruf mehr, vernachlässigbar. Die Frame-Kosten-Tests sind grün. |
| Codequalität | 10 % | 9.0 | <ul><li>Ein gemeinsamer Baustein (`add_value` / `value_text`) statt eigener Lösungen je Seite.</li><li>`RowOpts` statt acht Parametern. `row_with_help` und `required_row` sind dünne Hüllen darum.</li><li>Die Kommentare nennen den Grund, z. B. „neither has Reset“.</li></ul> |
| Dokumentation | 10 % | 8.9 | <ul><li>`docs/settings.md:182-190` zählt die Seiten auf, nennt die Ausnahme der Kontrollkästchen und die neuen Pflichtfelder.</li><li>„on every page“ stimmt bis auf den Randfall N1.</li></ul> |

**Rechnung:** 0.35·9.0 + 0.20·8.9 + 0.15·8.7 + 0.10·8.9 + 0.10·9.0 + 0.10·8.9
= 3.150 + 1.780 + 1.305 + 0.890 + 0.900 + 0.890 = **8.915 ≈ 8.9**

## Status früherer Befunde

| Befund | Status | Beleg |
|---|---|---|
| P6v12-M1 (mittel) – „nicht gesetzt“ nur in generischen Editoren | **behoben** | `add_value` (`widgets.rs:1111`) bzw. `value_text` in `fx.rs` (`param_editor`, `span_combo`, `package_combo_with`), `widget_editor.rs` (`slider`, `choice`, Position, Richtung), `scene.rs` (`slider`, Versatz, Parallaxe), `device_layout.rs` (`pair`, Drehung, LED-Form), `desktop_icons.rs`, `bar.rs` (Aktion). Test `fx.rs:852`; mein Test für die Desktop-Symbole. |
| P6v12-N1 (niedrig) – Pflichtschlüssel ohne „*“ | **behoben** | `fx.rs:480` (`required_mark`); „Enter with“ über `row_with` → `label_marked` mit Schema-`required`. Tests `fx.rs:890`, `hotkeys_page.rs:978`. |
| P6v12-N2 (niedrig) – Kontrollkästchen ohne „ungesetzt“ | **behoben (dokumentiert)** | `docs/settings.md:182-190` nennt die Ausnahme. Das ist die im Befund genannte Mindestlösung. |
| P6v12-N3 (niedrig) – Feld-Grid ohne Zeilen-Tokens | **behoben** | `hotkeys_page.rs:602` nutzt `widgets::grid` und `row_with` mit `RowOpts { without_reset: true }`. Der Zeilenabstand von 32 px ist getestet. |
| Versuch 12, Codequalität – `too_many_arguments` an `field_row` | **behoben** | `RowOpts` (`widgets.rs:558`), `row_with` (`widgets.rs:572`). |

## Neue Befunde

### P6v13-N1 (niedrig) – Tastenfelder eines Modus aus den Maschinen-Defaults nicht schwach

`key_field` (`hotkeys_page.rs:57-64`) fragt `widgets::is_unset` nicht ab. Kommt ein Modus aus den
Maschinen-Defaults, ist `source` von `enter` gleich `Machine`; `is_unset` liefert dann `true`. Die
Tastenfolge erscheint trotzdem in normaler Farbe. Die generischen Editoren grauen Maschinenwerte
dagegen aus. Der Maschinen-Hinweis von `status_with` steht daneben, daher nur niedrig.

Nur aus dem Code ermittelt, nicht per Test, weil der Modus-Körper privat und standardmäßig
zugeklappt ist. Behebung: in `key_field` bei `is_unset` `text_color(weak_text_color())` setzen,
wenn kein Parse-Fehler vorliegt.

## Nicht geprüft

Keine Programme gestartet, keine Bedienung der Oberfläche (Vorgabe). Optisches nur über die
Headless-Zeichnung. Die fremden Änderungen im Arbeitsbaum (Band/Glättung im Widget-Editor u. a.)
habe ich nicht bewertet.

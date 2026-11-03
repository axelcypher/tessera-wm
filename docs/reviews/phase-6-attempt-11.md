# Review Phase 6 – Einstellungsanwendung (Versuch 11, Nachprüfung: P6v10-N1 bis N8, Längen mit Einheit)
**Note: 8.8 / 10** — **BESTANDEN** (Schwelle 8.5)

## Gegenstand und geprüfter Stand

Geprüft wurde `dev` auf `0098ed8` (eigener Worktree, per `git reset --hard dev`). Gegenstand sind
zwei Änderungen seit Versuch 10:

- **`119e532`: Korrekturen der Befunde P6v10-N1 bis N8.**
  - N1: Die Windows-Schriften werden mit ab_glyph 0.2.32 geprüft, also mit dem Parser und der
    Version, mit denen egui sie liest. Dazu kommt ein Probezeichnen in einem eigenen
    `egui::Context` unter `catch_unwind` (`theme::draws`). Der Release-Build nutzt
    `panic = "unwind"` (`Cargo.toml:92`, seit dem ersten Commit).
  - N2: Hilfezeilen bleiben einzeilig unter dem Feld, bis 560 px breit, darüber mit Ellipse und
    Tooltip (`row_help_line`).
  - N3–N8: Fokusrahmen, Radio im Akzent, Autostart-Kästchen, Hover-Kontrast, „Default (x)“,
    Abstände in `theme.rs`.
- **`3abc063`: Längen mit Einheit.**
  - `edit_length`: Zahl und daneben eine Auswahl px/% für die Regel-Geometrie und den
    Scratchpad.
  - Eine Warnung in `validate.rs` für winzige Geometrien in Pixeln („did you mean percent“).
  - Anlass war die Meldung des Nutzers: `geometry = { width = 99, height = 99, x = 1, y = 1 }`
    war als Prozent gemeint und galt als Pixel.

Kriterien, Gewichte und Strenge sind die aus Versuch 9 und 10. Am Produktcode habe ich nichts
geändert. Meine Tests liegen in `review-tests/phase-6-attempt-11-settings.rs` (vorübergehend als
`crates/settings/src/ui/review_p6a11.rs`) und `review-tests/phase-6-attempt-11-config.rs`
(vorübergehend als `crates/config/tests/review_p6a11.rs`).

### Zusammenfassung

- **Alle acht Befunde aus Versuch 10 sind behoben.** Die übernommenen Review-Tests sind grün,
  darunter die beiden früher roten Schrift-Tests und die Dichtemessung auf neun Seiten.
- **Schriften (N1):** Die Prüfung ist jetzt gleichwertig mit dem, woran egui scheitert.
  - epaint bricht nur ab, wenn `FontRef::try_from_slice_and_index` fehlschlägt
    (`epaint-0.33.3/src/text/fonts.rs:212`) oder `units_per_em` fehlt (`font.rs:186`). Genau
    das prüft `is_font` mit derselben Version.
  - Das Probezeichnen ist eine zusätzliche Sicherung. Es teilt mit dem Fensterkontext nichts
    außer unveränderlichen `Arc<FontData>`. Ein abgefangener Panic hinterlässt keinen
    inkonsistenten Zustand (mein Test).
  - **Startzeit:** `install_fonts` dauert im Debug-Build 3,5–4,4 ms, Lesen und `set_fonts` allein
    1,0–1,1 ms. Die Prüfung kostet also etwa 2,5 ms einmal beim Start, im Release weniger.
- **Dichte (N2):** Gemessen auf neun Seiten mit egui- und mit Windows-Schriften:
  - Zeilen mit Hilfezeile sind 41–47 px hoch (130 Zeilen).
  - Zeilen ohne Hilfezeile sind 32 px hoch, Kontrollkästchen-Zeilen 27–30 px.
  - Damit gilt die Vorgabe „nicht zu luftig“.
- **Längen mit Einheit:** Der Fall des Nutzers funktioniert. Aus `99` wird mit einem Klick
  `"99%"`, und zurück wieder `99`. `tesserac check` und die Einstellungen warnen bei seiner Regel
  und nennen die Prozentwerte.
  - **Aber:** Bruchteile von Prozent gehen durch `f32` und durch die Pixel-Rundung.
    - `"33.3%"` erscheint im Feld als `33.29999923706055`.
    - Ein Umschalten auf px und zurück macht aus `"12.5%"` erst `13` und dann `"13%"`
      (P6v11-N1, mittel).
  - Das Zahlenfeld schreibt auch `"inf%"`, `"NaN%"` und `1000000000000` (P6v11-N2, niedrig).
- **Warnung „did you mean percent“:**
  - Keine Warnung bei 120 × 80, 140 × 140, 80 × 60 rechts außen und bei negativen Offsets.
  - Ein absichtlich kleines Fenster bis 100 × 100 px warnt aber dauerhaft, auch wenn die Pixel
    ausdrücklich als `"100px"` geschrieben sind (P6v11-N3, niedrig).

## Bewertung nach Kriterien

| Kriterium | Gewicht | Teilnote | Begründung |
|---|---|---|---|
| Korrektheit & Robustheit (Datenintegrität) | 35 % | 8.7 | <ul><li>**N1 behoben:** Die Prüfung entspricht genau den Abbruchstellen von epaint, mit derselben ab_glyph-Version. Fünf beschädigte Varianten werden übersprungen (`theme.rs` Test `a_damaged_font_is_skipped`). Das Probezeichnen fängt den Rest ab und lässt den Fensterkontext unberührt.</li><li>**Längen:** Der Fall des Nutzers schreibt beim Umschalten korrekt `"99%"` bzw. `99`. Ein Wert, der ungesetzt ist, merkt sich die Einheit für die nächste Eingabe.</li></ul>**Abzüge:**<ul><li>**P6v11-N1 (mittel):** Prozent mit Nachkommastellen werden über `f32` angezeigt (`33.29999923706055`). Ein Umschalten hin und zurück rundet sie auf ganze Zahlen; der Wert in der Datei ändert sich dabei.</li><li>**P6v11-N2 (niedrig):** Nicht endliche oder zu große Zahlen landen in der Datei.</li></ul> |
| Feature-Vollständigkeit | 20 % | 8.8 | <ul><li>**N2–N5 vollständig:** Hilfezeilen einzeilig mit Tooltip, Fokusrahmen an Save, Navigation, Buttons und Combos, Radio und Autostart-Kästchen im Akzent.</li><li>**Neu:** px/% neben jeder Länge.</li><li>**Neu:** Eine Warnung für den häufigsten Irrtum, mit den Prozentwerten als Vorschlag.</li></ul>**Abzug P6v11-N3 (niedrig):** Wer ein winziges Fenster wirklich in Pixeln will, kann die Warnung nicht beantworten. |
| Testqualität & Abdeckung | 15 % | 8.8 | **Gut:**<ul><li>Beschädigte Schriften in fünf Varianten, jeweils wirklich an egui übergeben.</li><li>`fonts_egui_cannot_draw_with_are_found`.</li><li>Die Dichte von neun echten Seiten in zwei Schriften (≤ 48,5 px mit Hilfe, ≤ 32,5 px ohne).</li><li>Ein Klicktest für das Umschalten der Einheit.</li><li>Ein Test für die Warnung mit Positiv- und Negativfällen.</li><li>Die Review-Tests aus Versuch 10 sind übernommen.</li></ul>**Lücken:**<ul><li>Der Umschalttest nutzt nur ganze Zahlen, der Einheitentest nur `33.5`, das in `f32` exakt ist. Beides verdeckt N1.</li><li>Kein Test für nicht endliche Eingaben (N2).</li></ul> |
| Performance / geringe Last | 10 % | 8.9 | <ul><li>Die Schriftprüfung kostet beim Start einmal etwa 2,5 ms (Debug).</li><li>`edit_length` ist ein Textfeld und eine Combo, ohne messbaren Unterschied.</li><li>Die Frame-Kosten aus Versuch 10 sind unverändert (`frame_costs_after_the_new_look` grün).</li></ul> |
| Codequalität | 10 % | 8.9 | <ul><li>`mark_box` teilt Kontrollkästchen und Radio.</li><li>`focus_ring` ist eine Funktion für alle selbst gezeichneten Elemente.</li><li>Alle Abstände sind Konstanten in `theme.rs`; kein `add_space` mit Zahl mehr in den Seiten.</li><li>`is_font` und `tables_inside` sind sauber getrennt und dokumentiert.</li></ul>**Kleinigkeit:** `split_length` geht über `tessera_core::rules::Length` mit `f32`, statt den Text der Datei zu zerlegen (Ursache von N1). |
| Dokumentation | 10 % | 8.8 | <ul><li>`docs/settings.md` nennt die Zeilenhöhe mit Hilfe (≤ 48 px), den Fokus je Element und die Schriftprüfung.</li><li>`docs/configuration.md` erklärt Pixel gegen Prozent mit dem Beispiel des Nutzers und nennt die Warnung samt Grenzen.</li><li>Der CHANGELOG nennt alle Korrekturen.</li></ul>**Ungenau:** „Switching the unit keeps the number“ (`settings.md:134`) gilt nur für ganze Zahlen (N1). |

**Rechnung:** 0.35·8.7 + 0.20·8.8 + 0.15·8.8 + 0.10·8.9 + 0.10·8.9 + 0.10·8.8
= 3.045 + 1.760 + 1.320 + 0.890 + 0.890 + 0.880 = **8.785 ≈ 8.8**

## Status der Befunde aus Versuch 10

| Befund | Status | Beleg |
|---|---|---|
| P6v10-N1 (mittel) – beschädigte Schrift lässt egui abstürzen | **behoben** | <ul><li>`theme.rs:578-585` (`is_font` mit ab_glyph 0.2.32, `units_per_em`, `height_unscaled`), `:589-610` (`tables_inside`, jetzt mit `maxp`), `:620-630` (`draws`), `:669-673`.</li><li>Tests `a_damaged_font_is_skipped` und `fonts_egui_cannot_draw_with_are_found`.</li><li>Die übernommenen Tests `a_font_with_a_damaged_table_does_not_stop_the_app` und `a_font_with_too_short_tables_does_not_stop_the_app` sind grün.</li></ul> |
| P6v10-N2 (mittel) – Hilfezeilen brechen um | **behoben** | <ul><li>`widgets.rs:461-502` (`row_with_help`, `row_help_line`, `Label::truncate`; egui zeigt bei gekürzten Labels den vollen Text als Tooltip, `label.rs:283`).</li><li>`help_lines_do_not_wrap` und `rows_of_real_pages_are_compact` sind grün: 41–47 px mit Hilfe, 32 px ohne.</li></ul> |
| P6v10-N3 – kein Tastaturfokus an Save und Navigation | **behoben** | `widgets.rs` (`focus_ring` an `primary_button`, Fokus innen in `nav_item`); `theme.rs` (`FOCUS_WIDTH` für `active`/`open`). Test `keyboard_focus_is_visible` grün. |
| P6v10-N4 – leeres Radio kaum sichtbar | **behoben** | `widgets::radio` über `mark_box`, Rand in `weak`. Test `an_empty_radio_button_stands_out` grün. |
| P6v10-N5 – Autostart-Kästchen von egui | **behoben** | `startup.rs` nutzt `widgets::checkbox`. Test grün. |
| P6v10-N6 – Fehler-Seite unter dem Zeiger 4,31:1 | **behoben** | `nav_item`: unter dem Zeiger normale Schrift. Test `a_page_with_errors_under_the_pointer_has_normal_text` grün. |
| P6v10-N7 – „Default (1080 px (default))“ | **behoben** | `generic.rs:566-571` (`default_text` entfernt das Suffix). |
| P6v10-N8 – Maße außerhalb von `theme.rs` | **behoben** | `GAP_*`, `NAV_SPACING`, `NAV_GROUP_GAP`, `PILL_*`, `MENU_MIN_WIDTH`, `PAGE_END` in `theme.rs`. In den Seiten steht kein `add_space` mit Zahl mehr (`grep`). Die Doku nennt die Ausnahme der Vorschauen. |

## Prüfung der Schwerpunkte

**`catch_unwind` beim Probezeichnen.**

- **Kein inkonsistenter Zustand:**
  - Das Probezeichnen läuft auf einem eigenen `egui::Context`, der danach verworfen wird.
  - Geteilt sind nur die `Arc<FontData>` aus `fonts.clone()`, und die sind unveränderlich.
  - egui sperrt mit `parking_lot`, also ohne Poisoning; beim Abwickeln geben die Guards die
    Sperre frei.
  - Mein Test `p6a11_a_caught_panic_of_the_trial_leaves_nothing_behind`: ein Fensterkontext,
    dann ein Probekontext mit einer Schrift aus 4 Byte. Der Panic wird abgefangen, danach
    zeichnen der Fensterkontext und ein neuer Probekontext normal.
- **Panic-Hook:** Der Hook läuft trotzdem, genau einmal (mein Test). In der Anwendung schreibt
  `tessera_common::install_panic_hook` dann `panic: Error parsing …` als ERROR ins Log, gefolgt
  von der WARN-Zeile von `install_fonts`. Das ist irreführend, kommt aber praktisch nicht vor:
  `is_font` lässt nur Dateien durch, die epaint lesen kann. Kein Befund.
- **Hängendes Probezeichnen:** Es gibt keine Frist. Das Probezeichnen tut aber nichts anderes als
  der erste echte Frame: Schriftdaten parsen und ein paar Glyphen rastern. Hinge es, hinge ohne
  Probe der erste Frame genauso. ttf-parser ist auf begrenzte Läufe über beschädigte Daten
  ausgelegt. Kein Befund.
- **`panic = "unwind"`** gilt im Release-Profil (`Cargo.toml:92`). Bei `abort` wäre `draws`
  wirkungslos; ein Kommentar dort, dass `draws` davon abhängt, wäre hilfreich.

**Startzeit.** Fünf Läufe, Debug-Build, Dateien warm (`p6a11_the_font_check_at_the_start`):

| Messgröße | Zeit |
|---|---|
| `install_fonts` (Lesen, ab_glyph, Probezeichnen, `set_fonts`) | 3,5–4,4 ms |
| Lesen und `set_fonts` allein | 1,0–1,1 ms |

Das sind etwa 2,5 ms einmal beim Start, unerheblich.

**„Nicht zu luftig“.** Gemessen mit `rows_of_real_pages_are_compact` auf General (auch *More
options*), Layout, Appearance, Bar, Monitors, Rules, RGB-Gerät und All settings, mit egui- und
mit Windows-Schriften:

| Zeilen | Anzahl | Höhe |
|---|---|---|
| mit Hilfezeile | 130 | 41 px (19×), 43 px (21×), 45 px (43×), 47 px (41×); 6 Zeilen 30–32 px |
| ohne Hilfezeile | 76 | 32 px; Kontrollkästchen 27–30 px |

Die Hilfezeile läuft bis 560 px über die Editorspalte hinaus. Längere Texte enden in „…“; egui
zeigt den vollen Text als Tooltip. Gegen Versuch 10 (66–81 px auf *General*) ist das die
verlangte Dichte.

**Datenerhalt beim Umschalten der Einheit.**

| Ausgangswert | Umschalten | Ergebnis | Urteil |
|---|---|---|---|
| `99` | px → % → px | `"99%"`, dann `99` | richtig |
| `"12.5%"` | % → px → % | `13`, dann `"13%"` | **Bruchteil verloren** (N1) |
| `"33.3%"` | nur anzeigen | Feld zeigt `33.29999923706055` | **falsche Anzeige** (N1) |
| ungesetzt | Einheit wählen | nichts geschrieben, die Einheit gilt für die nächste Eingabe | richtig |
| ungesetzt, % | `inf` tippen | `"inf%"` geschrieben | **ungültig** (N2) |

**Keine falschen Warnungen bei kleinen Pixel-Geometrien** (`p6a11_small_pixel_windows_that_are_meant_so`,
grün):

- 120 × 80 mit und ohne `x = 0, y = 0` warnt nicht, ebenso 140 × 140.
- 80 × 60 bei `x = 1800` und 80 × 60 bei `x = -5` warnen nicht.
- Prozentangaben und gemischte Angaben warnen nicht.

Es warnen dagegen 100 × 56, 100 × 100 bei `x = 0, y = 0` und `"100px"` × `"56px"` (N3).

## Gefundene Probleme

### Kritisch
Keine gefunden.

### Hoch
Keine gefunden.

### Mittel

- **P6v11-N1 – Prozent mit Nachkommastellen: falsche Anzeige und Verlust beim Umschalten.**
  - **Ort:** `crates/settings/src/ui/widgets.rs`:
    - `:973`: `split_length` liest über `Length::Percent(f32)` und erweitert mit `f64::from`;
    - `:982`: `length_value` rundet für px;
    - `:1031-1036`: das Umschalten schreibt `length_value(n, chosen)`.
  - **Folge:**
    - `width = "33.3%"`, also ein Drittel, steht im Feld als `33.29999923706055`, in 64 px Breite
      als `33.2999…`. Ebenso bei jedem Prozentwert, der in `f32` nicht exakt ist.
    - Ein versehentlicher Klick auf px und zurück macht aus `"12.5%"` erst `13` und dann
      `"13%"`. Die Datei ändert sich, obwohl der Nutzer nur die Einheit „hin und her“ geschaltet
      hat. Ausgerechnet der Datenerhalt beim Umschalten war ein Prüfpunkt dieses Auftrags, und
      die Doku verspricht „keeps the number“ (`docs/settings.md:134`).
  - **Beleg:** meine Tests `p6a11_a_fraction_of_a_percent_is_shown_as_written` (rot:
    `["33.29999923706055", "%"]`) und `p6a11_switching_the_unit_there_and_back_keeps_the_number`
    (rot: `"12.5%"` → `13` → `"13%"`; der ganzzahlige Fall des Nutzers ist grün).
  - **Behebung:**
    - Die Zahl aus dem Text der Datei nehmen (`"33.3%"` ohne `%` als `f64` bzw. als Text), nicht
      über `f32`.
    - Beim Umschalten die zuletzt angezeigte Zahl in `UiState` behalten, sodass px und zurück
      wieder `12.5` ergibt. Oder für px nur ganze Zahlen zulassen und vor dem Runden fragen bzw.
      nicht umschalten.
    - Ein Test mit einem nicht exakten Wert (`33.3`) und einer Nachkommastelle beim Umschalten.

### Niedrig

- **P6v11-N2 – Das Zahlenfeld schreibt Werte, die keine Länge sind.**
  - **Ort:** `widgets.rs:1015`: `t.parse::<f64>()` akzeptiert `inf`, `NaN` und `1e12`; danach
    folgt nur der Ganzzahl-Test für px.
  - **Folge:**
    - Mit % entstehen `"inf%"` und `"NaN%"`. `Length::from_str` lehnt nicht endliche Werte ab
      (`rules.rs:179`), die Datei ist dann ungültig.
    - Mit px wird `1e12` als `1000000000000` geschrieben, außerhalb von `i32`.
    - Verwandt: Eine Länge als Gleitkommazahl (`width = 99.5`, von der Konfiguration als
      100 px gelesen) zeigt nach einem Wechsel der Auswahl die Einheit aus `UiState`, also
      etwa „%“, obwohl die Datei Pixel meint (`:998`).
  - **Beleg:** mein Test `p6a11_a_number_that_is_no_length_is_not_written` (rot: alle drei
    geschrieben).
  - **Behebung:** nur endliche Zahlen annehmen, px auf den Bereich von `i32` prüfen, Fehlermeldung
    wie beim Ganzzahl-Test.
- **P6v11-N3 – Die Warnung für winzige Geometrien lässt sich nicht beantworten.**
  - **Ort:** `crates/config/src/validate.rs:262-284` (`percent_meant`, Bedingung `:275`).
  - **Folge:**
    - Ein absichtlich kleines schwebendes Fenster bis 100 × 100 px (ein Timer, ein
      Bild-im-Bild von 100 × 56) warnt bei jedem `tesserac check` und in den Einstellungen.
    - Auch die ausdrückliche Schreibweise `"100px"` hilft nicht. Die Einstellungen schreiben px
      ohnehin immer als nackte Zahl (`length_value`), dort gibt es also keinen Ausweg.
    - Der Fall 120 × 80 aus dem Auftrag warnt richtigerweise nicht.
  - **Beleg:** mein Test `p6a11_tiny_windows_written_in_pixels_explicitly` (rot).
  - **Behebung:** `"NNpx"` als ausdrückliche Pixelangabe werten und dann nicht warnen. Die Warnung
    nennt diesen Ausweg, und `edit_length` behält ein vorhandenes `"NNpx"`.

### Hinweise (kein Befund)

- **Fehler-Log beim abgefangenen Panic:** Siehe oben. Praktisch unerreichbar, weil `is_font`
  vorher dasselbe prüft. Wer `draws` je auslöst, findet im Log ein ERROR „panic: …“ vor der
  erklärenden Warnung.
- **Schmales Fenster:** `row_help_line` begrenzt die Breite nach unten auf `LABEL_WIDTH`
  (200 px). Ist die Seite schmaler, wird die Hilfezeile am Rand abgeschnitten statt mit „…“
  gekürzt. Nur bei sehr schmalen Fenstern.
- **Einheit ungesetzter Längen:** `UiState::length_units` hängt am Pfad mit Index
  (`rules[3].geometry.width`). Nach dem Löschen oder Verschieben einer Regel gilt eine gemerkte
  Einheit für die Regel, die jetzt an dieser Stelle steht. Wirkt nur auf ungesetzte Werte.

## Testlauf

- **Arbeitskopie:** `git reset --hard dev` → `0098ed8`; eigenes `target`, am Ende per
  `cargo clean` gelöscht.
- **Statische Prüfungen:**
  - `cargo +1.97.0 fmt --all -- --check`: sauber.
  - `cargo +1.97.0 clippy -p tessera-settings -p tessera-config -p tessera-rgb -p tessera-fx --all-targets --locked -- -D warnings`:
    sauber, auch mit eingehängten Review-Tests.
  - `--target x86_64-pc-windows-gnu`: nicht geprüft, das Ziel ist für 1.97.0 nicht installiert.
- **Tests:** `cargo +1.97.0 test -p tessera-settings -p tessera-config --locked --no-fail-fast`.
  Ohne meine Tests: 771 grün, 0 rot, 6 ignoriert. Darunter sind `a_damaged_font_is_skipped`,
  `fonts_egui_cannot_draw_with_are_found`, `a_length_shows_its_unit_and_switches_the_notation`,
  `a_tiny_geometry_probably_meant_percent` und die übernommenen `review_p6a10`,
  `review_p6a10_pages`.
- **Eigene Tests**, vorübergehend eingehängt und danach wieder entfernt:
  - `review_p6a11` (Einstellungen), 5 Tests:
    - grün: `p6a11_a_caught_panic_of_the_trial_leaves_nothing_behind`,
      `p6a11_the_font_check_at_the_start`;
    - **rot:** `p6a11_a_fraction_of_a_percent_is_shown_as_written` (N1),
      `p6a11_switching_the_unit_there_and_back_keeps_the_number` (N1),
      `p6a11_a_number_that_is_no_length_is_not_written` (N2).
  - `review_p6a11` (Konfiguration), 3 Tests:
    - grün: `p6a11_the_case_of_the_report_warns`, `p6a11_small_pixel_windows_that_are_meant_so`;
    - **rot:** `p6a11_tiny_windows_written_in_pixels_explicitly` (N3).
- **Code-Lektüre:**
  - die Diffs von `119e532` und `3abc063`;
  - `epaint-0.33.3/src/text/fonts.rs:200-212`, `font.rs:186`, `egui-0.33.3/src/widgets/label.rs:276-290`;
  - `tessera_core::rules::Length`;
  - `tessera_common::install_panic_hook`.
- **Nicht ausgeführt** (Vorgaben): keine Tessera-Programme gestartet, auch nicht die
  Einstellungen; kein `tesserac`, keine Pipes, keine Registry, kein Browser.

## Was nur mit der laufenden Anwendung prüfbar ist

- Wie die gekürzte Hilfezeile mit Tooltip bei 125 % und 150 % Skalierung wirkt.
- Ob die Tab-Reihenfolge Save, Navigation und Felder in sinnvoller Folge erreicht. Die
  Fokusrahmen selbst sind kopflos geprüft.

## Begründung der Note

- **Warum bestanden:**
  - Beide mittleren Befunde aus Versuch 10 sind gründlich behoben. Die Schriftprüfung trifft
    genau die Abbruchstellen von egui und hat eine zweite, sauber isolierte Sicherung.
  - Die Zeilen mit Hilfe sind 41–47 px hoch, die verlangte Dichte.
  - N3–N8 sind vollständig und getestet.
  - Der Fall des Nutzers (99 als Prozent gemeint) ist in den Einstellungen und im Check gelöst.
- **Warum nicht höher:**
  - Das neue Längenfeld zeigt Prozent mit Nachkommastellen falsch an und verliert sie beim
    Umschalten (N1).
  - Es nimmt nicht endliche Zahlen an (N2).
  - Die neue Warnung kennt keinen Ausweg für gewollt kleine Fenster (N3).
- **Ergebnis:** 8.8 liegt über der Schwelle von 8.5, also **BESTANDEN**. N1 sollte vor dem
  nächsten Release behoben werden, weil der Nutzer Prozentwerte verwendet.

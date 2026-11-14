# Review Phase 6 – Einstellungsanwendung (Nachtrag, kurz: Layout Device layout, Auswahlkacheln, Apps-Seite scrollt getrennt) (Versuch 17)
**Note: 8.3 / 10** — **NICHT BESTANDEN** (Schwelle 8.5)

## Gegenstand und geprüfter Stand

Branch `fix/settings-layout` (Worktree `.claude/worktrees/settings-layout`), Commits
`9cf6370..4c7aff1`:

- `f8ebe1f` fix(settings): Geräteliste als Spalte, Canvas wird an seine Größe angepasst
  (`device_layout.rs`, Feld `fitted`).
- `f861423` fix(settings): Auswahlkacheln teilen die Zeilenbreite und zeigen die ganze
  Beschreibung (`kit.rs` `choice_size`/`choice_text`/`choice_tile`, `theme::CHOICE_MAX_WIDTH`).
- `4c7aff1` feat(settings): App-Liste und App scrollen getrennt (`rules_page.rs`,
  `mod.rs::central`, `docs/settings.md`, `CHANGELOG.md`).

Am Produktcode habe ich nichts geändert. Meine Tests liegen in
`review-tests/phase-6-attempt-17.rs`. Sie liefen vorübergehend über ein
`#[path]`-Modul `review_p6a17` in `ui/mod.rs`; der Eintrag ist wieder entfernt.

| Prüfung | Ergebnis |
|---|---|
| `cargo +1.97.0 fmt --all -- --check` | sauber |
| `cargo +1.97.0 clippy -p tessera-settings --all-targets -- -D warnings` | sauber |
| `cargo +1.97.0 test -p tessera-settings` | grün (Bibliothek 447, 2 ignoriert; Integrationstests grün) |
| meine 5 Review-Tests | 3 grün, 2 rot (P6v17-M1, P6v17-N1) |

### Zusammenfassung

- **Device layout: behoben.**
  - Die Liste steht als Spalte neben dem Canvas.
  - Die Ansicht wird nach einer Größenänderung neu eingepasst, bis jemand zoomt oder
    verschiebt. Ein Verschieben per Ziehen auf leerem Canvas hält die Ansicht auch bei einem
    schmaleren Fenster.
  - Das Ziehen eines Geräts setzt `fitted` nicht zurück, `fit_after_drag` bleibt unverändert.
  - Die Bildlaufleisten schweben (egui-Standard, kein eigener Stil), deshalb ändert ein
    Scrollbalken die Breite des Canvas nicht.
- **Auswahlkacheln: zum Teil.** Die Beschreibungen erscheinen jetzt vollständig, und die Kacheln
  werden höher statt abzuschneiden. **Aber:** Teilen sich die Kacheln die Zeile, rutscht bei
  vielen Breiten die letzte Kachel allein in eine zweite Zeile (M1). Das passiert auch genau bei
  880 pt, also auf jeder schmalen Seite in einem breiten Fenster (Bar: Off/Top/Bottom).
- **Apps-Seite: funktioniert.**
  - Liste und App scrollen getrennt.
  - Ein Sprung (Suche, Probleme) zur letzten Variante der letzten von 40 Apps wählt die App aus
    und scrollt das Feld im eigenen Bereich der App ins Bild.
  - Beim kleinsten Fenster (760 × 480) bleibt die Aufteilung im Fenster.
  - Die Community-Unterseite scrollt weiter wie jede andere Seite.
  - Kleiner Fehler: Die Behauptung „jede App behält ihre Stelle“ stimmt nicht, wenn man zu einer
    kürzeren App wechselt (N1).

## Bewertung nach Kriterien

| Kriterium | Gewicht | Teilnote | Begründung |
|---|---|---|---|
| Korrektheit & Robustheit (Datenintegrität) | 35 % | 7.8 | Device layout und die getrennt scrollende Apps-Seite sind richtig, und das Zeichnen schreibt nichts. **Abzug:** M1. Gerade im Normalfall, wenn sich die Kacheln die Zeile teilen, bricht die letzte Kachel um, bei 3 Kacheln und 880 pt jedes Mal. Dazu N1 (Stelle geht verloren, ein Frame lang falscher Versatz). |
| Feature-Vollständigkeit | 20 % | 8.5 | Alle drei Wünsche sind umgesetzt, und die Beschreibungen stehen ganz da. Das Versprechen „die Kacheln teilen die Zeile“ hält nur bei einem Teil der Breiten. |
| Testqualität & Abdeckung | 15 % | 7.9 | Jede Änderung hat einen Test. Der Kacheltest prüft aber nur die zwei begrenzten Fälle (2000 und 420 pt), in denen `clamp` greift, und gerade nicht das Teilen der Zeile. Der Rules-Test prüft nur das Prädikat `scrolls_itself`, nicht den Aufbau mit zwei Scrollbereichen. Für Sprünge innerhalb der neuen Bereiche gibt es keinen Test. |
| Performance / geringe Last | 10 % | 9.0 | `choice_text` setzt Titel und Beschreibung zweimal je Frame (Größe und Zeichnen). Der Galley-Cache von egui fängt das ab. Die Neueinpassung läuft nur bei einer Größenänderung. |
| Codequalität | 10 % | 8.8 | `choice_text` als einzige Quelle für Messen und Zeichnen ist sauber. `fitted` ist klar dokumentiert, und an allen Stellen, die die Ansicht ändern (Zoom-Knöpfe, Strg+Rad, Verschieben), wird es zurückgesetzt. Kein `unwrap`/`expect`. Die Sonderbehandlung in `central` ist knapp und kommentiert. |
| Dokumentation | 10 % | 8.8 | CHANGELOG (Changed/Fixed) und `docs/settings.md` sind passend und knapp. Der Kommentar „Every app keeps its own place“ (`rules_page.rs:120-121`) stimmt nicht ganz (N1). |

**Rechnung:** 0.35·7.8 + 0.20·8.5 + 0.15·7.9 + 0.10·9.0 + 0.10·8.8 + 0.10·8.8
= 2.730 + 1.700 + 1.185 + 0.900 + 0.880 + 0.880 = **8.275 ≈ 8.3**

## Status früherer Befunde

Die Befunde aus Versuch 16 (P6v16-N1, N2) und P6v13-N1 sind nicht Gegenstand dieses Nachtrags.

## Neue Befunde

### P6v17-M1 (mittel) – Die letzte Auswahlkachel bricht um, obwohl die Zeile reicht
`choice_size` (`crates/settings/src/ui/kit.rs:392-393`) teilt die verfügbare Breite exakt auf:
`(available − gap·(n−1)) / n`. Die Summe der Kacheln ist damit genau die Zeilenbreite. egui rundet
die Rechtecke (`round_ui`), die letzte Kachel ragt um Bruchteile eines Punkts über den Rand, und
`horizontal_wrapped` setzt sie allein in eine zweite Zeile.

Test `quick_choice_rows_do_not_wrap_by_rounding`: Umbruch bei 13 von 50 geprüften Breiten, darunter
- **3 Kacheln bei verfügbaren 880 pt** (`CONTENT_MAX_WIDTH`). Das ist der Normalfall der Bar-Seite
  in einem breiten Fenster.
- 4 Kacheln bei 773, 848, 885, 960, 1034 pt und weiteren. Das betrifft die breite
  Wallpaper-Seite und krumme Breiten durch die Skalierung.

Genau das hat der Auftraggeber bemängelt (Kacheln auf einem breiten Fenster), jetzt mit einem
anderen Fehlbild. Behebung: die Breite etwas kleiner wählen, etwa
`((available − gap·(n−1)) / n − 0.5).floor()` vor dem `clamp`. Danach den Review-Test übernehmen.

### P6v17-N1 (niedrig) – Die Scroll-Stelle einer App geht beim Wechsel zu einer kürzeren App verloren
Die ID des Detail-Scrollbereichs nimmt `shown_app`, und das wird **vor** der Liste gelesen
(`crates/settings/src/ui/rules_page.rs:123`, verwendet in Zeile 153). Ein Klick in der Liste
ändert `rule_app` im selben Frame. In diesem Frame zeichnet `detail` deshalb die neue App im
Scrollbereich der alten App. egui begrenzt dabei den Versatz der alten App auf die Höhe der neuen
und speichert ihn. Die Folgen:
- Die alte App verliert ihre Stelle.
- Die neue App erscheint einen Frame lang mit dem Versatz der alten.

Test `every_app_keeps_its_own_place`: lange App 200 pt nach unten gescrollt, dann zur kurzen App
und zurück; danach steht sie wieder oben (254 → 454). Behebung: Die ID erst nach `app_list` aus
`ctx.state.rule_app` lesen, im Closure des Detailbereichs.

Hinweis (kein Befund): Wählt ein Sprung eine App weit unten aus, scrollt die Liste nicht zu ihrer
Zeile, sie bleibt außer Sicht. Vorher war das ähnlich. Mit dem eigenen Scrollbereich der Liste
ginge ein `scroll_to_me` auf der gewählten Zeile, wenn `follow_highlight` umschaltet.

## Geprüft (kurz)

- `device_layout.rs`:
  - `allocate_ui_with_layout(top_down)` für die Liste.
  - `fitted` wird bei beiden Zoom-Knöpfen, bei Strg+Rad und beim Verschieben auf `None`
    gesetzt, beim Ziehen eines Geräts nicht.
  - Die Toleranz von 0.5 pt verhindert, dass die Ansicht hin und her springt.
  - Der „Fit“-Knopf setzt `fitted` wieder.
  - Mein Test: Die Ansicht öffnet eingepasst (≥ 5 %), folgt einem breiteren Fenster und hält
    die Ansicht nach dem Verschieben bei einem schmaleren Fenster.
- `kit.rs`: alle sechs Aufrufer der Schnellwahl (Bar, Wallpaper, Layout, RGB, Updates, Rules).
  Höhe nach der höchsten Beschreibung, kein „…“ mehr, die Sperre gilt weiter über
  `add_enabled_ui`.
- `rules_page.rs` und `mod.rs`:
  - `scrolls_itself` umgeht den Seiten-Scrollbereich, nur die Community-Unterseite bleibt darin.
  - Ein Sprung in den Detailbereich scrollt dort, denn egui verbraucht das Scroll-Ziel im
    innersten Bereich, der danach endet.
  - Kleinstes Fenster: Mindesthöhe 240 pt, das Fenster misst mindestens 760 × 480.
  - Die Trennlinie geht über die Höhe beider Bereiche.

## Nicht geprüft

Keine Programme gestartet, keine Bedienung des Desktops (Vorgabe). Die Darstellung mit echter
Skalierung (125 %, 150 %) und das Scrollen mit Touchpad am echten Fenster prüft der Auftraggeber.

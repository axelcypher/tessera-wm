# Review Phase 6 – Einstellungsanwendung (Nachtrag: Befunde von Versuch 15, Zusammenführung des RGB-Status) (Versuch 16)
**Note: 8.9 / 10** — **BESTANDEN** (Schwelle 8.5)

## Gegenstand und geprüfter Stand

Branch `settings-redesign` (Worktree `tessera-wm-redesign`), Stand `88bcf8b`. Geprüft wurde nur,
was nach dem in Versuch 15 geprüften Commit `98685b4` hinzukam, und davon nur `crates/settings`:

- `479fc8e` fix(settings): Befunde von Versuch 15 (P6v15-M1, N1 bis N4) und die Übernahme der
  Review-Tests als `crates/settings/src/ui/review_p6a15.rs`.
- `88bcf8b` Merge von `dev`: Er bringt den Umbau des RGB-Gerätestatus aus `eab93bc`
  (`rgb_status::view`, gemalter `dot`, Texte in `rgb_status::text`) und löst den Konflikt mit der
  Neugestaltung. `rgb_status::panel` (Status auf der Unterseite eines Geräts) und
  `rgb_status::mark` (Zusammenfassung auf der Kachel) setzen jetzt auf `view` auf. Der Test über
  die Unterseite ersetzt den alten Test über den Lighting-Tab.

Den übrigen Inhalt des Merges habe ich nicht geprüft, er wurde auf `dev` schon geprüft. Am
Produktcode habe ich nichts geändert. Meine Tests liegen in `review-tests/phase-6-attempt-16.rs`.
Sie liefen vorübergehend als `ui/review_p6a16.rs`; Modul und Eintrag in `ui/mod.rs` sind wieder
entfernt.

| Prüfung | Ergebnis |
|---|---|
| `cargo +1.97.0 fmt --all -- --check` | sauber |
| `cargo +1.97.0 clippy -p tessera-settings --all-targets -- -D warnings` | sauber |
| `cargo +1.97.0 test -p tessera-settings` | grün (Bibliothek 439, 2 ignoriert; Integrationstests grün). Die 7 übernommenen Tests aus Versuch 15 sind grün. |
| meine 5 Review-Tests | 3 grün, 2 rot (P6v16-N1) |

### Zusammenfassung

- **Die Befunde aus Versuch 15 sind behoben**, bis auf eine Folge von M1.
  - `Page::locate` nimmt die Schlüssel der Seite selbst aus (`main_keys`, zurzeit
    `layout.default`). Suche und Problemsprung landen auf der Seite, und ein Problem an
    `layout.default` zählt nicht mehr auf „More options“.
  - General und Daemon finden ihre Unterseite jetzt über die Gruppen (`locate_group`). Die
    doppelten Schlüssellisten in den `SubDef`s sind weg.
  - Alle Schnellwahlen nehmen die Sprung-Markierung auf (`kit::quick_choice_at`), die
    Updates-Schnellwahl ist ein Undo-Schritt, und der Maximieren-Knopf reagiert auf Klick und
    Tastatur.
  - Der Doku-Satz ist gestrichen.
- **Offen bleibt die dritte Folge von M1** (P6v16-N1): Wählt man in einer Datei ohne `[layout]`
  eine Schnellwahl, trägt „More options“ weiter den Chip „1 changed“. Ursache:
  `doc.changes()` meldet die neue Tabelle als Pfad `layout`.
- **Beim Merge ging nichts verloren.** Beide Seiten sind erhalten:
  - von `dev`: `View` als einzige Quelle für Stufe, Kurztext, Ursache, Details und „Retry now“,
    der gemalte Punkt in den Listen der Geräteanordnung, `text` als Textblock, `tooltip`,
    `canvas_dot`;
  - von der Neugestaltung: `panel` auf der Unterseite (Punkt, Status, Ursache, „Retry now“
    rechts, Fehler in normaler Schrift, Rest schwach), `mark` auf der Kachel und der Ring in
    Hintergrundfarbe um den Canvas-Punkt.
  - `row` (der aufklappbare Status des Lighting-Tabs) ist mit dem Tab entfallen.
- **Zum Merge-Test** (P6v16-N2): Der Test über die Unterseite prüft zwei Dinge der alten
  Redesign-Fassung nicht mehr, den Fehlertext selbst und das Fehlen von „Retry now“ bei einem
  nicht gemeldeten Gerät. Mein Test zeigt, dass beides stimmt.

## Bewertung nach Kriterien

| Kriterium | Gewicht | Teilnote | Begründung |
|---|---|---|---|
| Korrektheit & Robustheit (Datenintegrität) | 35 % | 8.8 | M1 im Kern behoben (Sprung, Suche, Problem-Marker), N1 bis N3 richtig behoben. Der Merge erhält das Verhalten beider Seiten, und das Zeichnen schreibt nichts. **Abzug:** P6v16-N1 (Chip auf „More options“ bei neuer Tabelle). Auf General und Daemon fehlt in diesem Fall der Chip auf der Unterseite. |
| Feature-Vollständigkeit | 20 % | 9.0 | Alles, was der Bericht verlangte, ist umgesetzt. Status, Ursache, Details und Retry sind auf der Unterseite, Punkt und Kurztext auf der Kachel, wie `docs/settings.md` es beschreibt. |
| Testqualität & Abdeckung | 15 % | 8.8 | Die Review-Tests aus Versuch 15 laufen in der Suite, darunter der globale Test „jeder Suchtreffer steht dort, wo `locate` hinzeigt“. Neu ist ein Test für den gemalten Punkt. **Lücken:** Der Merge-Test verliert zwei Prüfungen (N2). Für den Maximieren-Knopf per Klick oder Tastatur gibt es keinen Test, und die Chips bei neuen Tabellen sind nicht getestet. |
| Performance / geringe Last | 10 % | 8.8 | Unverändert gering. `locate_group` baut je Aufruf einen String, `main_keys` parst je Aufruf. Pro Frame ist das vernachlässigbar. |
| Codequalität | 10 % | 8.9 | Die Gruppen sind die einzige Quelle für General und Daemon. `quick_choice_at` ist ein schlanker Zusatz, `rgb_status` trennt Sicht und Zeichnung sauber. Auf Layout steht die Seite selbst jetzt in drei Listen (`LAYOUT_SHOWN`, `LAYOUT_SUBPAGES`, `main_keys`). `mark` hat einen Zweig für „nicht gemeldet“, den die Kachel nie nutzt (N2). |
| Dokumentation | 10 % | 8.9 | Der Satz zum Kontrast ist neutral. Die Doc-Kommentare in `rgb_status` und `kit` sind genau. `docs/settings.md` passt zum Verhalten der Kachel (Punkt und wenige Worte) und der Unterseite (Ursache und **Retry now**). |

**Rechnung:** 0.35·8.8 + 0.20·9.0 + 0.15·8.8 + 0.10·8.8 + 0.10·8.9 + 0.10·8.9
= 3.080 + 1.800 + 1.320 + 0.880 + 0.890 + 0.890 = **8.86 ≈ 8.9**

## Status früherer Befunde

- **P6v15-M1** (`layout.default` auf „More options“): **größtenteils behoben.**
  - `Page::main_keys` (`crates/settings/src/ui/pages.rs:316`) nimmt den Schlüssel von `locate`
    aus. Suche, Problemsprung und Problem-Marker landen auf der Seite. Die Tests
    `the_default_layout_is_located_on_the_page`, `every_search_target_is_shown_where_locate_points`
    und `problem_jumps_to_concrete_settings_land_on_them` sind grün und laufen in der Suite.
  - Die dritte Folge (Chip auf „More options“ nach einer Schnellwahl in einer Datei ohne
    `[layout]`) besteht weiter, siehe P6v16-N1.
- **P6v15-N1** (Markierung der Schnellwahl): **behoben.** `kit::quick_choice_at` ruft
  `take_highlight` für jeden geschriebenen Schlüssel auf der Antwort der Kachelreihe auf. So machen
  es Bar, Wallpaper, Layout, Lighting und Updates.
- **P6v15-N2** (Updates zwei Undo-Schritte): **behoben.** `updates::choose` fasst die Schritte mit
  `undo_mark`/`join_since` zusammen. `update_choice_is_one_undo_step` ist grün.
- **P6v15-N3** (Maximieren per Tastatur): **behoben.** `chrome.rs:132-134` sendet bei
  `max.clicked()` `ViewportCommand::Maximized(!frame.maximized)` statt
  `TitleBar::toggle_maximize` aufzurufen; das ist gleichwertig und plattformneutral. Mein Test
  zeigt: Ein Klick maximiert, ein Klick im maximierten Zustand stellt wieder her, und Tab bis
  zum Knopf plus Enter maximiert.
- **P6v15-N4** (Kleinigkeiten): **behoben.** Der Satz „The client chose …“ ist gestrichen. Die
  doppelten Listen für General und Daemon sind weg (`locate_group`, `pages.rs:406`). Für Layout
  bleibt die Aufteilung, jetzt mit `main_keys` als dritter Stelle (Hinweis, kein Befund).
- **P6v13-N1:** nicht Gegenstand, bleibt offen.

## Geprüft (kurz)

- `Page::locate` mit `main_keys` und `locate_group`. Verschachtelte Pfade und Listenelemente
  eines Gruppenschlüssels (`general.float_override[0]`) landen in der Gruppe. Unbekannte und nur
  ähnlich beginnende Schlüssel (`general.focus_follows_mouse_extra`) landen auf „More options“,
  die Tabelle selbst auf der Seite (Test `groups_locate_nested_paths`).
- `kit::quick_choice_at` an allen fünf Aufrufstellen. Die Sperre gilt weiterhin über
  `add_enabled_ui`.
- Den Merge von `rgb_status.rs` gegen beide Eltern:
  - Retry nur bei `can_retry` und gemeldetem Gerät. Das Ziel ist das Gerät auf der Unterseite
    (`Job::RgbRetry { device: Some(name) }`).
  - Details mit dem Fehler in normaler Schrift. `UNKNOWN`/`UNKNOWN_DETAILS` bei einem nicht
    gemeldeten Gerät.
  - Der Tooltip in den Listen der Geräteanordnung, der gemalte `dot` dort und im Inspektor, und
    `canvas_dot` nur bei Problemen.
- `device_layout.rs`: Die vier Stellen von `state_sign` verwenden jetzt den gemalten Punkt.
- Die Kachel (`rgb_page.rs:466-473`) zeigt Zeichen, Farbe und `view.title`. Die Ursache ist dort
  nicht mehr enthalten, die alte Fassung zeigte sie mit `headline`. Das passt zur Beschreibung in
  `docs/settings.md` („a coloured dot and a few words“). Die Ursache steht auf der Unterseite
  und im Tooltip. Kein Befund.

## Neue Befunde

### P6v16-N1 (niedrig) – Chip „1 changed“ bei einer neuen Tabelle auf der falschen Unterseite
`Document::changes` (`crates/settings/src/document.rs:746`, über `value::diff`) meldet eine
Tabelle, die es auf der Festplatte noch nicht gibt, als *einen* Pfad (`layout`, `general`).
`kit::changed` (`crates/settings/src/ui/kit.rs:179-185`) legt diesen Pfad mit `locate` ab.
- **Layout:** In einer Datei ohne `[layout]` landet nach der Schnellwahl `layout` über
  `LAYOUT_SUBPAGES` (`pages.rs:503`, „More options“ mit dem Schlüssel `layout`) auf „More
  options“. Die Unterseite trägt den Chip „1 changed“, obwohl dort nichts geändert ist. Das ist
  die dritte Folge aus P6v15-M1, und `main_keys` greift dabei nicht.
- **General/Daemon:** Wird in einer Datei ohne `[general]` ein Wert einer Gruppe geändert (z. B.
  `focus_follows_mouse`), bekommt die Unterseite „Focus and mouse“ keinen Chip. Nur der
  Seitenkopf zählt die Änderung. Das ist ein kleiner Fortschritt gegenüber vorher (Chip auf „More
  options“).

Tests `layout_quick_choice_in_a_new_table_marks_no_subpage` und
`general_change_in_a_new_table_marks_its_subpage` sind rot. Der Fall mit vorhandener Tabelle ist
in beiden Tests grün. Behebung: In `kit::changed` eine hinzugefügte Tabelle in ihre Blattpfade
auflösen, bevor `locate` gefragt wird, etwa mit einer Variante von `changes`, die neue Tabellen
rekursiv aufzählt. Danach die beiden Tests übernehmen.

### P6v16-N2 (niedrig) – Merge-Test schwächer als vorher, toter Zweig in `mark`
- Der Test `the_device_subpage_shows_the_status_and_retries`
  (`crates/settings/src/ui/rgb_status.rs:274-300`) hat beim Konflikt zwei Prüfungen der
  Redesign-Fassung verloren:
  - dass der Fehlertext selbst („no Corsair cooler found“) auf der Unterseite steht,
  - dass ein nicht gemeldetes Gerät **kein** „Retry now“ zeigt.

  Beides stimmt heute (Test `merged_device_status_on_subpage_and_tile`), wird aber in der Suite
  nicht mehr geprüft.
- `mark` (`rgb_status.rs:169-176`) liefert für „nicht gemeldet“ ein schwaches „●“, und der Test
  prüft das (`rgb_status.rs:305`). Die Kachel ruft `mark` aber nur für gemeldete Geräte auf und
  zeigt sonst „no status“ (`rgb_page.rs:466-473`), und `dot` zeichnet für diesen Fall nichts.
  Besser wäre: Zeichen und Verhalten an `dot` angleichen oder `mark` nur mit einer Stufe
  aufrufen.
- Die Klick- und Tastaturprüfung des Maximieren-Knopfs (P6v15-N3) steht nicht in der Suite.

Behebung: die beiden Prüfungen wieder aufnehmen und `merged_device_status_on_subpage_and_tile`
und `maximize_button_toggles_by_click_and_keyboard` aus `review-tests/phase-6-attempt-16.rs`
übernehmen.

## Nicht geprüft

Keine Programme gestartet, keine Bedienung des Desktops (Vorgabe). Das Maximieren über
`ViewportCommand::Maximized` mit der eigenen Titelleiste am echten Fenster prüft der Auftraggeber.
Das gilt auch für die Punkte aus Versuch 15 (Ziehen, Einrasten, Snap-Flyout, Windows 10,
Monitore mit anderer Skalierung).

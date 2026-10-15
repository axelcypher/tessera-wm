# Review Phase 4 – Statusleiste tessera-bar (Versuch 5, Nachprüfung: P4v4-N1 bis N4)
**Note: 8.9 / 10** — BESTANDEN (Schwelle 8.5)

## Zusammenfassung

Nachprüfung des Fix-Commits `fd0774f` (P4v4-N1 bis N4 aus Versuch 4, 8.8) auf dem Stand
`9ae6702` (Branch `dev`). Am Produktcode habe ich nichts geändert. Meine Tests liegen in
`review-tests/phase-4-attempt-5-config.rs` und `review-tests/phase-4-attempt-5-poller.rs`. Zum
Ausführen lagen sie vorübergehend in `crates/config/tests/` und als Modul neben
`crates/bar/src/platform/poller.rs`.

**Ergebnis:**
- **P4v4-N1 ist behoben.**
  - Ein Rücklesewert wird verworfen, wenn während der Abfrage eine Nachricht eintrifft
    (`poller.rs:127-136`). Der Job bleibt fällig und wird nach der neuen Stufe erneut gelesen.
  - Mein Test mit einem Mausrad, das bei *jedem* Rücklesen eine neue Stufe schickt, zeigt nur 50
    und 70: Kein älterer Wert wird gezeigt, und der letzte wird gelesen.
- **P4v4-N2 ist behoben.**
  - `floating_bar` prüft jetzt jeden `[[monitors]]`-Eintrag einzeln (globaler plus eigener
    Offset), dazu Overrides per Index, Alias, `"primary"` und Modellname.
  - Unsichere Auswahlen warnen nur, wenn kein möglicher Monitor genug Platz hat.
  - Der Fall aus Versuch 4 warnt jetzt genau für Monitor 1.
- **P4v4-N3** (nur Doku) ist behoben: `docs/bar.md:397-402` und `weather.rs:62-66` beschreiben
  den Backoff richtig (2, 4, 8 min; ab 8 min holt ein Refresh die Anfrage auf 5 min vor).
- **P4v4-N4** (Migration) ist als Grenze dokumentiert: `docs/migration.md:213`, Hinweis im
  Bericht (`migrate/bar.rs:299-304`).
- **Neu ist ein niedriger Befund (P4v5-N1):** Die neue Prüfung wendet eine nur möglicherweise
  zutreffende Override-Auswahl *nach* allen sicheren an, auch nach späteren. Zur Laufzeit gewinnt
  aber das spätere Override, deshalb gibt es eine falsche Warnung. Dazu ein Hinweis zur Annahme
  „Eintrag i = Monitor i“.

Keine kritischen, hohen oder mittleren Befunde.

## Bewertung nach Kriterien

| Kriterium | Gewicht | Teilnote | Begründung |
|---|---|---|---|
| Korrektheit & Robustheit | 35 % | 9.0 | <ul><li>N1 an der Ursache behoben. Das Verwerfen ist auf Rücklesungen beschränkt (`reading_back`); reguläre Lesungen werden nie verworfen.</li><li>Ein verworfener Wert hinterlässt keinen falschen Zustand: `run_after` wird übersprungen, der Job bleibt fällig, `is_new` vergleicht weiter mit dem zuletzt *gezeigten* Wert.</li><li>Bei einer Pause während des Rücklesens fällt die Lesung weg, und nach dem Fortsetzen kommt die nächste reguläre. Das ist richtig, weil die Leiste dann unsichtbar ist.</li><li>N2: Die Logik bildet die Laufzeitregeln nach: `BarMonitor::matches` mit Alias, Modell-Teilstring und ID; globaler plus eigener Offset; Overrides in Reihenfolge.</li></ul>**Abzüge:** <ul><li>P4v5-N1: falsche Warnung bei einer bestimmten Override-Reihenfolge.</li><li>Die Annahme „Eintrag i = Monitor i“ gilt nur, wenn alle Einträge zugeordnet sind (Hinweis unten).</li><li>Unverändert: der Rest von V2-N2 (unter 0,5 DIP) und kein Lauf des Windows-Codes der Leiste.</li></ul> |
| Feature-Vollständigkeit (vs. yasb) | 20 % | 8.5 | Unverändert (der Commit behebt nur Befunde). Es fehlen weiter echte Tray-Icons, Medien-Steuerknöpfe, Taskleiste, Benachrichtigungen, Diagramme, Auto-Hide. |
| Testqualität & Abdeckung | 15 % | 9.0 | <ul><li>Die Reviewer-Tests sind übernommen: `config/tests/review_p4v4.rs` (der frühere rote Test ist jetzt grün und um weitere Fälle pro Monitor ergänzt), `bar/tests/review_p4v4.rs` und der Poller-Test als Unit-Test.</li><li>Neu: `a_read_back_dropped_for_another_message_is_taken_again`.</li><li>Meine Tests: `ok_a_wheel_turned_during_every_read_back`, `ok_per_monitor_cases`, `ok_overrides_by_index_and_alias` grün; zwei `obs_`-Tests belegen P4v5-N1 und die Annahme zu Monitoren ohne Eintrag.</li></ul>**Lücken:** <ul><li>Kein Test kombiniert eine unsichere Override-Auswahl mit einem späteren sicheren Override (P4v5-N1).</li><li>Der Layout-Property-Test erlaubt weiter 0,51 DIP (V2-N2).</li></ul> |
| Performance / geringe Last | 10 % | 8.9 | Unverändert. Die Prüfung nach dem Rücklesen ist ein `rx.is_empty()`; eine verworfene Lesung kostet eine WMI-Abfrage mehr, aber nur während das Rad gedreht wird. |
| Codequalität | 10 % | 8.9 | <ul><li>`Pick`, `BarSlot` und `Found` trennen Auswahl, Monitor und Sammeln der Warnungen; der Doc-Kommentar von `floating_bar` beschreibt die Regeln genau.</li><li>Clippy und Formatierung sind sauber.</li></ul>**Abzüge:** <ul><li>`floating_bar` ist mit etwa 200 Zeilen für eine Warnung recht verschachtelt: `sure` hängt von vier Bedingungen ab, und `alone` wird nach den sicheren Overrides angewandt (Ursache von P4v5-N1).</li></ul> |
| Dokumentation | 10 % | 9.0 | <ul><li>N3: `bar.md:397-402` stimmt jetzt mit `FetchPolicy::wait`/`deferred` überein (Backoff 2/4/8 min, `MIN_REFETCH` 5 min).</li><li>N4: `migration.md:213` mit zwei Beispielen (1050, 1024; beide in `COMMON_HEIGHTS`).</li><li>`configuration.md:968` sagt „for the monitor of each `[[monitors]]` entry by itself“.</li><li>CHANGELOG ergänzt.</li></ul>**Abzug:** Dass Monitore ohne Eintrag nur geprüft werden, wenn ein Index sie nennt, steht nur im Doc-Kommentar, nicht in `configuration.md`. |

Rechnung: 0.35·9.0 + 0.20·8.5 + 0.15·9.0 + 0.10·8.9 + 0.10·8.9 + 0.10·9.0
= 3.150 + 1.700 + 1.350 + 0.890 + 0.890 + 0.900 = **8.880 ≈ 8.9**

## Status der Befunde aus Versuch 4

| ID | Befund | Status | Beleg |
|---|---|---|---|
| P4v4-N1 | Ein Wert während des Rücklesens wird vom älteren Messwert überholt | **behoben** | `crates/bar/src/platform/poller.rs:127-136` (`reading_back`, Verwerfen und `read_back = true`). Tests `a_level_requested_during_the_read_back_is_not_undone` (übernommen), `a_read_back_dropped_for_another_message_is_taken_again`, mein `ok_a_wheel_turned_during_every_read_back` (gemeldet `[50, 70]`, 5 Lesungen), alle grün. |
| P4v4-N2 | Ein Monitor mit genug Offset unterdrückt die Warnung für alle | **behoben** (Folgepunkt P4v5-N1) | `crates/config/src/validate.rs:487-546` (`floating_bar`), `:549-551` (`moves`), `:565-616` (`BarSlot`, `pick`), `:617-652` (`Found`), `:655-696` (`floating_bar_gap` je Monitor). Tests `one_monitor_with_an_offset_hides_the_others` (jetzt grün) und weitere in `config/tests/review_p4v4.rs`; meine `ok_per_monitor_cases`, `ok_overrides_by_index_and_alias` grün. |
| P4v4-N3 | `bar.md`: Backoff-Aussage zu allgemein | **behoben** (Doku) | `docs/bar.md:397-402`, `crates/bar/src/weather.rs:62-66`. Verhalten bewusst unverändert (V2-N4). |
| P4v4-N4 | Migration: schwebende untere Leiste auf gängiger Höhe wird obere | **als Grenze dokumentiert** (Migration, nachrangig) | `docs/migration.md:213`, Berichtstext `crates/config/src/migrate/bar.rs:299-304` („or position = "bottom" if it floated above the bottom edge“). Der übernommene Test heißt jetzt `floating_bottom_bar_starting_at_a_common_height_is_a_documented_limit`. |
| V3-N6 | yasb-AppBar: komorebi-Offset gekürzt (Migration) | bewusst offen | Nicht Gegenstand. |
| V2-N2 (Rest) | Überlappung < 0,5 DIP | offen | Nicht Gegenstand. |

## Ausgeführte Prüfungen

- **Stand:** Worktree per `git reset --hard dev` auf `9ae6702`; Windows 11, `cargo +1.97.0`.
- **clippy:** `cargo +1.97.0 clippy -p tessera-settings -p tessera-common -p tessera-cli -p tessera-ipc -p tessera-bar -p tessera-config --all-targets --locked -- -D warnings` → sauber (nativ unter Windows, damit auch die Windows-Module der Leiste); `fmt --check` sauber.
- **Tests:** `cargo +1.97.0 test -p tessera-settings -p tessera-common -p tessera-cli -p tessera-ipc -p tessera-bar -p tessera-config --locked --no-fail-fast` → 940 Tests der Projekt-Suites grün, 0 rot, 10 ignoriert. Darunter `tessera-bar` (148 Unit-Tests einschließlich meines Poller-Tests, `review_p4v4` 2) und `tessera-config` (Unit-Tests 258, `review_p4v4`).
- **Eigene Tests:**
  - `review-tests/phase-4-attempt-5-config.rs` als `crates/config/tests/review_p4v5.rs`: grün `ok_per_monitor_cases`, `ok_overrides_by_index_and_alias`; die zwei Beobachtungstests `obs_a_monitor_without_an_entry_is_assumed_away` und `obs_an_earlier_override_is_checked_after_a_later_one` (P4v5-N1) bestätigen das beschriebene Verhalten.
  - `review-tests/phase-4-attempt-5-poller.rs` als Modul neben `poller.rs` (ruft das private `poll`): `ok_a_wheel_turned_during_every_read_back` grün.
- **Code gelesen:** der vollständige Diff von `fd0774f`. Dazu `assign_monitors` (`core/src/wm/monitors.rs:22-57`, Reihenfolge der Monitore), `BarMonitor::matches` (`config/src/bar.rs:123-135`), `monitors::resolve` der Leiste und `FetchPolicy` (`bar/src/weather.rs:50-73`).
- **Aufräumen:** Alle vorübergehenden Dateien und die `mod`-Zeile sind aus den Crates entfernt, `poller.rs` ist unverändert.

## Gefundene Probleme

### Kritisch
Keine gefunden.

### Hoch
Keine gefunden.

### Mittel
Keine gefunden.

### Niedrig

**P4v5-N1 – `tesserac check`: Eine unsichere Override-Auswahl wird nach späteren Overrides angewandt; falsche Warnung** — BESTÄTIGT (Test)
- **Fundstelle:** `crates/config/src/validate.rs:518-542`. Overrides, die einen Monitor sicher
  und überall treffen, werden in Reihenfolge auf `bar` angewandt. Die übrigen (`alone`, z. B.
  `monitors = "primary"` oder ein Index für Monitore ohne Eintrag) werden danach einzeln auf das
  *Ergebnis* angewandt (`:535-541`), also auch nach späteren Overrides.
- **Laufzeitregel:** „when several entries select a monitor, later entries win“
  (`config/src/bar.rs:253-255`).
- **Test:** `obs_an_earlier_override_is_checked_after_a_later_one`.
  - Konfiguration: globaler Offset oben 30, `[bar]` mit `height = 40`,
    `overrides[0]` für `"primary"` mit `height = 40`, `overrides[1]` für `"all"` mit
    `height = 20`.
  - Zur Laufzeit ist die Leiste überall 20 px hoch und passt.
  - Die Prüfung meldet trotzdem `bar.overrides[0]` mit 40 px.
- **Folge:** nur eine falsche Warnung von `tesserac check`, keine falsche Anwendung. Dasselbe
  Muster gab es schon vor `fd0774f` (jedes Override einzeln auf `[bar]`); selten.
- **Fix:** Für ein `alone`-Override die Leiste aus `[bar]` neu aufbauen: alle sicheren Overrides
  *vor* ihm, dann es selbst, dann die sicheren *nach* ihm.

### Hinweise (kein Befund)

- **Eintrag i = Monitor i:** `floating_bar` setzt den Monitor von `[[monitors]]`-Eintrag `i`
  mit Index `i` gleich (Doc-Kommentar `validate.rs:477-486`). Das stimmt, solange jeder Eintrag
  einen Monitor bekommt (`assign_monitors`: zugeordnete Einträge in Konfigurationsreihenfolge).
  Findet ein Eintrag mit `match` seinen Monitor nicht (Laptop ohne Dock), rücken die Indizes
  nach. Ohne Hardware nicht entscheidbar, als Annahme vertretbar.
- **Monitore ohne Eintrag:** Bei einem Eintrag und `monitors = "all"` wird ein zweiter, nicht
  konfigurierter Monitor nicht geprüft (`obs_a_monitor_without_an_entry_is_assumed_away`).
  Das ist bewusst gegen falsche Warnungen gewählt und im Doc-Kommentar beschrieben, aber nicht in
  `configuration.md`.
- **Alias gleich Modell-Teilstring:** `BarSlot::pick` wertet einen Namen, der Alias eines anderen
  Eintrags ist, für diesen Monitor als „nein“ (`validate.rs:597`). Zur Laufzeit träfe derselbe
  Name auch einen Monitor, dessen Modellname ihn enthält (`bar.rs:131`). Konstruiert.

## Was nur unter echtem Windows prüfbar ist

- Helligkeits-Slider an einem Laptop: WMI-Dauer von Setzen und Lesen; ob beim schnellen Drehen
  die zusätzlichen verworfenen Lesungen spürbar sind.
- Tray-Knopf unter Windows 11 25H2, Start der Leiste in gesperrter Sitzung, Accent-Policy,
  `SC_MONITORPOWER` bei Modern Standby (unverändert aus Versuch 4).
- Ressourcenziele (0,5 % CPU, 40 MB) mit `--stats`.

## Begründung der Note

Alle vier Befunde aus Versuch 4 sind bearbeitet. Der Poller-Befund ist vollständig und robust
behoben, auch für ein dauernd gedrehtes Rad. Die Prüfung schwebender Leisten arbeitet jetzt pro
Monitor und behandelt unsichere Auswahlen bewusst vorsichtig. Wetter und Migration sind ehrlich
dokumentiert. Neu ist nur eine falsche Warnung in einer seltenen Override-Reihenfolge.

Rechnerisch **8.880 ≈ 8.9**. Höher nicht, weil P4v5-N1 und der Rest von V2-N2 offen sind, die
Feature-Lücken gegenüber yasb bleiben und der Windows-Code der Leiste weiterhin nicht ausgeführt
ist. **BESTANDEN.**

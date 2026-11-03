# Review Phase 4 – Statusleiste tessera-bar (Versuch 4, Nachtrag)
**Note: 8.8 / 10** — BESTANDEN (Schwelle 8.5)

## Zusammenfassung
Nachtrags-Review des Fix-Commits `199d498` (V3-N1 bis V3-N5 aus Versuch 3, 8.7) auf dem Stand
`d247904` (Branch `dev`). V3-N6 (Migration, Absicht des Nutzers unklar) ist bewusst offen und
nicht Gegenstand. Am Produktcode habe ich nichts geändert. Meine Tests liegen in
`review-tests/phase-4-attempt-4.rs` (drei Teile, Anleitung im Kopf der Datei); zum Ausführen lagen
sie vorübergehend in `crates/config/tests/`, `crates/bar/tests/` und als Modul neben
`crates/bar/src/platform/poller.rs`.

**Ergebnis:**
- **V3-N2 und V3-N4 sind vollständig behoben.**
- **V3-N1, V3-N3 und V3-N5 sind weitgehend behoben**, jeweils mit einem kleinen Rest:
  - V3-N1: Ein Wert, der während des *Setzens* kommt, überholt das Rücklesen nicht mehr. Ein Wert,
    der während des *Rücklesens* kommt, wird weiterhin vom älteren Messwert überholt
    (P4v4-N1).
  - V3-N3: Overrides und `scale_with_dpi = false` werden geprüft. Weiterhin reicht ein einziger
    `[[monitors]]`-Eintrag mit genug Offset, um die Warnung für alle Monitore zu unterdrücken
    (P4v4-N2). Diesen Teil hatte Versuch 3 ausdrücklich genannt.
  - V3-N5: Die Fälle aus Versuch 3 bleiben unten. Eine schwebende untere Leiste, deren Start
    zufällig genau eine gängige Monitorhöhe ist, wird weiter zur oberen (P4v4-N4, Migration).
- Die Poller-Schleife ist jetzt als `poll()` herausgelöst und mit einer Fake-Probe getestet. Das
  war ein Kritikpunkt der Testqualität in Versuch 3.
- Meine Tests aus Versuch 3 laufen erneut: Alle zu V3-N3, V3-N4 und V3-N5 sind grün. Rot bleiben
  der Rest von V2-N2 (unter 0,5 DIP, nicht Gegenstand von `199d498`), V3-N6 (bewusst offen) und die
  zwei Modelltests zu V3-N1/V3-N2, die die *alte* Schleife nachbilden. Für diese beiden habe ich
  Tests gegen den echten Code geschrieben.

Keine kritischen, hohen oder mittleren Befunde; vier niedrige.

## Bewertung nach Kriterien
| Kriterium | Gewicht | Teilnote | Begründung |
|---|---|---|---|
| Korrektheit & Robustheit | 35 % | 8.8 | Die beiden Laufzeitfehler aus Versuch 3 sind behoben (V3-N2 vollständig, V3-N1 für den gemeldeten Ablauf), die Prüfung schwebender Leisten deckt Overrides und physische Pixel ab. Abzug: die Reste P4v4-N1 (kleineres Zeitfenster als vorher) und P4v4-N2, der Rest von V2-N2 unter 0,5 DIP und weiterhin keine Ausführung des Windows-Codes (Tray-ID, Sitzungsflags). Migrationsreste nach Vorgabe kaum gewichtet. |
| Feature-Vollständigkeit (vs. yasb) | 20 % | 8.5 | Unverändert (der Commit behebt nur Befunde). Es fehlen weiter echte Tray-Icons, Medien-Steuerknöpfe, Taskleiste, Benachrichtigungen, Diagramme, Auto-Hide. |
| Testqualität & Abdeckung | 15 % | 8.7 | `poll()` ist herausgelöst und mit einer Fake-Probe getestet (`read_back_waits_for_newer_levels`); `FetchPolicy::deferred` mit Erfolgs- und Fehlerfall; je ein Test für Overrides und unskalierte Offsets; der Migrationsfall aus Versuch 3 als Regressionstest. Lücken: Der Test zu V3-N1 deckt nur Werte während des Setzens ab, nicht während des Lesens; der Layout-Property-Test erlaubt weiter 0,51 DIP. |
| Performance / geringe Last | 10 % | 8.9 | Die zusätzliche Wetteranfrage nach einem Refresh (V3-N2) entfällt. Die Poller-Schleife prüft nur `rx.is_empty()` zusätzlich. Weiterhin kein `--stats`-Protokoll unter Windows. |
| Codequalität | 10 % | 9.0 | Saubere Extraktion (`poll` mit `post`-Closure statt Mailbox), `deferred` als reine Funktion neben `wait`, `floating_bar_gap` pro effektiver Leiste mit Entdoppelung gleicher Meldungen. clippy `-D warnings` sauber. |
| Dokumentation | 10 % | 8.8 | V3-N4 korrigiert (`bar.md` „Running as administrator“), Einheiten der Offsets in `configuration.md` richtiggestellt, `reserve_space` erwähnt Skalierung und Overrides. Abzug: Der neue Satz zum Wetter-Refresh stimmt im Backoff nicht (P4v4-N3). |

Rechnung: 0.35·8.8 + 0.20·8.5 + 0.15·8.7 + 0.10·8.9 + 0.10·9.0 + 0.10·8.8
= 3.080 + 1.700 + 1.305 + 0.890 + 0.900 + 0.880 = **8.755 ≈ 8.8**

## Status der Befunde aus Versuch 3
| ID | Befund | Status | Beleg |
|---|---|---|---|
| V3-N1 | Rücklesen nach `SetLevel` überholt neuere Werte | **weitgehend behoben** (Rest P4v4-N1) | `crates/bar/src/platform/poller.rs:108-170` (`poll`, `read_back`; vor dem Rücklesen werden wartende Nachrichten zuerst verarbeitet, `:126`). Projekt-Test `read_back_waits_for_newer_levels` grün (Werte 60/65 kommen während des Setzens von 55: gemeldet nur 50 und 65). Mein `a_level_requested_during_the_read_back_is_not_undone` rot: Kommt 60 während des Rücklesens von 55, meldet die Schleife 50, **55**, 60. |
| V3-N2 | Refresh kurz nach einer Vorhersage löst nach 5 min eine Anfrage aus | **behoben** | `crates/bar/src/weather.rs:62-73` (`deferred`: nach einem Erfolg die reguläre nächste Lesung `last_ok + interval`), `crates/bar/src/platform/weather.rs:203-207`. Projekt-Test `a_refresh_shortly_after_a_forecast_keeps_the_interval`, mein `a_refresh_shortly_after_a_forecast_keeps_the_regular_request` (auch mit 60-min-Intervall) grün. Abweichung der Doku im Backoff: P4v4-N3. |
| V3-N3 | Prüfung schwebender Leisten übersieht `scale_with_dpi = false` und Overrides | **weitgehend behoben** (Rest P4v4-N2) | `crates/config/src/validate.rs:483-530` (`floating_bar`, `floating_bar_gap`, Overrides auf `[bar]` angewandt, Warnung bei Offset < 2 × Band ohne Skalierung). Projekt-Tests `floating_bar_overrides_are_checked`, `floating_bar_with_unscaled_offsets`; meine beiden Tests aus Versuch 3 (`floating_bar_check_ignores_unscaled_offsets`, `floating_bar_check_ignores_overrides`) jetzt grün. `docs/configuration.md:365-369` korrigiert. |
| V3-N4 | `bar.md`: Leiste laufe mit erhöhtem Daemon erhöht | **behoben** | `docs/bar.md:867-870`. Mein Test `bar_md_does_not_say_the_bar_runs_elevated_with_the_daemon` grün. |
| V3-N5 | komorebi-bar: schwebende untere Leisten auf 1080p werden obere (Migration) | **behoben für die gemeldeten Fälle** (Rest P4v4-N4) | `crates/config/src/migrate/bar.rs:288-294` (nur ein Start *genau* auf einer gängigen Höhe zählt als Oberkante). Projekt-Test `floating_bottom_bars_stay_at_the_bottom`, mein `floating_bottom_bar_on_a_1080p_monitor_stays_at_the_bottom` grün; `bars_of_other_monitors_are_recognised` grün. |
| V3-N6 | yasb-AppBar: komorebi-Offset gekürzt (Migration) | **bewusst offen** | Mein Test `yasb_app_bar_keeps_the_komorebi_offset` weiter rot, wie angekündigt. |
| V2-N2 (Rest) | Überlappung < 0,5 DIP bei `widget_spacing < 0.5` | **offen** (nicht Gegenstand von `199d498`) | `sections_never_overlap_with_a_tiny_spacing` und `left_and_right_pills_that_fill_the_bar` weiter rot. |

## Ausgeführte Prüfungen
- **Stand:** Worktree per `git reset --hard dev` auf `d247904`; Windows 11, `cargo +1.97.0`.
- **clippy:** `cargo +1.97.0 clippy -p tessera-config -p tessera-ipc -p tessera-cli -p tessera-bar --all-targets --locked -- -D warnings` → sauber (nativ unter Windows, damit auch die Windows-Module der Leiste).
- **Tests:** `cargo +1.97.0 test -p tessera-config -p tessera-ipc -p tessera-cli -p tessera-bar --locked` → 600 bestanden, 0 fehlgeschlagen; darunter die 145 Unit-Tests der Leiste mit `platform::poller::tests::read_back_waits_for_newer_levels` (läuft nur unter Windows).
- **Meine Tests aus Versuch 3** (`review-tests/phase-4-attempt-3.rs`, vorübergehend als `review_p4v3_old.rs` in beiden Crates):
  - config-Teil: 8 grün, 1 rot (V3-N6, bewusst offen);
  - bar-Teil: 6 grün, 4 rot: zwei zu V2-N2 (Rest, nicht Gegenstand) und die zwei Modelltests, die die alte Schleife bzw. das alte `wait` nachbilden (nicht mehr aussagekräftig, ersetzt durch Tests gegen den echten Code).
- **Neue Tests** (`review-tests/phase-4-attempt-4.rs`):
  - `config_part`: grün `unscaled_offsets_and_overrides_are_checked`, `floating_bottom_bars_of_attempt_3_stay_at_the_bottom`; rot `one_monitor_with_an_offset_hides_the_others` (P4v4-N2), `floating_bottom_bar_starting_at_a_common_height_stays_at_the_bottom` (P4v4-N4);
  - `bar_part`: grün `a_refresh_shortly_after_a_forecast_keeps_the_regular_request`; rot `a_refresh_during_a_long_backoff_keeps_the_next_retry` (P4v4-N3: 240 s statt 420 s);
  - `poller_part` (als Modul in der Crate, ruft das private `poll`): rot `a_level_requested_during_the_read_back_is_not_undone` (P4v4-N1).
- **Code gelesen:** der vollständige Diff von `199d498` (bar, config, Doku), dazu `Scheduler::refresh`/`due` und `coalesce_levels` (`schedule.rs`), `FetchPolicy::wait`/`failed`, `BarOverride::apply`.
- **Aufräumen:** Alle vorübergehenden Dateien sind aus den Crates entfernt, `poller.rs` ist unverändert.

## Stärken
- **Testbarkeit an der richtigen Stelle hergestellt:** Die Schleife, in der V3-N1 lag, ist jetzt eine Funktion mit Probe und `post`-Closure; der Projekt-Test bildet den Ablauf aus Versuch 3 genau nach.
- **V3-N2 ohne Nebenwirkung auf den Backoff:** `deferred` baut auf `wait` auf; nach einem Fehlschlag bleibt alles wie zuvor.
- **Prüfung schwebender Leisten deutlich vollständiger:** effektive Leiste pro Override, gleiche Meldungen werden nicht doppelt ausgegeben, die Meldung zu physischen Pixeln nennt die Folgen bei 150 % und 200 %.
- **Doku konsistent:** Die Abschnitte zu Erhöhung und Offset-Einheiten widersprechen sich nicht mehr.

## Gefundene Probleme

### Kritisch
Keine.

### Hoch
Keine.

### Mittel
Keine.

### Niedrig

**P4v4-N1 – Helligkeit: Ein Wert, der während des Rücklesens kommt, wird weiter vom älteren Messwert überholt (Rest von V3-N1)** — BESTÄTIGT (Test gegen `poll`)
- Fundstelle: `crates/bar/src/platform/poller.rs:126-136`. Die Prüfung `rx.is_empty()` läuft *vor* `probe.read`; was während der WMI-Abfrage eintrifft, sieht sie nicht. Danach wird der gelesene, ältere Wert gemeldet.
- Test: `a_level_requested_during_the_read_back_is_not_undone` (gemeldet `[50, 55, 60]`; die 55 kommt, nachdem 60 angefordert und angezeigt ist).
- Folge wie in Versuch 3, nur seltener: Widget und offener Slider springen kurz zurück; eine Raste in diesem Moment rechnet vom zurückgesprungenen Wert (`app.rs`, `step_level`). Das Zeitfenster ist jetzt die Dauer einer Leseabfrage statt Setzen plus Lesen.
- Fix: Nach `probe.read` erneut `rx.is_empty()` prüfen und einen Rücklesewert verwerfen, wenn inzwischen ein `SetLevel` wartet; oder (vollständig) Sequenznummern: Die UI ignoriert Messwerte, die älter als ihre letzte Anforderung sind.

**P4v4-N2 – `tesserac check`: Ein einziger Monitor mit genug Offset unterdrückt die Warnung für alle anderen (Rest von V3-N3)** — BESTÄTIGT
- Fundstelle: `crates/config/src/validate.rs:510-514`. `largest` ist das Maximum über alle `[[monitors]]`-Einträge; Overrides werden ebenfalls nur gegen dieses Maximum geprüft, nicht gegen die Monitore, für die sie gelten.
- Test: `one_monitor_with_an_offset_hides_the_others`. `[[monitors]]` 1 mit `top = 40`, `[[monitors]]` 2 mit `top = 0`, schwebende 32-px-Leiste auf allen Monitoren: keine Warnung, obwohl die Leiste auf Monitor 2 die oberen 32 px jedes gekachelten Fensters verdeckt.
- Versuch 3 hatte diesen Teil genannt („Ein einziger Monitor mit ausreichendem Offset unterdrückt die Warnung für alle anderen“) und als Fix „pro Monitor, soweit ohne Hardware auflösbar“ vorgeschlagen.
- Nebenbei: Mit `scale_with_dpi = false` verlangt die Prüfung pauschal den doppelten Offset, also auch auf Monitoren mit 100 % (jede komorebi-Migration). Als Hinweis vertretbar, die Meldung sagt „on a monitor scaled to 150 %“.
- Fix: Für jeden `[[monitors]]`-Eintrag einzeln prüfen (globaler Offset plus eigener), und Monitore ohne Eintrag gegen den globalen Offset; Overrides mit Index gegen den passenden Eintrag.

**P4v4-N3 – `docs/bar.md`: „leaves the next regular request where it was“ gilt im Backoff nicht** — BESTÄTIGT
- Fundstellen: `docs/bar.md:396-400`; `crates/bar/src/weather.rs:55` (`wait` begrenzt den Backoff auf `MIN_REFETCH`) und `:67-73` (`deferred` gibt im Fehlerfall `wait` zurück).
- Test: `a_refresh_during_a_long_backoff_keeps_the_next_retry`. Nach dem dritten Fehlschlag (Backoff 8 min) holt ein Refresh eine Minute später die nächste Anfrage von 8 auf 5 min nach dem Fehlschlag vor (`Some(240 s)` statt `Some(420 s)`).
- Das ist die bewusste Regel aus V2-N4 („höchstens fünf Minuten nach dem Fehlschlag“) und kostet bei einem Ausfall höchstens eine frühere Anfrage. Nur der neue Satz verallgemeinert.
- Fix: Den Satz auf den Fall nach einer erfolgreichen Vorhersage einschränken, oder im Fehlerfall `max(wait, Rest des Backoffs)` zurückgeben, wenn der Refresh nicht selbst anfragen darf.

**P4v4-N4 – komorebi-bar: Eine schwebende untere Leiste, die genau auf einer gängigen Monitorhöhe beginnt, wird zur oberen (Rest von V3-N5; Migration, nachrangig)** — BESTÄTIGT
- Fundstelle: `crates/config/src/migrate/bar.rs:292-293`. Ein Start genau auf einer Höhe aus `COMMON_HEIGHTS` gilt als Oberkante eines tieferen Monitors, sobald die Leiste nicht bündig am unteren Rand endet.
- Test: `floating_bottom_bar_starting_at_a_common_height_stays_at_the_bottom`, z. B. eine 24-px-Leiste 6 px über dem unteren Rand eines 1080p-Monitors (`y = 1050`), eine 40-px-Leiste 16 px darüber (`y = 1024`).
- Der Bericht nennt die Annahme; die Leiste steht aber am falschen Rand. Selten, weil Höhe plus Abstand genau die Differenz zu einer gängigen Höhe treffen müssen.
- Fix: Eine Leiste, die innerhalb von `EDGE_GAP` vor einer gängigen Unterkante *endet*, der Unterkante zuordnen, auch wenn ihr Start einer gängigen Höhe entspricht; die Oberkante nur nehmen, wenn keine Unterkante in Reichweite ist.

## Was nur unter echtem Windows prüfbar ist
- Helligkeits-Slider an einem Laptop (WMI-Dauer von Setzen und Lesen bestimmt das Fenster von P4v4-N1).
- Tray-Knopf unter Windows 11 25H2 (Automation-ID), Start der Leiste in gesperrter Sitzung, Accent-Policy mit DirectComposition, `SC_MONITORPOWER` bei Modern Standby.
- Ressourcenziele (0,5 % CPU, 40 MB) mit `--stats`.
- Der Hot-Reload der Leiste mit einer zur Laufzeit verteilten Policy (Phase 2, V4-N4).

## Begründung der Note
Alle fünf bearbeiteten Befunde sind an der Ursache angegangen, zwei vollständig, drei mit kleinen,
klar umrissenen Resten. Die strukturelle Kritik aus Versuch 3 (Poller-Schleife nicht testbar) ist
behoben. Neu sind nur niedrige Befunde, die alle Reste der bearbeiteten sind; einer betrifft die
nachrangige Migration, einer nur die Doku.

Rechnerisch **8.755 ≈ 8.8**. Höher nicht, weil P4v4-N2 einen in Versuch 3 ausdrücklich genannten
Teil offen lässt, der Rest von V2-N2 bleibt und der Windows-Code weiterhin nicht ausgeführt ist.
**BESTANDEN.**

# Review Phase 5 – Animierte Wallpaper und RGB (Versuch 8, Nachprüfung)
**Note: 9.1 / 10** — BESTANDEN (Schwelle 8.5)

## Zusammenfassung

Nachgeprüft werden die Korrekturen der zwei niedrigen Befunde aus Versuch 7 und ihre
Wechselwirkungen. Kriterien, Gewichte und Strenge sind dieselben wie in Versuch 3 bis 7. Geprüfter
Stand ist `dev` auf `9ae6702`, darin:

- `7fade73`: Fusion 2 (P5v7-N1), Test-Hygiene (P5v7-N2), dazu die Phase-12-Teile (gemeinsames
  Modul `tessera_config::openrgb`, Warnung für alte „… #2“-Geräte; die prüft
  `phase-12-attempt-4.md`);
- `6b8a6f2`: Zeichensalat in `review_p5a6.rs`.

Am Produktcode habe ich nichts geändert. Meine Tests liegen in `review-tests/phase-5-attempt-8.rs`
(crate-intern, simulierter HID-Bus).

**Ergebnis:** Beide Befunde sind behoben. Die Korrektur von P5v7-N1 ist klein, richtig und
deckt auch den Fall ab, den der Umsetzer nicht getestet hat (das Apply schlägt fehl). Ich habe
keinen neuen Befund gefunden, nur zwei Hinweise ohne Abzug.

**Was gut gelungen ist:**

- **P5v7-N1, beide Ursachen behoben** (`crates/rgb/src/fusion2.rs`):
  - `write_fixed` setzt `fixed_touched` erst nach einem erfolgreichen Farb-Report (`:903-907`).
    Eine Zone, deren Effektregister der Host nie beschrieb, wird damit nie zurückgegeben und nie
    geschaltet.
  - `restore` (`:938-968`) sendet jedes Schwarz und das Apply bei einem Fehler genau einmal
    erneut. Das Apply enthält nur die Zonen, deren Schwarz angenommen wurde (`dark`); ohne solche
    Zonen gibt es kein Apply.
  - Es gehen weiter nur die Lichtbefehle `20`–`27` und `28` raus. Kein neues Kommando, kein
    Risiko für das Mainboard des Auftraggebers.
- **Die übernommenen Tests haben Zähne.** Aus meinem roten `bug_…`-Test ist ein Test des
  richtigen Verhaltens geworden. Aus den `obs_…`-Tests wurden Tests, die jetzt „alles dunkel“
  bzw. „LED1 bleibt rot, Apply ohne LED1, Maske `0b1_1010`“ fordern. Der Zufallstest mit 120
  Seeds fordert jetzt null Verletzungen.
- **P5v7-N2 ist erledigt:** Zeichensalat repariert (`6b8a6f2`, kein `â€` mehr im Repository),
  `review_p5a6.rs` und `review_p12a2.rs` warten mit `WAIT`, der Backoff-Test von P5v6-N1 nutzt
  2 s Obergrenze und 500 ms Schranke (Faktor 4 Abstand zu beiden Seiten statt 2).

## Bewertung nach Kriterien

| Kriterium | Gewicht | Teilnote | Begründung |
|---|---|---|---|
| Korrektheit & Robustheit | 35 % | 9.2 | **Behoben:** P5v7-N1. Die Rückgabe schaltet nur noch Zonen, die Schwarz angenommen haben, und wiederholt jeden fehlgeschlagenen Report einmal. **Selbst geprüft** (simulierter X570 AORUS ELITE): <ul><li>Apply schlägt einmal fehl → erneut gesendet, alle vier festen Zonen dunkel.</li><li>Schwarz von LED2 und Apply schlagen je einmal fehl → alle dunkel.</li><li>Farb-Report von LED2 schlägt mitten im Frame fehl → nächstes Update, Rückgabe sauber, keine Verletzung.</li><li>24 Belastungsläufe (3 × 8 parallel) des Zufallstests und der Rückgabetests: alle grün.</li></ul> **Hinweis ohne Abzug:** Die Wiederholung folgt ohne Pause; ein Controller, der wegen Überlast ablehnt, lehnt vielleicht auch die sofortige Wiederholung ab. |
| Feature-Vollständigkeit | 20 % | 9.0 | Unverändert. Begrenzt wie bisher: Lamp Array und Beat werden nicht abgeschaltet (Prüfliste). |
| Testqualität & Abdeckung | 15 % | 9.1 | **Gut:** <ul><li>Meine Tests aus Versuch 7 sind übernommen und auf das neue Verhalten umgestellt, mit Begründung im Kopf der Datei.</li><li>Neu ist ein Test für „Schwarz zweimal abgelehnt“ mit genauer Prüfung der gesendeten Kommandos.</li><li>Hygiene erledigt (`WAIT`, Schranke mit Abstand, Kodierung).</li></ul> **Lücke:** Der Fall „Apply schlägt fehl“ ist nur in meinem Review-Test geprüft. |
| Performance / geringe Last | 10 % | 9.0 | Unverändert. Die Wiederholung kostet nur im Fehlerfall einen Report mehr. |
| Codequalität | 10 % | 9.1 | <ul><li>`restore` ist kürzer und klarer als vorher.</li><li>Der Kommentar erklärt, warum nur angenommene Zonen geschaltet werden.</li><li>`or_else` für die eine Wiederholung ist knapp und lesbar.</li></ul> |
| Dokumentation | 10 % | 9.1 | <ul><li>`rgb.md:941-945` beschreibt die Wiederholung und den Rest (eine zweimal abgelehnte Zone behält die letzte Farbe, im Debug-Log genannt).</li><li>CHANGELOG nennt die Korrektur.</li><li>Nicht erwähnt: Ein zweimal abgelehntes *Apply* lässt alle Zonen in der letzten Farbe. Das ist dieselbe Art Rest, ohne Abzug.</li></ul> |

**Rechnung:**
0.35 × 9.2 + 0.20 × 9.0 + 0.15 × 9.1 + 0.10 × 9.0 + 0.10 × 9.1 + 0.10 × 9.1
= 3.220 + 1.800 + 1.365 + 0.900 + 0.910 + 0.910 = **9.105 ≈ 9.1**

## Status der früheren Befunde

| Befund | Status | Beleg |
|---|---|---|
| **P5v7-N1** Rückgabe schickt Apply für Zonen, deren Schwarz fehlschlug | **BEHOBEN** | <ul><li>`fusion2.rs:903-907` (berührt erst nach dem Senden), `:938-968` (`dark`, eine Wiederholung).</li><li>Übernommene Tests `crates/rgb/src/tests/review_p5a7.rs`: `p5v7_n1_the_hand_back_applies_no_zone_whose_black_was_refused`, `…_one_failed_black_report_at_shutdown_is_sent_again`, `…_a_zone_whose_black_fails_twice_is_not_applied`, `…_random_sessions_never_apply_a_zone_without_a_colour` (ignoriert, 120 Seeds, grün).</li><li>Meine Tests `ok_p5a8_*` (grün), `obs_p5a8_an_apply_refused_twice_keeps_the_last_colours` (grün).</li></ul> |
| **P5v7-N2** Hygiene der übernommenen Tests | **BEHOBEN** | `6b8a6f2`; `review_p5a6.rs:36`, `review_p12a2.rs:23` (`WAIT`); `review_p5a6.rs:863-897` (2 s / 500 ms). |
| **P5v4-N3** Unbekannte Geräte-IDs an `0c04` | **OFFEN**, nicht berührt | Für den Auftraggeber belanglos (kein CoolIT-Kühler). |

## Gefundene Probleme

### Kritisch
Keine gefunden.

### Hoch
Keine gefunden.

### Mittel
Keine gefunden.

### Niedrig
Keine neuen.

**Hinweise ohne Abzug:**
- **Sofortige Wiederholung** (`fusion2.rs:943`, `:950`): ohne Abstand zum fehlgeschlagenen Report.
  Im Normalbetrieb wartet `show_now` dagegen `MIN_INTERVAL`. Ob der ITE-Controller eine
  sofortige Wiederholung annimmt, zeigt erst die Hardware.
- **Apply zweimal abgelehnt:** Alle Zonen behalten Tesseras letzte Farbe; die Register stehen auf
  Schwarz, die nächste Sitzung schreibt ohnehin neu. Die Doku nennt nur das zweimal abgelehnte
  Schwarz. Ein Halbsatz in `rgb.md` würde genügen.

## Ausgeführte Prüfungen

- **Arbeitskopie:** eigener Worktree, `git reset --hard dev` auf `9ae6702`. Am Ende `cargo clean`.
- **Formatierung:** `cargo +1.97.0 fmt --all -- --check` sauber.
- **Clippy:** `cargo +1.97.0 clippy -p tessera-fx -p tessera-rgb -p tessera-config -p tessera-settings
  --all-targets --locked -- -D warnings` sauber, auch mit eingehängten Review-Tests.
- **Tests** (1.97.0, Debug), alle grün: `tessera-rgb` 222 bestanden, 3 ignoriert;
  `tessera-config` 258 plus Integrationstests; `tessera-settings` 201 mit den drei üblichen
  `--skip`, dazu alle Integrationstests.
- **Ignorierte Tests:** `p5v7_n1_random_sessions_never_apply_a_zone_without_a_colour` grün. Die zwei
  Nanoleaf-Reconnect-Tests (`review_p5v2`) schlagen unter Windows wie bekannt fehl (Auslöser ist
  Linux-Verhalten, siehe README).
- **Belastung:** `review_p5a5::ok_fusion2_sends_only_lighting_commands_in_random_sessions` mit drei
  Rückgabetests 24-mal, 3 Runden × 8 parallel: alle grün.
- **Eigene Tests** (`review-tests/phase-5-attempt-8.rs`, vorübergehend als
  `crates/rgb/src/tests/review_p5a8.rs`): 4 von 4 grün, danach entfernt.
- **Code-Lektüre:** Diff von `7fade73` (rgb-Teile), `6b8a6f2`, `fusion2::Session` im Kontext
  (`write`, `write_fixed`, `show_now`, `restore`).
- **Am echten Rechner:** nichts. Keine Geräte geöffnet, keine Tessera-Prozesse oder Pipes
  berührt, keine Registry, kein Browser.

## Was nur an echter Hardware prüfbar bleibt

Vorher SignalRGB beenden. Am X570 AORUS ELITE (ITE `048d:8297`):

- Werden LED1, LED2, LED4 und LED5 beim Beenden dunkel? Bleibt bei einem Ausfall höchstens die
  betroffene Zone in der letzten Farbe?
- Nimmt der Controller eine sofortige Wiederholung an?
- Weiter offen aus Versuch 6 und 7: Flackern alle 2 s, Verhalten nach dem Standby, OpenRGB neben
  den nativen Geräten (`location`-Format, Namen der HID-Strings).

## Begründung der Note

- **Stark:** Beide Befunde sind behoben, die Korrektur ist minimal und bleibt bei reinen
  Lichtbefehlen. Die übernommenen Tests sind strenger als vorher. Auch die ungetesteten
  Fehlerpfade (Apply abgelehnt) verhalten sich richtig.
- **Warum nicht höher:** Die Hardware-Prüfung steht weiter aus; die Feature-Grenzen bleiben.
- **Ergebnis:** 9.1, **BESTANDEN**.

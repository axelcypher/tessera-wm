# Review Phase 17 – Stream-Deck-Plugin (Versuch 2)
**Note: 8.91 / 10** — BESTANDEN (Schwelle 8.5)

Reviewer: unabhängiger Review-Agent (Reasoning high). Geprüft wird der Stand `aaa3918` auf
`claude/project-thread-y9hykk` gegen die Basis `origin/dev` = `5bcf843`. Schwerpunkt ist die
Behebung `git diff 2822312 aaa3918`, bewertet wird der Gesamtstand `git diff 5bcf843 aaa3918`.

## Zusammenfassung
Commit 2 behebt beide mittleren Befunde aus Versuch 1 wirksam. Er behebt außerdem alle vier
niedrigen Befunde.

- **P17-M1:** Texte werden vor dem Einpassen auf 160 Zeichen gekürzt (`clip`/`clipped` in
  `key.rs`). Das gilt für Namen, Werte, Tags und Meldungen. Ein Bild kostet damit unabhängig von
  der Antwort eines Systems nur noch Millisekunden. Eigener Test: Texte mit 1 Mio. breiten und
  mehrbytigen Zeichen an allen Stellen, beide Spalten, Liste und Meldung, zusammen unter 2 s im
  Debug-Build.
- **P17-M2:** `TileThread` lässt Abfragen außerhalb des Plans zehn Minuten *ruhen*, statt sie zu
  entfernen. Fälligkeit, `failing_since` und laufende Abfrage bleiben erhalten. Das Plugin
  behält das letzte Ergebnis jeder Kachel der Konfiguration. Seitenwechsel lösen keine zweite und
  keine vorzeitige Abfrage mehr aus (eigener Test: 50 Wechsel, eine Abfrage).
- **P17-N3:** `run.rs` liest jetzt blockierend in einem eigenen Thread. Die Schleife wartet mit
  `select!` auf Bytes, Ergebnisse und den nächsten Termin. Das ist sauber gelöst: `Pipe` liefert
  `WouldBlock`, solange keine Bytes da sind, und das Ende, sobald der Leser fertig ist. Der
  Handshake läuft über `HandshakeError::Interrupted` mit Frist. Einen Hänger oder Deadlock habe
  ich nicht gefunden. Auch Busy-Waiting nach dem Verbindungsende tritt nicht auf: Nach `None` ist
  `ended` gesetzt, und der nächste `read` endet mit `ResetWithoutClosingHandshake` oder
  `ConnectionClosed`.

Eigene Tests bestätigen die neue Leseschleife. Sie verarbeitet Frames, die Byte für Byte
ankommen, und mehrere Frames samt Ping in einem Segment. Eine Nachricht von 1 MiB stört sie
nicht. Ein Verbindungsabbruch im Handshake beendet sie sofort mit Fehler, ein Close-Handshake
sauber mit `Ok(())`.

Neu gefunden wurden drei niedrige Befunde:
- Die erste Antwort einer Kachel geht verloren, wenn sie eintrifft, während die Taste verdeckt
  ist (P17v2-N1).
- Die Zusage „nach zehn Minuten vergessen“ stimmt nicht ganz (P17v2-N2).
- Ein Punkt der Prüfliste in `HANDOFF.md` beschreibt ein Verhalten, das die Einstellungsseite
  nicht hat (P17v2-N3).

Keiner davon verhindert das Bestehen.

## Bewertung

| Kriterium | Gewicht | Note | Begründung |
|---|---:|---:|---|
| Korrektheit & Robustheit | 35 % | 8.8 | M1, M2, N2 und N3 sind behoben und durch Tests belegt. Die neue Leseschleife ist robust: Teil-Frames, gebündelte Frames, große Nachrichten, Abbruch im Handshake und Close-Handshake funktionieren (eigene Tests). Kein Wettlauf in `TileThread`, denn laufende Abfragen werden nie vergessen. Abzüge: Die erste Antwort, die bei verdeckter Taste eintrifft, verwirft das Plugin, und die Taste zeigt danach bis zum nächsten Termin „…“ (P17v2-N1). Eine Abfrage, die länger als `REST` ruht, kann mit altem `failing_since` zurückkehren (P17v2-N2). |
| Feature-Vollständigkeit | 20 % | 9.2 | Der Auftrag ist vollständig umgesetzt. Neu: Ladezustand und „Das Plugin antwortet nicht“ mit Log-Pfad auf der Einstellungsseite, einheitliche Bezeichnung „Eigener Link/Own link“, Lizenzdateien im Paket. |
| Testqualität & Abdeckung | 15 % | 8.8 | Die Review-Tests sind als `tests/behaviour.rs` übernommen (17 Tests). Dazu kommen drei Unit-Tests für das Ruhen in `source.rs`, Tests für Kürzen und Nichtzeichen und ein DOM-freier Test der Einstellungsseite mit sieben Fällen (`pi_page.test.js`). Es fehlen der Fall „erste Antwort bei verdeckter Taste“ und ein Test für die Rückkehr nach Ablauf von `REST`. `pi_page.rs` besteht stillschweigend, wenn node fehlt. |
| Performance / geringe Last | 10 % | 9.0 | Kein quadratisches Einpassen mehr, Bilder kosten begrenzt wenig. Das Plugin schläft ohne Ereignisse, statt 20-mal pro Sekunde aufzuwachen. Seitenwechsel lösen keine Abfragen mehr aus. Ruhende Einträge und behaltene Ergebnisse sind durch die Kacheln der Konfiguration begrenzt. Bilder werden bei jedem Tick neu gebaut und erst dann verglichen, das ist jetzt aber billig. |
| Codequalität | 10 % | 9.0 | `Pipe` und `spawn_reader` sind klar geschnitten und gut kommentiert. `Planned::ready` bündelt die Bedingung. Kein `unwrap`/`expect` außerhalb von Tests, fmt und clippy sind sauber. Kleinigkeit: `set_plan` hebt das Ruhen auf, bevor `forget_rested` läuft (siehe P17v2-N2). |
| Dokumentation | 10 % | 8.7 | Alle Punkte von P17-N4 sind erledigt: `releasing.md`, `installation.md` (vier Dateien, Signatur nur der exe), `SECURITY.md`, „Own link“, Log-Aussagen (Fehler bei Änderungen jetzt auch per `tracing`). Neu stimmen nicht: „forgotten after ten minutes“ in `docs/streamdeck.md` (P17v2-N2) und der Prüfpunkt „Plugin beenden, Seite sagt antwortet nicht“ in `HANDOFF.md` (P17v2-N3). |

**Rechnung:** 0.35·8.8 + 0.20·9.2 + 0.15·8.8 + 0.10·9.0 + 0.10·9.0 + 0.10·8.7
= 3.08 + 1.84 + 1.32 + 0.90 + 0.90 + 0.87 = **8.91**

## Status früherer Befunde

| ID | Status | Beleg |
|---|---|---|
| P17-M1 (Mittel) | **behoben** | `crates/streamdeck/src/key.rs:73-77` (`MAX_TEXT = 160`, Zeile 77), `:83` und `:133` kürzen vor dem Einpassen, `clip`/`clipped` in `:166-193`. Tests: `long_texts_are_clipped_before_they_are_fitted` (Unit), `long_remote_values_are_drawn_quickly` (`behaviour.rs`), eigener Test `long_texts_everywhere_are_drawn_quickly`. |
| P17-M2 (Mittel) | **behoben** (Restfall siehe P17v2-N1) | `crates/homelab/src/source.rs:64-81` und `:146-164`: Abfragen ruhen nur, Fälligkeit, `failing_since` und laufende Abfrage bleiben, `Refresh` und die Weckzeit übergehen ruhende Einträge. `plugin.rs:158` und `:182-183` behalten Ergebnisse aller Kacheln der Konfiguration. Tests: `a_query_that_comes_back_goes_on_where_it_was`, `failing_since_survives_a_rest`, `a_query_is_forgotten_after_its_rest`, `a_key_that_comes_back_shows_the_last_result`, die drei übernommenen Tests in `behaviour.rs`, eigener Test `rapid_page_changes_ask_once`. Die Doku-Aussage „never two requests of the same tile at the same time“ stimmt jetzt. |
| P17-N1 (Niedrig) | **behoben** | `pi.js:46-53`, `:71-77`, `:158-169`: Ladezustand, nach 4 s Fehlerhinweis mit Log-Pfad, Nachfrage alle 2 s, „(nicht in tessera.toml)“ und der Hinweis „keine Kacheln“ erst nach der Antwort. `docs/streamdeck.md:137-139`. Getestet in `tests/pi/pi_page.test.js`. |
| P17-N2 (Niedrig) | **behoben** | `key.rs:433-434`. Eigener Test `no_character_that_xml_forbids_reaches_the_svg` prüft alle C0/C1-Zeichen, U+FFFE und U+FFFF gegen die `Char`-Produktion von XML 1.0. |
| P17-N3 (Niedrig) | **behoben** | `run.rs:55-100` (`Pipe`), `:218-240` (Lese-Thread ohne Timeout), `:154-163` (`select!` mit Termin), `:186-215` (Handshake mit Frist). Eigene Tests zu Teil-Frames, gebündelten Frames, 1 MiB, Abbruch im Handshake und Close. |
| P17-N4 (Niedrig) | **behoben** | `docs/releasing.md:63-64`, `:123-128`, `:144-146`, `:202-203`; `docs/installation.md:27-36`, `:99`; `SECURITY.md:40-43`; `docs/streamdeck.md:27-28`, `:41`; das Paket enthält LICENSE und THIRD-PARTY-NOTICES.html (`package.yml:174`, erzeugt in `:141`). Die Prüfsummen in `package.yml:215-217` umfassen alle Dateien in `dist`. Konfigurationsfehler gehen bei Änderungen jetzt auch ins eigene Log (`run.rs:171-173`). |

## Geprüft
- `git diff 2822312 aaa3918` (18 Dateien) vollständig gelesen. Aus dem Gesamtdiff neu gelesen,
  soweit für die Behebung nötig: `run.rs`, `plugin.rs`, `key.rs`, `pi.js`, `pi/index.html`,
  `homelab/src/source.rs`, `tests/behaviour.rs`, `tests/pi_page.rs`,
  `tests/pi/pi_page.test.js`, `docs/streamdeck.md`, `docs/installation.md`,
  `docs/releasing.md`, `SECURITY.md`, `HANDOFF.md`, `package.yml`/`release.yml`
  (Paket, Prüfsummen, Attestierung). Wegen der geänderten Semantik von `TileThread` zusätzlich
  der zweite Nutzer `crates/fx/src/win/mod.rs:106-215` und `render.rs:1429-1441`. Dort fügt die
  späte Antwort einer ruhenden Abfrage nur einen Eintrag in `tiles.results` ein. Das ist
  unschädlich und war vorher ebenso unbereinigt.
- `cargo fmt --all -- --check`: sauber.
- `cargo clippy -j 4 -p tessera-streamdeck -p tessera-homelab -p tessera-config -p tessera-common --all-targets --no-deps -- -D warnings`:
  sauber, auf Linux und mit `--target x86_64-pc-windows-gnu`. Vorher habe ich die Crate-Wurzeln
  per `touch` angestoßen, damit wirklich neu geprüft wird. Einzige Ausgabe ist die bekannte
  windres-Warnung.
- `cargo test -p tessera-streamdeck -p tessera-homelab -p tessera-config`: alles grün.
  - streamdeck: 29 Unit-Tests, `behaviour` 17, `manifest` 3, `pi_page` 1 (node 22 vorhanden,
    sieben JS-Fälle ausgeführt).
  - homelab: 62 Tests.
  - config: 326 Unit-Tests und alle Integrationssuites, 3 ignoriert wie bisher.
- `node --check crates/streamdeck/plugin/pi/pi.js`: in Ordnung.
- **Eigene Tests:** `review-tests/phase-17-attempt-2/`
  - `review_p17a2.rs`, sieben Integrationstests von `tessera-streamdeck`. Ausführen:
    `cp review-tests/phase-17-attempt-2/review_p17a2.rs crates/streamdeck/tests/ && cargo test -p tessera-streamdeck --test review_p17a2 -- --test-threads 1`,
    danach die Kopie löschen. Ergebnis: 6 grün, 1 `p17v2_bug_*` schlägt absichtlich fehl
    (P17v2-N1).
  - `pi_review.test.js`. Ausführen: `node review-tests/phase-17-attempt-2/pi_review.test.js`.
    Der eine `p17v2_bug_*`-Fall schlägt absichtlich fehl (P17v2-N3).

  Bestätigt wurden:
  - Lange, breite und mehrbytige Texte an allen Stellen werden schnell gezeichnet, und das Bild
    bleibt klein.
  - Kein von XML 1.0 verbotenes Zeichen erreicht das SVG.
  - 50 schnelle Seitenwechsel lösen genau eine Abfrage und ein Ergebnis aus.
  - Die Leseschleife setzt Frames, die Byte für Byte ankommen, korrekt zusammen. Zwei Frames
    und ein Ping in einem Segment werden alle verarbeitet, der Ping beantwortet.
  - Ein Close-Handshake beendet das Plugin mit `Ok(())`.
  - Ein Verbindungsabbruch im Handshake beendet das Plugin sofort, nicht erst nach 5 s, mit
    einem Handshake-Fehler.
  - Eine Nachricht von 1 MiB läuft durch, danach wird ein Ping beantwortet.

## Neue Befunde

### P17v2-N1 (Niedrig) – Die erste Antwort einer Kachel geht verloren, wenn sie bei verdeckter Taste eintrifft
`crates/streamdeck/src/plugin.rs:158`: `post` verwirft ein Ergebnis, wenn die Abfrage weder im
Plan steht noch schon ein Ergebnis hat. Die Quelle behandelt dieselbe Antwort dagegen als
erledigte Abfrage: `source.rs:213-214` setzt `due` auf `jetzt + refresh`. Der Ablauf:
1. Eine Taste erscheint, die erste Abfrage startet.
2. Der Nutzer öffnet einen Ordner, während die Abfrage läuft.
3. Die Antwort kommt an und wird verworfen.
4. Der Nutzer kehrt zurück. Die Taste zeigt „…“, und die Quelle fragt erst zum nächsten Termin
   (Standard 15 s, einstellbar bis 3600 s).

Bei einem ausgefallenen System dauert die erste Abfrage bis zum WinHTTP-Timeout. Dann bleibt
die Taste nach der Rückkehr für `refresh` plus einen weiteren Timeout bei „…“, statt den Fehler
zu zeigen. Das widerspricht `docs/streamdeck.md:92-93` („the key shows the last answer at
once“) und dem Doc-Kommentar in `plugin.rs:420-421`. Betroffen ist nur die *erste* Antwort nach
dem Start oder nach einer Änderung der Konfiguration, deshalb Niedrig.

Test: `p17v2_bug_a_first_answer_that_arrives_while_the_key_is_hidden_is_lost`.

Vorschlag: In `post` jedes Ergebnis einer Abfrage behalten, die zu einer Kachel der
Konfiguration gehört, also dieselbe Bedingung wie in `set_tiles` (`plugin.rs:182-183`).

### P17v2-N2 (Niedrig) – „Nach zehn Minuten vergessen“ gilt nur, wenn zwischendurch etwas passiert
- `crates/homelab/src/source.rs:146-157`: `set_plan` setzt `resting = None` für alle wieder
  geplanten Abfragen, bevor `forget_rested` läuft. Vergessen wird sonst nur nach einem `Done`
  (`:226`). Ein Beispiel: Alle Tasten sind eine Stunde lang verdeckt, etwa durch ein Profil
  ohne Kacheln, und in dieser Zeit läuft nichts. Danach kehrt die Abfrage mit ihrem alten
  Zustand zurück. Ist das System wieder oder noch ausgefallen, zeigt die Taste „seit 1 h“, obwohl
  es zwischendurch erreichbar gewesen sein kann.
- Das Plugin behält das letzte Ergebnis ohne Frist (`plugin.rs:158`, `:182-183`). Eine Taste,
  die nach Stunden wieder sichtbar wird, zeigt das alte Ergebnis ohne Hinweis auf sein Alter. Bei
  einem inzwischen ausgefallenen System bleibt es bis zum WinHTTP-Timeout stehen.
- Beides widerspricht `docs/streamdeck.md:94-95` („A tile that has been out of sight for ten
  minutes is forgotten and asked at once when it comes back“) und `source.rs:14`.

Vorschlag: In `set_plan` zuerst `forget_rested` aufrufen und danach die Abfragen wieder planen.
Im Plugin ein Ergebnis, das älter als `REST` ist, beim Wiedererscheinen nicht zeigen, oder die
Doku an das tatsächliche Verhalten anpassen.

### P17v2-N3 (Niedrig) – Prüfpunkt in HANDOFF.md passt nicht zur Einstellungsseite
`HANDOFF.md:249-251` erwartet: „Plugin im Task-Manager beenden, während die Einstellungsseite
offen ist: Sie sagt nach einigen Sekunden ‚Das Plugin antwortet nicht‘“. Die Seite fragt aber nur
bis zur ersten Antwort nach. Danach stoppt der Timer (`crates/streamdeck/plugin/pi/pi.js:160-163`),
und ein späteres Ende des Plugins bemerkt sie nicht. Der Prüfpunkt schlägt am Gerät also fehl,
obwohl die Seite wie in `docs/streamdeck.md:137-139` beschrieben arbeitet. Diese Doku meint die
Seite, die ohne laufendes Plugin geöffnet wird.

Test: `review-tests/phase-17-attempt-2/pi_review.test.js`
(`p17v2_bug_the_page_says_nothing_when_the_plugin_stops_after_answering`).

Vorschlag: Den Prüfpunkt umformulieren, also das Plugin beenden und *dann* die
Einstellungsseite öffnen.

## Hinweise (nur am Gerät prüfbar, kein Abzug)
- Die Hinweise aus Versuch 1 gelten weiter: Data-URL-Dekodierung (steht jetzt zuerst in der
  Prüfliste), Schriftbreiten von Segoe UI, Installation des Zip-Pakets per Doppelklick und
  doppelte Ziele aus `tessera.json` und `tessera-streamdeck.json` in Castellan.
- `Pipe::drop` beendet den Lese-Thread über `shutdown(Both)`. Unter Linux weckt das ein
  blockiertes `recv` sicher. Unter Windows hängt es davon ab, dass die Gegenseite auf das FIN
  hin schließt. Das Programm endet nach `run` ohnehin, deshalb ist das nur für Tests relevant.
- `tests/pi_page.rs` besteht ohne node stillschweigend. Ob der Runner auf helen node hat, zeigt
  erst die CI. Auf den gehosteten Runnern ist node vorinstalliert.
- `cargo test -p tessera-fx` habe ich nicht ausgeführt. Die fx-Seite der geänderten
  `TileThread`-Semantik ist nur gelesen (siehe „Geprüft“).

## Was für 8.5 fehlt
Keine Punkte offen. Empfohlen: P17v2-N1 (eine Zeile in `Plugin::post`) mit dem Test übernehmen,
dazu die Doku-Korrekturen P17v2-N2 und P17v2-N3.

# Review Phase 17 – Stream-Deck-Plugin (Versuch 1)
**Note: 8.30 / 10** — NICHT BESTANDEN (Schwelle 8.5)

Reviewer: unabhängiger Review-Agent (Reasoning high). Geprüft wird Commit `2822312` auf
`claude/project-thread-y9hykk` gegen die Basis `origin/dev` = `5bcf843`.

## Zusammenfassung
Der Commit bringt die neue Crate `tessera-streamdeck`. Das ist ein eigenes Programm, das die
Stream-Deck-App startet. Es liest die Homelab-Kacheln aus `tessera.toml`, fragt die Systeme mit
der Kachel-Quelle von `tessera-homelab` selbst ab, liest die Zugangsdaten wie Tessera aus der
Anmeldeinformationsverwaltung und zeichnet je Taste eine Kachel als SVG. Dazu kommen eine eigene
App-Liste für Castellan, die Einstellungsseite, das Paket in der CI und die Doku. Der Auftrag des
Nutzers ist vollständig umgesetzt: Das Plugin fragt selbst ab, Tessera muss nicht laufen, es
liest nur, und das Repository enthält keine internen Adressen.

Was gut ist:
- **Klarer Schnitt.** `plugin.rs` ist ein Zustandsautomat ohne I/O: Jede Eingabe liefert
  `Effect`s. `run.rs` ist nur Klebstoff. Das Protokoll in `protocol.rs` folgt SDK 2: `setImage`
  mit `target: 0`, `openUrl`, `showOk`/`showAlert`, `sendToPropertyInspector`, `logMessage`,
  `registerPlugin`. Unbekannte Ereignisse laufen als `Other` durch und sind kein Fehler.
- **Paketformat und Manifest stimmen.** Der Ordner heißt `<UUID>.sdPlugin`, und
  `ZipFile.CreateFromDirectory(…, $true)` legt ihn als oberste Ebene ins Zip, mit `/` als
  Trenner. Das Manifest hat vier Versionsteile, die Action-UUID beginnt mit der Plugin-UUID, und
  die Bilder liegen vor (geprüft durch `tests/manifest.rs`). Signiert wird die exe vor dem Packen,
  die Attestierung umfasst `*.streamDeckPlugin`.
- **Secrets bleiben draußen.** Die Einstellungsseite bekommt nur Kachelnamen, Sprache und den
  Konfigurationsfehler. Die Tasten zeigen höchstens den Namen eines Eintrags. Eigene Links mit
  `user:pw@`, `javascript:` oder `file:` werden abgelehnt. In der Einstellungsseite kommen Namen
  nur über `textContent` und `option.value` an, also ohne XSS. Im SVG wird escaped, und Markup aus
  Namen bricht nicht aus (eigene Tests).
- **Die App-Liste ist sauber.** Sie enthält alle angebotenen Kacheln, auch abgeschaltete. Konflikte,
  `credman:`-Namen und das Update-Token bleiben draußen. Geschrieben wird nur bei geändertem Inhalt
  und nie, solange die Konfiguration fehlerhaft ist (eigener Test mit mtime-Vergleich).
- **Die Schleife ist robust.** Handshake mit Timeout, Pings werden beantwortet, Rauschen
  (Binärdaten, kein JSON, unbekannte Ereignisse) wird übergangen. Bricht die Verbindung ab, endet
  das Plugin. Ohne Taste sendet es nichts. `setImage` geht nur bei geändertem Bild raus.

Durchgefallen ist der Versuch an zwei mittleren Befunden. Beide liegen in Pfaden, die die Tests
der Änderung nicht abdecken. Erstens passt `key.rs` Texte in quadratischer Zeit ein. Das geschieht
auf dem Thread der Schleife und bei jedem Tick neu (P17-M1). Zweitens verwirft ein Seiten- oder
Ordnerwechsel am Stream Deck alles, was zur Kachel bekannt war: Die Taste zeigt wieder „…“, die
Angabe „seit 12 min“ beginnt bei 0, und eine laufende Abfrage bekommt eine zweite parallel dazu.
Die Doku verspricht dagegen ausdrücklich „never two requests of the same tile at the same time“
(P17-M2).

## Bewertung

| Kriterium | Gewicht | Note | Begründung |
|---|---:|---:|---|
| Korrektheit & Robustheit | 35 % | 8.0 | Protokoll, Paket, App-Liste, Fehlerkonfiguration und Verbindungsende korrekt (eigene Tests). Abzüge: Seitenwechsel setzt „seit“ zurück und erzeugt parallele Abfragen (P17-M2); quadratisches Einpassen fremder Texte blockiert die Schleife (P17-M1); U+FFFE/U+FFFF im SVG (P17-N2); Leseschleife mit Timeout (P17-N3). |
| Feature-Vollständigkeit | 20 % | 9.0 | Auftrag vollständig: je Taste eine Kachel, eigene Abfrage, Credential Manager, `tessera.toml`, nur lesend, Paket per Doppelklick, eigene App-Liste. Dazu Spaltenwahl, eigener Link, langer Druck. Die Einstellungsseite nennt ohne Antwort des Plugins eine falsche Ursache (P17-N1). |
| Testqualität & Abdeckung | 15 % | 8.0 | Gute Unit-Tests je Modul, ein echter WebSocket-Ende-zu-Ende-Test, Manifest-Test, Tests für `refresh` und `tile_needed`. Es fehlen Seitenwechsel, lange und feindliche Texte sowie Tests der Einstellungsseite (nur `node --check`). Genau dort liegen die Befunde. |
| Performance / geringe Last | 10 % | 7.5 | Abgefragt wird nur, was sichtbar ist, gesendet nur bei Änderung, ohne Taste nichts. Aber: Bilder werden bei jedem Tick vor dem Vergleich neu gebaut, und das in quadratischer Zeit (P17-M1, 0,66 s je Taste bei 1000 ausgefallenen Endpunkten). Jeder Seitenwechsel löst neue Abfragen aus (P17-M2). Die Schleife wacht 20-mal pro Sekunde auf (P17-N3). |
| Codequalität | 10 % | 9.0 | Saubere Module, aussagekräftige Doc-Kommentare, kein `unwrap`/`expect` außerhalb von Tests, `// SAFETY:` am einzigen `unsafe`. Der Refaktor `uses_of`/`needed_of` in `credentials.rs` ist verhaltensgleich. |
| Dokumentation | 10 % | 8.5 | `docs/streamdeck.md` ist gründlich, dazu README, CHANGELOG, HANDOFF (mit Prüfliste) und `wallpapers.md`. Lücken: `releasing.md`, `installation.md` und `SECURITY.md` kennen das neue Artefakt nicht. Die Einstellung heißt in Doku und Oberfläche verschieden. Zwei Aussagen stimmen nicht: Fehler im Log, keine parallelen Abfragen (P17-N4, P17-M2). |

**Rechnung:** 0.35·8.0 + 0.20·9.0 + 0.15·8.0 + 0.10·7.5 + 0.10·9.0 + 0.10·8.5
= 2.80 + 1.80 + 1.20 + 0.75 + 0.90 + 0.85 = **8.30**

## Status früherer Befunde
Keine (neue Phase).

## Geprüft
- `git diff 5bcf843 2822312` (34 Dateien, +2866/−23). Ganz gelesen: `crates/streamdeck/src/*`,
  `plugin/manifest.json`, `plugin/pi/index.html`, `plugin/pi/pi.js`, `tests/manifest.rs`,
  `docs/streamdeck.md`. In Teilen gelesen, soweit nötig: `homelab/src/source.rs`,
  `config/src/credentials.rs`, `config/src/load.rs` (`load_from_with_fallback`),
  `config/src/widget.rs` (`tile_name`, `tile_link`, `WebTarget`), `homelab/src/win.rs`
  (Timeouts), `homelab/src/view.rs` (`endpoints_view`), die drei Workflows, `deny.toml` und
  `about.toml`.
- `cargo fmt --all -- --check`: sauber.
- `cargo clippy -j 4 -p tessera-streamdeck -p tessera-homelab -p tessera-config -p tessera-common --all-targets --no-deps -- -D warnings`:
  sauber, auf Linux und mit `--target x86_64-pc-windows-gnu` (nach `touch` der Crate-Wurzeln,
  damit wirklich neu geprüft wird). Einzige Ausgabe ist die bekannte windres-Warnung.
- `cargo test -p tessera-streamdeck`: 26 Unit-Tests und 3 Manifest-Tests grün.
  `cargo test -p tessera-homelab`: 59 grün. `cargo test -p tessera-config`: alle Suites grün
  (326 Unit-Tests, dazu die Integrationstests; 3 ignoriert wie bisher).
- `node --check crates/streamdeck/plugin/pi/pi.js`: in Ordnung.
- Lints: `unwrap`/`expect` nur in Tests. Ein `unsafe` (`AttachConsole`) mit `// SAFETY:`.
- Neue Abhängigkeiten (`tungstenite` 0.30 ohne TLS, `http`, `httparse`, `sha1`, `rand` 0.10 …):
  alle unter MIT/Apache-2.0 und damit auf der Liste von `deny.toml`/`about.toml`. Doppelte
  Versionen (`rand`, `digest`, `block-buffer` …) gibt `cargo deny` nur als Warnung aus.
- **Eigene Tests:** `review-tests/phase-17-attempt-1/review_p17a1.rs`, 17 Tests als
  Integrationstest von `tessera-streamdeck`. Ausführen:
  `cp review-tests/phase-17-attempt-1/review_p17a1.rs crates/streamdeck/tests/ && cargo test -p tessera-streamdeck --test review_p17a1 -- --test-threads 1`,
  danach die Kopie wieder löschen. Kein Produktcode wird berührt. Ergebnis: 12 grün,
  5 `p17_bug_*` schlagen absichtlich fehl (P17-M1, P17-M2 ×3, P17-N2).

  Bestätigt wurden:
  - Escaping feindlicher Namen und Werte in Kachel- und Meldungs-SVG, auch über die
    Tasteneinstellung. Kein fremdes Element entsteht, Steuerzeichen fallen weg.
  - Die Data-URL lässt sich verlustfrei zurückwandeln und enthält nur sichere Zeichen.
  - Ereignisse im Format von SDK 2 (`didReceiveSettings`, `sendToPlugin`, unbekannte Ereignisse,
    `keyUp` ohne Payload) und ausgehende Nachrichten.
  - Die Kommandozeile mit `-info`.
  - Tasten: Bei gleichem Namen gilt die erste Kachel. Ein eigener Link mit Zugangsdaten, mit
    `javascript:` oder `file:` wird abgelehnt, dann öffnet die Kachelseite. Ein langer Druck ohne
    Kachel zeigt die Warnung. Unbekannte Kontexte werden ignoriert.
  - Bei kaputter Konfiguration ist der Plan leer, die Taste sagt „broken“, und der Fehler wird nur
    einmal geloggt. Nach der Reparatur wird neu geladen.
  - Die Einstellungsseite bekommt nur Namen, andere Anfragen werden ignoriert.
  - `TileThread::refresh` startet keine zweite Abfrage, solange eine läuft, und wartet, solange
    die Quelle pausiert.
  - Die App-Liste enthält alle angebotenen Kacheln, ohne Konflikte, `credman:` und Update-Token
    und ohne Adressen. Ohne Änderung bleibt die mtime gleich, bei Fehlern bleibt die Datei
    unverändert, ohne Benutzerdatei entsteht eine leere Liste.
  - Die Schleife sendet ohne Taste nichts, übersteht Rauschen, beantwortet Pings und endet nach
    dem Abbruch der Verbindung innerhalb von 3 s. Ein Server, der den Handshake nie beantwortet,
    führt nach 5 s zu einem Fehler.

## Neue Befunde

### P17-M1 (Mittel) – Texte fremder Systeme werden in quadratischer Zeit eingepasst, auf dem Thread der Schleife
`crates/streamdeck/src/key.rs:434-446` (`fit`): Für jedes entfernte Zeichen wird der ganze Rest
neu formatiert und vermessen. Dazu kommen die Schleifen in `shrink_to` (`key.rs:230-237`). Die
Werte sind fremde Texte ohne Längengrenze. Bei Gatus etwa ist der Wert
`e.down.join(", ")` (`crates/homelab/src/view.rs:418`), bei crontab-ui, Argo CD und Komodo sind
es Namen. `Plugin::draw` (`crates/streamdeck/src/plugin.rs:245-255`) baut das Bild, *bevor* es
verglichen wird, und das bei jedem Ergebnis und bei jedem Tick alle 15 s
(`crates/streamdeck/src/run.rs:102-105`), für jede Taste mit dieser Kachel. Weil das auf dem
Thread der Schleife läuft (`run.rs:76-106`), werden währenddessen weder Tastendrücke noch Pings
gelesen.

Messung im Release-Build (Test `p17_bug_long_remote_values_are_fitted_in_quadratic_time`):
- Gatus mit 250 ausgefallenen Endpunkten (≈ 5 700 Zeichen): 43 ms je Tastenbild.
- 1000 ausgefallene Endpunkte (≈ 23 000 Zeichen): 0,66 s je Tastenbild, im Debug-Build 8,6 s.
  Viermal so viel Eingabe kostet also sechzehnmal so viel Zeit.

Ein System, das einen einzelnen langen Namen liefert, legt das Plugin für Minuten bis Stunden je
Bild lahm. WinHTTP nimmt Antworten bis 4 MiB an (`homelab/src/win.rs:37`). Übliche
Homelab-Größen mit höchstens 100 Endpunkten sind nicht betroffen (unter 5 ms).

Vorschlag: Die Eingabe vor dem Einpassen auf das kürzen, was überhaupt passen kann. Eine Taste
zeigt nie mehr als etwa 40 Zeichen, also reichen `WIDTH / (kleinste Zeichenbreite × kleinste
Größe)` plus eins. Alternativ die Präfixbreiten einmal berechnen und binär suchen. Den
`p17_bug_*`-Test übernehmen.

### P17-M2 (Mittel) – Ein Seiten- oder Ordnerwechsel verwirft Ergebnis, „seit“ und laufende Abfrage
`crates/streamdeck/src/plugin.rs:117-120` und `266-278`: `WillDisappear` plant neu, und `replan`
verwirft mit `self.results.retain(…)` die Ergebnisse jeder Kachel, die keine sichtbare Taste mehr
zeigt. `crates/homelab/src/source.rs:128-133` (`set_plan`) entfernt den Eintrag samt
`failing_since` und `in_flight`. Das Stream Deck meldet jede Seite und jeden Ordner mit
`willDisappear` und `willAppear`, deshalb passiert das im Alltag ständig. Die Folgen:
1. Zurück auf der Seite zeigt jede Taste wieder „…“, bis die neue Antwort da ist. Bei einem
   ausgefallenen System dauert das bis zum WinHTTP-Timeout (10 s je Phase, `win.rs:35`), und so
   lange ist statt des Fehlers nur „…“ zu sehen
   (`p17_bug_returning_to_a_page_shows_loading_again`).
2. „seit 12 min“ beginnt nach jedem Wechsel wieder bei 0. Die Taste behauptet damit, das System
   sei gerade erst ausgefallen (`p17_bug_a_page_change_resets_since_when_a_system_is_down`).
3. Ein Wechsel während einer laufenden Abfrage startet sofort eine zweite derselben Kachel
   (`p17_bug_a_page_change_during_a_request_runs_a_second_one`). Schnelles Blättern löst je
   Wechsel eine Abfrage aus. Beides widerspricht `docs/streamdeck.md:86-88` („asked once per
   `refresh` … never two requests of the same tile at the same time“).

Vorschlag: Ergebnisse und Abfragezustand einer Kachel, die den Plan verlässt, eine Weile behalten.
Das kann eine Schonfrist bis zur nächsten Fälligkeit oder über ein bis zwei `refresh` sein. Möglich
sind eine verzögerte Neuplanung im Plugin oder ein Zustand „ruht“ im `TileThread` statt
„entfernt“. Mindestens sollte ein Eintrag mit laufender Abfrage bis zu ihrem `Done` erhalten
bleiben. Die drei Tests übernehmen und die Doku-Aussage danach prüfen.

### P17-N1 (Niedrig) – Die Einstellungsseite nennt ohne Antwort des Plugins eine falsche Ursache
`crates/streamdeck/plugin/pi/pi.js:121` ruft beim Öffnen `showTiles([], null)` auf. Mit leerer
Liste erscheint der Hinweis „Tessera hat keine Homelab-Kacheln … in den Tessera-Einstellungen
unter Widgets an“ (`pi.js:90`), und die gewählte Kachel steht als „Gatus (nicht in
tessera.toml)“ da (`pi.js:84-86`). Normalerweise ersetzt die Antwort des Plugins das nach
Millisekunden. Läuft das Plugin aber nicht, bleibt es dabei. Das passiert etwa, wenn es blockiert
wurde, abgestürzt ist oder WinHTTP nicht startet (`main.rs:37-43`). Dann nennt die Seite dauerhaft
die falsche Ursache und schickt den Nutzer in Tesseras Einstellungen. `docs/streamdeck.md:129-130`
nennt diesen Fall ebenfalls nicht. Vorschlag: Bis zur ersten `sendToPropertyInspector`-Nachricht
einen neutralen Ladezustand zeigen und nach einigen Sekunden „Das Plugin antwortet nicht“ mit dem
Pfad des Logs.

### P17-N2 (Niedrig) – U+FFFE und U+FFFF gelangen ins SVG
`crates/streamdeck/src/key.rs:387-402` (`escape`) entfernt nur `is_control()`. U+FFFE und U+FFFF
sind nach XML 1.0 (§2.2, `Char`) aber ebenfalls verboten. Kommt ein solcher Name aus einem
fremden System oder aus `tessera.toml`, ist das Tastenbild kein wohlgeformtes Dokument. Je nach
Renderer bleibt die Taste dann leer. Test: `p17_bug_noncharacters_reach_the_svg`. Vorschlag:
`'\u{FFFE}' | '\u{FFFF}'` mit verwerfen, oder gleich alle Nichtzeichen.

### P17-N3 (Niedrig) – Die Schleife fragt mit 50 ms Lese-Timeout ab
`crates/streamdeck/src/run.rs:24`, `120` und `76-106`: Das Plugin wacht 20-mal pro Sekunde auf,
solange die Stream-Deck-App läuft, auch ohne sichtbare Taste. Unter Windows steckt dahinter
`SO_RCVTIMEO`. Für diese Option dokumentiert Microsoft, dass der Socket nach einem Timeout „in an
indeterminate state“ ist und Daten verloren gehen können. Ein verlorener Frame führt zu einem
Protokollfehler, das Plugin endet, und die App startet es neu. Die Wirkung ist klein, aber
dauerhaft, und der Ansatz widerspricht dem Anspruch geringer Last. Vorschlag: eine blockierende
Leseschleife in einem eigenen Thread, die Nachrichten über einen Kanal weitergibt. Die
Hauptschleife wartet dann mit `select!` auf Leser, Quelle und den nächsten Tick oder die nächste
Konfigurationsprüfung. Mindestens sollte die Wahl begründet und `POLL` vergrößert werden.

### P17-N4 (Niedrig) – Doku-Lücken und abweichende Aussagen
- `docs/releasing.md:61-63` (Dateien des Testbuilds), `:121`, `:125`, `:141` (Probelauf) und
  `:198` (Herkunftsnachweis „of the zip and the MSI“) nennen die `.streamDeckPlugin` nicht.
  `docs/streamdeck.md:29` verweist aber genau dafür auf `releasing.md`.
- `docs/installation.md:26-33` nennt „three files“, deren Prüfsummen „of both“. Es sind jetzt
  vier Dateien. Dass die `.streamDeckPlugin` selbst nicht signiert ist, sondern nur die exe darin,
  steht nirgends.
- `SECURITY.md:34-38` nennt nur `tessera.json`. Das Plugin ist ein zweites Programm, das die
  Anmeldeinformationsverwaltung liest und eine eigene Liste schreibt (`tessera-streamdeck.json`).
  Für diese Liste gilt dieselbe Begründung, sie sollte dort aber stehen.
- `docs/streamdeck.md:40` nennt die Einstellung „Own link“, die Seite heißt „Seite“/„Page“
  (`pi.js:12`, `pi.js:25`).
- `docs/streamdeck.md:59` und `:127` sagen, der Konfigurationsfehler stehe im Log des Plugins.
  Nach einer Änderung geht er aber nur an das Log der Stream-Deck-App (`run.rs:93-99`,
  `plugin.rs:173-175`). Nur beim Start landet er auch per `tracing` in
  `tessera-streamdeck.*.log` (`run.rs:68-70`).

## Hinweise (nur am Gerät prüfbar, kein Abzug)
- **Data-URL:** Die Bilder gehen prozentkodiert als `data:image/svg+xml;charset=utf8,%3Csvg…`
  hinaus. Elgatos Beispiel setzt rohes SVG hinter das Komma. Ob die App dekodiert, zeigt erst das
  Gerät. Andernfalls blieben alle Tasten leer, deshalb gehört das an den Anfang der Prüfliste in
  `HANDOFF.md`.
- **Schrift:** Die Textbreiten von Segoe UI sind geschätzt. Abschneiden und Schrift am Gerät
  prüfen, auch die SVG-Icons im Manifest (Action, Kategorie, Zustand).
- **Paket:** Die `.streamDeckPlugin` entsteht als einfaches Zip, nicht über Elgatos CLI
  (`streamdeck pack`, die das Manifest validiert). Installation per Doppelklick einmal am Gerät
  prüfen.
- **Castellan:** Beide Listen, `tessera.json` und `tessera-streamdeck.json`, nennen oft dieselben
  Einträge. Castellan muss doppelte Ziele aus zwei Listen zusammenführen. Seine Doku beschreibt
  bisher nur `credentials.json` im Konfigurations-Repo.

## Was für 8.5 fehlt
- **P17-M1 beheben**: Texte vor dem Einpassen kürzen oder linear einpassen, den Test übernehmen.
- **P17-M2 beheben**: Ergebnis, `failing_since` und laufende Abfrage über einen Seitenwechsel
  hinweg behalten, die drei Tests übernehmen und `docs/streamdeck.md:86-88` damit in Einklang
  bringen.
- Empfohlen, für 8.5 nicht zwingend: P17-N1 (Ladezustand der Einstellungsseite) und P17-N4
  (Doku). P17-N2 und P17-N3 sind klein.

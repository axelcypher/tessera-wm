# Review Phase 5 – Animierte Wallpaper und RGB (Versuch 9, Nachprüfung)
**Note: 9.0 / 10** — BESTANDEN (Schwelle 8.5)

## Zusammenfassung

Nachgeprüft wird die Härtung der RGB-Mock-Tests in `75c8699`, Stand `dev` auf `28e2418`:

- `lock()` mit `PoisonError::into_inner` für den Zustand der Mocks und der simulierten HID-Geräte;
- `send_all`, das bei vollem Socket-Puffer wartet;
- die Antworten des OpenRGB-Mocks erst nach dem Freigeben der Sperre;
- `patient_timing` (eine Minute pro Antwort) für `update_config_keeps_unchanged_connections…`
  und `auto_added_controllers_show_the_canvas…`;
- `MockOpenRgb::go_down()/come_back()` statt Stoppen und Neustart auf demselben Port;
- `WAIT` = 60 s.

Kriterien und Gewichte sind die aus Versuch 3 bis 8. Am Produktcode habe ich nichts geändert.
Meine Tests liegen in `review-tests/phase-5-attempt-9.rs` (vorübergehend als
`crates/rgb/src/tests/review_p5a9.rs`).

**Ergebnis:**

- **Die Härtung ist richtig und behält ihre Prüfkraft.** Eine Verletzung im OpenRGB-Mock
  (falsche Größe in `UPDATELEDS`) lässt den Test weiter scheitern: Die Verbindung panikt, der
  Test liest den Zustand weiter, beim Abbau des Mocks panikt `join`. Ein verbotener Report an ein
  simuliertes HID-Gerät vergiftet dessen Mutex weiter für den Test, nur der Folgefehler im
  Backend fällt weg.
- **`patient_timing` verdeckt nichts, was die beiden Tests prüfen.** Die Zahl der Verbindungen
  und die Reihenfolge des Handshakes hängen nicht von den Antwortgrenzen ab. Eine ausbleibende
  Antwort zeigt sich nach 60 s mit `explain()` statt als zweite Verbindung.
- **Sie reicht aber nicht.** In zwei Belastungsläufen fielen fünf verschiedene Tests aus, darunter
  der gehärtete `auto_added_controllers…` dreimal von 36 Läufen. Der Auftraggeber sah zwei weitere
  (`wled::invalid_json_info_is_reported`, `razer::session_effects_heartbeat_and_delete`).
- **Ein Teil der Ausfälle ist kein Testproblem.** Der OpenRGB-Client liest mit einem
  Socket-Timeout weiter, nachdem ein Lesen abgelaufen ist. Windows erlaubt das nicht verlässlich:
  Mein Versuch mit Loopback-Sockets bekam danach `os error 997` oder keine Daten mehr.

Zwei neue niedrige Befunde, P5v9-N1 (Tests unter Last) und P5v9-N2 (Lesen nach Timeout).

## Bewertung nach Kriterien

| Kriterium | Gewicht | Teilnote | Begründung |
|---|---|---|---|
| Korrektheit & Robustheit | 35 % | 9.1 | Fusion 2 und die übrigen Backends unverändert. **Neu:** P5v9-N2, gemessen am Betriebssystem, für den Client erschlossen. Im Betrieb heilt es sich selbst: Die Verbindung scheitert und wird nach 1 s neu aufgebaut, oder eine Antwort bleibt aus und nach 2 s folgt der Neuaufbau. Ein verlorenes `DEVICE_LIST_UPDATED` bliebe bis zur nächsten Verbindung unbemerkt. Selten, weil der Client beim Senden der Frames nicht blockierend liest. |
| Feature-Vollständigkeit | 20 % | 9.0 | Unverändert. |
| Testqualität & Abdeckung | 15 % | 8.6 | **Gut:** <ul><li>Poison-tolerante Sperren ohne Verlust der Prüfkraft (meine zwei `ok_`-Tests).</li><li>Fehlermeldungen mit `explain()`.</li><li>`go_down`/`come_back` schließt den Fall aus, dass der Client den Mock eines anderen Tests auf dem frei gewordenen Port erreicht.</li></ul> **Abzug:** P5v9-N1. Die Härtung deckt zwei von rund 40 Mock-Tests ab, und selbst einer davon fällt unter Last aus. |
| Performance / geringe Last | 10 % | 9.0 | Unverändert. |
| Codequalität | 10 % | 9.1 | Unverändert. Die Hilfen in `support.rs` sind klar dokumentiert. |
| Dokumentation | 10 % | 9.1 | Unverändert. |

**Rechnung:**
0.35 × 9.1 + 0.20 × 9.0 + 0.15 × 8.6 + 0.10 × 9.0 + 0.10 × 9.1 + 0.10 × 9.1
= 3.185 + 1.800 + 1.290 + 0.900 + 0.910 + 0.910 = **8.995 ≈ 9.0**

## Status der früheren Befunde

| Befund | Status | Beleg |
|---|---|---|
| P5v7-N1, P5v7-N2 | **BEHOBEN** (Versuch 8) | Tests weiter grün. |
| Robustheit der Mock-Tests (Anlass von `75c8699`) | **TEILWEISE**: zwei Tests gehärtet, Rest P5v9-N1 | `support.rs:20-31, 67-81, 303-323`, `openrgb.rs:19-73, 164-192`, `manager.rs:16-62`. |
| P5v4-N3: unbekannte Geräte-IDs an `0c04` | **OFFEN**, nicht berührt | Für den Auftraggeber belanglos. |

## Gefundene Probleme

### Kritisch, Hoch, Mittel
Keine gefunden.

### P5v9-N1 (Niedrig, gemessen): Die übrigen Mock-Tests reißen unter Last weiter

**Ursache:**

- `fast_timing` (`crates/rgb/src/tests/support.rs:39-62`) setzt connect, io und reply auf 5 s,
  `predecessor` auf 2 s und `shutdown` auf 3 s.
- Nur zwei Tests nutzen `patient_timing`. Die übrigen Tests mit Mock-Servern (`wled` 7, `razer` 2,
  `nanoleaf` 3, `govee` 3, `openrgb` 6, `manager` 7, `review_p12a2` 2, `review_p5v2` 3) laufen
  mit diesen Grenzen. Einige prüfen danach sofort, was beim Beenden geschah (`razer.rs:111, 211`,
  `openrgb.rs:220`, `nanoleaf.rs:94`). Eine Zeitüberschreitung beim Beenden (3 s) trennt den
  Worker ab, bevor er fertig ist.
- Dazu kommen feste Zeitschranken: `manager.rs:107` (mehr als 100 Frames in 500 ms) und
  `manager.rs:265` („did not answer“ nach 1 s Antwortgrenze). Im HTTP-Client-Test
  `http.rs:664` gelten 10 s.
- Ein Teil der Ausfälle kommt aus P5v9-N2 und lässt sich mit längeren Grenzen nicht beheben
  (siehe unten).

**Gemessen** (Debug-Testprogramm von `tessera-rgb`, mehrere Instanzen parallel):

| Lauf | Ausfälle |
|---|---|
| 8 parallel × 3 Runden, daneben ein Release-Build von `tessera-fx` | 1 von 24: `manager::frame_rate_is_capped_per_device` („57 frames rendered“) |
| 12 parallel × 3 Runden, daneben ein Release-Build von `tessera-rgb`/`tessera-settings` | 9 Ausfälle in 7 von 36 Läufen, siehe unten |
| einzeln, ohne Last (normaler Testlauf) | 0 |

Die Ausfälle im zweiten Lauf:

- `openrgb::auto_added_controllers_show_the_canvas…` (gehärtet), dreimal:
  - `openrgb.rs:37`: Nach `CustomMode(0)` kam ein neues `Version(3)` statt des ersten
    `Update`, also eine zweite Verbindung trotz 60 s Antwortgrenze;
  - `openrgb.rs:59`: 60 s ohne Antwort auf `Data { index: 0 }` nach dem Neuaufzählen, bei einer
    Verbindung;
  - `openrgb.rs:71`: „re-enumeration must not reconnect“, 2 Verbindungen.
- `manager::render_and_update_config_never_wait_for_the_network`, zweimal (`manager.rs:265`):
  „connection refused … is the OpenRGB SDK server enabled?“ statt „did not answer“.
- `openrgb::unchanged_frames_are_not_resent_and_off_and_shutdown_send_black` (`openrgb.rs:220`).
- `http::tests::client_reuses_connections_and_retries_stale_ones`, zweimal (`http.rs:664`):
  Timeout nach 10 s.

**CI:** `cargo test --workspace` führt die Testprogramme nacheinander aus. Das Programm von
`tessera-rgb` läuft dort allein auf dem Runner. In meinen Läufen ohne Last gab es keinen Ausfall.
Für die CI ist das Risiko also gering, auch bei den beiden vom Umsetzer genannten Tests.
`frame_rate_is_capped_per_device` braucht 100 Frames in 500 ms, auf einem langsamen Runner mit
Debug-Build ist das knapp. Für die lokale Arbeit mit mehreren Agenten ist das Risiko hoch: Jeder
dritte bis vierte Lauf unter Last scheitert irgendwo.

**Korrektur:**

1. `fast_timing` selbst geduldig machen: connect, io und reply 60 s, `shutdown` und
   `predecessor` mindestens `WAIT`. Tests, die eine Zeitüberschreitung prüfen, setzen ihre
   kurzen Grenzen schon selbst.
2. Nach dem Beenden nicht sofort prüfen, sondern `wait_for` nutzen, oder `shutdown` patient.
3. Bei festen Zeitschranken (`manager.rs:107`) die Schwelle an die gemessene Zeit binden statt an
   500 ms.
4. P5v9-N2 beheben. Erst dann verschwinden die zweiten Verbindungen in den OpenRGB-Tests.

**Bewertung:** Niedrig. Die Tests prüfen richtig, sie scheitern nur unter Last. Der Auftraggeber
hat das ausdrücklich als Befund verlangt.

### P5v9-N2 (Niedrig, gemessen am System, für den Client erschlossen): Der OpenRGB-Client liest nach einem abgelaufenen Lesen auf demselben Socket weiter

**Ursache:**

- `Conn::recv` (`crates/rgb/src/openrgb/mod.rs:531-548`) wartet auf Antworten in Scheiben von
  1–250 ms mit `set_read_timeout` (`SO_RCVTIMEO`). `read_into_buffer` (`:505-516`) wertet ein
  abgelaufenes Lesen als „nichts da“, und dann wird derselbe Socket weiter benutzt.
- Unter Windows ist ein Socket nach einem abgelaufenen Empfang laut Winsock-Doku in einem
  unbestimmten Zustand. Die Mocks meiden das deshalb ausdrücklich (`support.rs:293-298`: „after a
  timed-out read Windows leaves the connection in an undefined state“), der Client nicht.
- Abgelaufene Lesevorgänge gibt es im Betrieb:
  - beim Handshake und Aufzählen, wenn eine Antwort länger als eine Scheibe braucht;
  - immer bei Servern mit Protokoll 0, die auf die Versionsanfrage nie antworten (vier Scheiben
    bis zur Grenze von 1 s);
  - beim Nachlaufen vor dem Schließen (`LINGER`, `:573-576`).

**Gemessen** (`info_p5a9_reads_with_a_timeout_lose_no_data`, acht Loopback-Paare, Leser mit 1 ms
Timeout, Schreiber mit nummerierten Frames in 0–2 ms Abstand, 20 s, ohne weitere Last):

- 1. Lauf: 3 Leser bekamen beim Lesen `os error 997` („Überlappender E/A-Vorgang wird
  verarbeitet“), ein Paar bekam 1 025 gesendete Frames nie (in den restlichen 2 s kam nichts
  mehr an);
- 2. Lauf: 3 von 8 Lesern bekamen `os error 997`, nach 5 400–9 300 Frames und 5 600–9 400
  abgelaufenen Lesevorgängen.

Für den Client folgt daraus (Lektüre):

- `os error 997` ist kein Timeout. `read_into_buffer` meldet es als Ein-/Ausgabefehler, die
  Verbindung scheitert und wird neu aufgebaut.
- Daten, die nicht mehr ankommen, sind eine ausbleibende Antwort: „did not answer“ und ein
  Neuaufbau, oder mit `patient_timing` 60 s Warten.

Beides passt genau zu den Ausfällen von `auto_added_controllers…` (zweite Verbindung trotz 60 s;
60 s ohne Antwort bei einer Verbindung).

**Folge im Betrieb:** Selten ein Neuaufbau der OpenRGB-Verbindung beim Auftraggeber (RAM, RTX 2070
SUPER), also ein kurzes Flackern und ein erneutes Umschalten auf *Direct*. Schlimmstenfalls bleibt
ein `DEVICE_LIST_UPDATED` unbemerkt, dann gilt die alte Controller-Liste bis zum nächsten
Neuaufbau. Beim Frame-Versand liest der Client nicht blockierend (`poll`, `:519-529`), dort tritt
es nicht auf.

**Korrektur:** Wie in den Mocks nicht blockierend lesen und zwischen den Versuchen kurz warten
(oder auf Lesbarkeit warten, `WSAPoll`), statt `SO_RCVTIMEO`. Dazu ein Test mit einem Server, der
genau an den Scheibengrenzen antwortet. Der HTTP-Client (`http.rs:194-210`) verwirft die Verbindung
nach einem Timeout und ist nicht betroffen.

**Bewertung:** Niedrig. Es heilt sich selbst und tritt im Normalbetrieb selten auf. Es erklärt
aber einen Teil der wackligen Tests.

### Hinweise ohne Abzug

- **`come_back` und späte Ereignisse** (`support.rs:272-277`): Eine alte Verbindung des Mocks, die
  unter Last erst nach `come_back` wieder läuft, sieht `down == false`. Sie liest dann das
  Verbindungsende des Clients und schreibt `Disconnected` in die frisch geleerten Ereignisse. Die
  Prüfung `events()[..2] == [Version(3), Name]` in `reconnects_after_the_server_restarts`
  (`openrgb.rs:189`) könnte dann scheitern. In meinen Läufen kam das nicht vor. Eine
  Epochen-Nummer pro Verbindung schlösse es aus.
- **`go_down` nimmt Verbindungen an und schließt sie sofort**, statt sie abzuweisen. Der Test prüft
  damit „Verbindung verloren“ statt „abgewiesen“. Den abgewiesenen Fall deckt
  `refused_connections_explain_what_to_check` ab.

## Ausgeführte Prüfungen

- **Arbeitskopie:** eigener Worktree, `git reset --hard dev` auf `28e2418`. Am Ende `cargo clean`.
- **Formatierung / Clippy:** `cargo +1.97.0 fmt --all -- --check` sauber;
  `cargo +1.97.0 clippy -p tessera-fx -p tessera-rgb -p tessera-config -p tessera-settings
  --all-targets --locked -- -D warnings` sauber, auch mit eingehängten Review-Tests.
- **Tests** (1.97.0, Debug), alle grün:
  - `tessera-rgb`: 225 bestanden, 3 ignoriert;
  - `tessera-config`: 377 bestanden;
  - `tessera-settings`: 289 bestanden, mit den drei üblichen `--skip`.
- **Belastung:** Das Debug-Testprogramm von `tessera-rgb` lief 8 × 3 und 12 × 3 Mal parallel,
  jeweils neben einem Release-Build (Ergebnisse oben).
- **Eigene Tests** (`review-tests/phase-5-attempt-9.rs`, danach entfernt):
  - `ok_p5a9_a_violation_in_the_openrgb_mock_still_fails_the_test`: grün;
  - `ok_p5a9_a_forbidden_report_on_a_backend_thread_still_poisons_the_simulator`: grün;
  - `info_p5a9_reads_with_a_timeout_lose_no_data` (ignoriert, ausgeführt): **rot** (Befund
    P5v9-N2).
- **Code-Lektüre:** Diff von `75c8699`; `openrgb::Conn` (`recv`, `reply`, `poll`,
  `read_into_buffer`), `http::Input::fill`, `worker::Timing`, die Tests mit Mock-Servern.
- **Am echten Rechner:** nichts. Keine Geräte geöffnet, keine Tessera-Prozesse oder Pipes
  berührt, keine Registry, kein Browser. Nur Loopback-Sockets und simulierte HID-Geräte.

## Was nur an echter Hardware prüfbar bleibt

- **OpenRGB beim Auftraggeber:** Kommt es im Log gelegentlich zu „os error 997“ oder „did not
  answer“ mit anschließendem Neuaufbau (P5v9-N2)?
- Weiter offen aus Versuch 6 bis 8: Fusion 2 beim Beenden (LED1, LED2, LED4, LED5 dunkel), sofortige
  Wiederholung, Flackern alle 2 s, Standby.

## Begründung der Note

- **Stark:** Die Härtung ist sorgfältig, ohne den Tests die Zähne zu ziehen. Die Diagnose im
  Fehlerfall ist deutlich besser.
- **Warum nicht höher:** Die Härtung deckt nur zwei Tests ab, unter Last scheitern weiter fünf und
  mehr. Ein Teil davon kommt aus dem Produktcode (P5v9-N2).
- **Ergebnis:** 9.0, **BESTANDEN**.

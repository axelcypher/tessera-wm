# Review Phase 5 – Animierte Wallpaper und RGB (Versuch 10, Nachprüfung)
**Note: 9.1 / 10** — BESTANDEN (Schwelle 8.5)

## Zusammenfassung

Nachgeprüft wird `cdc3511` (Stand `dev` auf `b04f01f`):

- **P5v9-N2 (Produktcode):** Der OpenRGB-Client setzt kein `SO_RCVTIMEO` mehr.
  - `Conn::recv` liest nicht blockierend mit eigener Frist und 1 ms Pause.
  - `Conn::nonblocking` schaltet den Socket danach zum Schreiben wieder auf blockierend
    (`crates/rgb/src/openrgb/mod.rs:451-566`).
- **P5v9-N1 (Tests):**
  - `fast_timing` wartet `WAIT` auf Antworten, Versionsantwort, Vorgänger und Beenden.
  - Der OpenRGB-Mock zählt nur Verbindungen, über die der Client etwas sendet.
  - Nach dem Beenden wird auf das Erwartete gewartet (`wait_for`, `wait_error`).
  - Raten werden mit `assert_spaced` und gegen die gemessene Dauer geprüft.
  - Messfenster werden wiederholt, wenn eine Schleife stand.
  - Die Doppelsperre (`server.state()` zusammen mit `explain()` in einer Meldung) ist beseitigt.

Kriterien und Gewichte sind die aus Versuch 3 bis 9. Am Produktcode habe ich nichts geändert.
Meine Tests liegen in `review-tests/phase-5-attempt-10.rs` (vorübergehend als
`crates/rgb/src/tests/review_p5a10.rs`).

**Ergebnis:**

- **P5v9-N2 ist behoben.** Das Umschalten zwischen blockierend und nicht blockierend verliert
  keine Daten (siehe unten). Ein Stopp erreicht den wartenden Worker in 1–2 ms. Abbrüche (RST
  und FIN) während des Wartens werden erkannt, danach verbindet der Client neu.
- **P5v9-N1 ist zum großen Teil behoben.** Unter Last fallen die OpenRGB-Tests nicht mehr wegen
  zu kurzer Grenzen aus. Es bleiben:
  - drei lastempfindliche Tests (P5v10-N1);
  - Ausfälle durch 60-s-Stillstände auf Loopback. Diese habe ich mit einer Nachbildung **ohne
    Produktcode** ebenfalls erzeugt: ein Verhalten des Systems, kein Fehler des Clients.
- **Prüfkraft:** Die Umbauten behalten sie fast überall. Zwei Lockerungen schwächen sie
  messbar (P5v10-N2).
- **Sporadische Ausfälle:** Mit einer Ausnahme sind es Testprobleme.
  - `device_errors_are_warned_once_across_reconnects` ist ein Wettlauf in `tracing-core`; ich
    habe ihn deterministisch nachgestellt (P5v10-N4).
  - Für den Corsair-Test fand ich eine kleine Schwäche im Produktcode, die auch im neuen
    `Conn::recv` steckt (P5v10-N3).

Vier neue niedrige Befunde.

## Prüfung von P5v9-N2 im Einzelnen

**Datenverlust beim Umschalten?** Nein (Lektüre und Test).

- Gelesenes landet in `Conn::rbuf`, das über alle Aufrufe lebt. `parse` nimmt nur ganze Pakete
  heraus, Teilstücke bleiben liegen, auch über eine abgelaufene Frist hinweg.
- Gelesen wird nur in `nonblocking(...)` (`mod.rs:526-533`), also nie blockierend und nie mit
  Timeout. Geschrieben wird nur außerhalb, also immer blockierend. Ein `WouldBlock` beim Schreiben
  kann deshalb nicht auftreten.
- Scheitert das Zurückschalten auf blockierend, meldet `nonblocking` einen Fehler. Die Verbindung
  wird dann verworfen, nie mit einem nicht blockierenden Socket weiterbenutzt.
- `write_all` wiederholt Teilschreibvorgänge. Ein blockierendes `send` mit `SO_SNDTIMEO`
  (Betrieb: 1 s) bricht nur mit Fehler ab, und dann wird die Verbindung neu aufgebaut.
- **Gemessen:** `ok_p5a10_fragments_blocking_writes_and_list_updates_on_one_connection`. Ein
  OpenRGB-Server mit 60 000 LEDs
  - schickt die Versionsantwort zur Hälfte und den Rest erst, nachdem der Client nach 40 ms
    Protokoll 0 angenommen hat;
  - schickt die Anzahl Byte für Byte und 1.2 MB Controllerdaten in 16-kB-Stücken;
  - liest zweimal 0.8 s lang nichts, sodass die 240-kB-Frames des Clients blockieren;
  - meldet `DEVICE_LIST_UPDATED` in zwei Stücken mit 30 ms Abstand.

  Ergebnis ohne Last: eine Verbindung, 0 zerrissene Frames (Größenfelder und einheitliche
  Farbe geprüft), eine zweite Aufzählung, Gerät verbunden ohne Fehler, in 2.4 s.

**CPU-Last durch die 1-ms-Pause?** Gering.

- Die Pause gilt nur in `recv`, also beim Warten auf eine Antwort: Handshake, Aufzählung und
  `LINGER` beim Schließen.
- Im verbundenen Leerlauf ruft der Worker `tick` auf, und `poll` liest einmal nicht blockierend
  (Leerlauf-Tick 500 ms) wie vor der Änderung.
- Gemessen (`info_p5a10_cpu_while_waiting_for_an_answer_and_while_idle`, allein laufend):
  - 1.6 % eines Kerns für den ganzen Testprozess, während der Worker 3 s auf eine Antwort
    wartet. Etwa die Hälfte davon ist der Mock, der selbst mit 1 ms pollt.
  - 3.7 % verbunden im Leerlauf, fast alles Mock und Accept-Schleifen.
- Bei einem Server, der nie antwortet (Protokoll 0), dauert das höchstens `version_reply` = 1 s
  je Verbindung.

**Verbindungsabbruch?** Wird erkannt.

- `ok_p5a10_a_reset_or_a_close_while_waiting_fails_and_reconnects`:
  - Ein RST während des Wartens auf die Versionsantwort ergibt „connection to OpenRGB server …
    lost: … (os error 10054)“.
  - Ein FIN ergibt „… closed the connection“.
  - Danach folgt jeweils ein Neuaufbau, drei Verbindungen insgesamt.
- `ok_p5a10_shutdown_while_waiting_for_an_answer_is_quick`: `shutdown` während eines
  Antwort-Wartens mit 60-s-Frist dauert 0.8–1.8 ms.

## Bewertung nach Kriterien

| Kriterium | Gewicht | Teilnote | Begründung |
|---|---|---|---|
| Korrektheit & Robustheit | 35 % | 9.2 | **Behoben:** P5v9-N2, gemessen mit Zerstückelung, blockierenden Schreibvorgängen, RST und FIN. **Neu:** P5v10-N3. Bei einem Stillstand des Worker-Threads über die Frist zählt eine schon angekommene Antwort als ausgeblieben; selten, heilt sich bis auf den Fall Protokoll 0 mit dem nächsten Neuaufbau. |
| Feature-Vollständigkeit | 20 % | 9.0 | Unverändert. |
| Testqualität & Abdeckung | 15 % | 8.8 | **Gut:** <ul><li>Unter Last fallen die Tests deutlich seltener und fast nur noch in einem Zeitfenster eines Release-Builds aus.</li><li>Neue Client-Tests (`waiting_leaves_no_receive_timeout_behind`, `short_waits_lose_no_packet`).</li><li>Meine Messung aus Versuch 9 ist als ignorierter Test übernommen.</li></ul> **Abzug:** <ul><li>P5v10-N1: drei Tests bleiben lastempfindlich.</li><li>P5v10-N2: zwei Lockerungen kosten Prüfkraft.</li><li>P5v10-N4: Wettlauf in `tracing` bei zwei Worker-Tests.</li></ul> |
| Performance / geringe Last | 10 % | 9.0 | 1 ms Pause nur beim Warten auf Antworten, gemessen 1.6 % eines Kerns (mit Mock). Leerlauf unverändert. |
| Codequalität | 10 % | 9.2 | `nonblocking` kapselt das Umschalten an einer Stelle. `recv` und `poll` teilen es. Die Begründung steht an `Conn::new`. |
| Dokumentation | 10 % | 9.1 | Der CHANGELOG-Eintrag beschreibt Ursache und Folge im Betrieb richtig. |

**Rechnung:**
0.35 × 9.2 + 0.20 × 9.0 + 0.15 × 8.8 + 0.10 × 9.0 + 0.10 × 9.2 + 0.10 × 9.1
= 3.220 + 1.800 + 1.320 + 0.900 + 0.920 + 0.910 = **9.070 ≈ 9.1**

## Status der früheren Befunde

| Befund | Status | Beleg |
|---|---|---|
| P5v9-N2: Lesen nach abgelaufenem `SO_RCVTIMEO` | **BEHOBEN** | `mod.rs:451-566`. Tests `waiting_leaves_no_receive_timeout_behind`, `short_waits_lose_no_packet` (`mod.rs:1293-1410`) grün, `short_waits_lose_no_packet_for_20_s` grün. Meine Ende-zu-Ende- und Abbruch-Tests grün. |
| P5v9-N1: Mock-Tests reißen unter Last | **TEILWEISE**: OpenRGB-Grenzen behoben, Rest P5v10-N1 | `support.rs:33-70, 775-815`, `openrgb.rs:19-73, 218-226`, `manager.rs:73-137, 270-310`, `govee.rs:98-170`, `qmk.rs:236-266`, `coolit.rs:215-232`, `fusion2.rs:435-441`, `razer.rs:97-114`, `nanoleaf.rs:88-100`, `wled.rs:106-113`. |
| Hinweis aus Versuch 9: späte Ereignisse nach `come_back` | unverändert, ohne Befund | In meinen Läufen kein Ausfall von `reconnects_after_the_server_restarts` durch einen Ereignis-Rest. Der eine Ausfall war ein 60-s-Stillstand („timed out waiting for colours“). |
| P5v4-N3: unbekannte Geräte-IDs an `0c04` | **OFFEN**, nicht berührt | Für den Auftraggeber belanglos. |

## Belastungsläufe

Debug-Testprogramm von `tessera-rgb` (mit meinen Tests), mehrere Instanzen parallel auf dem
Rechner mit 24 logischen Kernen und 32 GB. Last: drei Release-Builds von `tessera-fx` aus
leerem Release-Verzeichnis (je etwa 6 min), daneben eine Loopback-Sonde.

| Serie | Läufe | Ausgefallene Läufe | Bemerkung |
|---|---|---|---|
| a: 12 × 3, Build läuft | 36 | 5 | alle `ok_hyperx_keepalive_rate_and_wakeups` |
| b: 16 × 4, Build läuft (Runde 1 und 2) | 64 | 16 | 14 davon in Runde 1, meist 60-s-Stillstände |
| c: 16 × 6, Build läuft | 96 | 8 | alle `ok_hyperx_keepalive_rate_and_wakeups` |
| d: 16 × 5, Build läuft | 80 | 11 | alle in Runde 1, meine OpenRGB-Tests und `zone_devices…` |
| e: 16 × 11, Build läuft (Runde 1 bis 10) | 176 | 14 | hyperx 8, roccat 2, zone 2, je 1: Nachbildung, `auto_added…`, nanoleaf |
| ohne Last (normaler Testlauf) | 3 | 0 | |

Die Ausfälle im Produkt-Testsatz (ohne meine Tests), 43 in 452 Läufen, nach Ursache:

- **Rechenzeit, kein Netz** (P5v10-N1):
  - `ok_hyperx_keepalive_rate_and_wakeups` 21-mal: 20–29 statt mindestens 30 Frames in 2 s,
    längste Lücke 113 ms;
  - `roccat::unchanged_frames_wait_for_the_keepalive` 2-mal.
- **Prüfung direkt nach dem Beenden** (P5v10-N1): `openrgb::zone_devices_update_only_their_zones`
  4-mal.
- **60-s-Stillstände auf Loopback** (System, siehe unten), 15-mal:
  - `review_p5a6::p5v6_n2…` 5-mal, `review_p12a2` 3-mal, `review_p5a7`, `review_p5a5::bug_…`;
  - `razer` 2-mal, `openrgb::unchanged_frames…`, `openrgb::reconnects…`, `nanoleaf`.
- **Ein unerklärter Neuaufbau:** `openrgb::auto_added_controllers…` einmal mit 2 Verbindungen.
  Wahrscheinlich ebenfalls das System; mit 60-s-Fristen bleibt nur ein Fehler als Grund, und der
  wird nicht protokolliert.

Die Stillstände häuften sich in einem Zeitfenster etwa 2.5–4 Minuten nach dem Start eines
Release-Builds (Runden b1, d1, e2), in allen Instanzen zugleich. Außerhalb dieses Fensters liefen
auch 16 parallele Instanzen ohne Ausfall durch, abgesehen von hyperx.

## Urteil zu den sporadischen Ausfällen

| Ausfall | Urteil | Begründung |
|---|---|---|
| 60-s-Stillstände auf Loopback | **System, kein Fehler des Clients** | `ok_p5a10_a_replica_of_the_client_sees_resets_promptly` bildet die Socket-Aufrufe des Clients **ohne Produktcode** nach: connect, `write_all`, dann Lesen. Der Server schließt nach 100 ms mit ungelesener Anfrage, also mit RST. Einmal sah das nicht blockierende Lesen 60 s lang nur `WouldBlock` (os error 10035), der RST kam nie an. Ein verlorenes RST wiederholt TCP nicht. (Ganz ausschließen kann ich nicht, dass stattdessen der Server-Thread 60 s stand; auch das wäre das System, nicht der Client.) Dazu passen meine Abbruch-Tests („1 connection, errors []“) und die übrigen 60-s-Ausfälle. Im Betrieb gelten 1–2 s Antwortgrenze, und der Client baut neu auf. |
| `device_errors_are_warned_once_across_reconnects` | **Testproblem** (P5v10-N4) | Wettlauf in `tracing-core`, deterministisch nachgestellt. |
| `corsair::the_cooler_shows_the_colours_after_its_led_setup` | **Testproblem** mit kleinem Anteil Produktcode (P5v10-N3) | In 452 Läufen kein Ausfall. Ein Stillstand des Workers über `REPLY_TIMEOUT` = 300 ms zwischen `write` und dem ersten Lesen lässt `exchange` ohne Lesen aufgeben. Die Antwort liegt dann schon da, und es folgt eine zweite Statusanfrage. Das passt zu `status_requests == 1` (`corsair.rs:149`). |
| `ok_hyperx_keepalive_rate_and_wakeups` | **Testproblem** (P5v10-N1) | Er prüft eine Rate der Rechenzeit (mindestens 30 Frames in 2 s, Lücke unter 150 ms). Bei voll belegten Kernen bekommt der Worker die nicht. Im Betrieb bedeutet das: Unter Volllast kann die QuadCast S Keepalives verpassen. Das liegt am Planer des Systems, nicht am Code. |
| 60-s-Stillstände allgemein, wie der Umsetzer sie sah | **System** | Sie treten zeitgleich in allen Instanzen auf, betreffen nur TCP-Tests (auch Razer über HTTP mit anderem Lesecode) und lassen sich ohne Produktcode erzeugen. |

## Gefundene Probleme

### Kritisch, Hoch, Mittel
Keine gefunden.

### P5v10-N1 (Niedrig, gemessen): Drei Tests bleiben lastempfindlich (Rest von P5v9-N1)

- **`crates/rgb/src/tests/openrgb.rs:144-147`:** `zone_devices_update_only_their_zones`
  prüft direkt nach `drop(m)` das schwarze Zonen-Update. Der Client wartet beim Schließen
  höchstens `LINGER` = 500 ms darauf, dass der Mock fertig ist; ein langsamer Mock hat das Schwarz
  dann noch nicht verbucht (4 Ausfälle: die letzte Farbe statt Schwarz). Für
  `unchanged_frames_are_not_resent…` hat der Umsetzer genau das mit `wait_for` behoben, hier
  fehlt es.
- **`crates/rgb/src/tests/roccat.rs:166-173`:** `unchanged_frames_wait_for_the_keepalive`
  erwartet, dass in 50 ms + 20 × 5 ms kein Keepalive (1 s) fällig wird. Unter Last dauert die
  Schleife länger (2 Ausfälle: „identical frames were sent again“, 2 statt 1). Für QMK hat der
  Umsetzer das gelöst (`qmk.rs:242-265`), für Roccat nicht.
- **`crates/rgb/src/tests/review_p5a5.rs:913-918`:** `ok_hyperx_keepalive_rate_and_wakeups`
  verlangt eine Rate der Rechenzeit (21 Ausfälle, 20–29 Frames in 2 s). Hier hilft nur, unter
  Last neu zu messen wie bei `frame_rate_is_capped_per_device`, oder die Untergrenze nur zu
  prüfen, wenn die Messschleife nicht stand.

**Bewertung:** Niedrig. Alle drei prüfen das Richtige und scheitern nur bei voll belegten Kernen.
In der CI läuft das Testprogramm allein.

### P5v10-N2 (Niedrig, Lektüre und Test): Zwei Lockerungen kosten Prüfkraft

- **`assert_spaced` lässt Zweierschübe durch** (`crates/rgb/src/tests/support.rs:782-799`):
  - Eine kurze Lücke zählt, wenn sie mit der vorigen zusammen zwei Intervalle ergibt.
  - Damit besteht eine Begrenzung, die alle zwei Intervalle zwei Updates auf einmal schickt (wie
    ein Token-Bucket der Größe 2). `info_p5a10_assert_spaced_lets_bursts_of_two_through`: Die
    Lücken `[200, 0, 200, 0, …] ms` bei 100 ms Mindestabstand bestehen.
  - Auch die Zählgrenze in `coolit.rs:229-231` und `fusion2.rs:439-441` hält einen solchen
    Fehler nicht auf, weil die Durchschnittsrate stimmt.
  - Betroffen sind `coolit.rs:228`, `fusion2.rs:438` und `govee.rs:155`. Bei Govee wird nur in
    ungestörten Fenstern bewertet; dort wäre die Lockerung gar nicht nötig.
  - Besser: höchstens eine ausgeglichene kurze Lücke je Messreihe zulassen. Ein später
    Zeitstempel erzeugt eine, ein Schub-Fehler viele.
- **`render_and_update_config_never_wait_for_the_network`**
  (`crates/rgb/src/tests/manager.rs:281-295`):
  - Die Schranke für 100 `render`, `all_off`, `update_config` und `devices` stieg von 100 ms
    auf 10 s.
  - Ein Warten auf den Worker (60 s) fällt weiter auf.
  - Ein kurzes Warten je Aufruf nicht mehr: 100 × 50 ms = 5 s bestehen.
  - Besser: die Schranke an eine gleichzeitig gemessene Vergleichsschleife binden, oder mehrere
    Messungen machen und die schnellste nehmen.
- **Kleinigkeit:** `wait_error` (`support.rs:804-815`) akzeptiert vorher andere Fehler. Ein Test
  bemerkt nicht mehr, wenn das Backend zuerst falsch meldet und erst beim zweiten Versuch richtig.
  Ohne Abzug, weil die Meldung die gesehenen Fehler nennt.

**Bewertung:** Niedrig. Die Lockerungen sind begründet und dokumentiert, schwächen aber
einzelne Orakel.

### P5v10-N3 (Niedrig, Lektüre): Bei Fristablauf wird eine schon angekommene Antwort nicht mehr gelesen

**Ursache:**

- `Conn::recv` (`crates/rgb/src/openrgb/mod.rs:550-565`) prüft die Frist **vor** dem Lesen:
  `parse`, Stopp, `if Instant::now() >= deadline { return Ok(None) }`, erst dann
  `read_into_buffer`.
- Die Frist wird nach dem Senden berechnet. Steht der Worker-Thread danach länger als die Frist,
  liegt die Antwort im Socket, wird aber nicht mehr gelesen.
- Dasselbe Muster hat `corsair::Channel::exchange` (`crates/rgb/src/corsair.rs:288-293`):
  `left.is_zero()` vor dem ersten `read`.

**Folge im Betrieb** (Fristen: Version 1 s, Antworten 2 s, Corsair 300 ms), nur bei einem
Stillstand des Workers über die Frist (Volllast):

- **OpenRGB, Versionsantwort:**
  - Der Client nimmt Protokoll 0 an und arbeitet die ganze Verbindung damit, bis zum nächsten
    Neuaufbau.
  - Die Antwort wird später als fremdes Paket übersprungen.
  - Protokoll 0 kennt keine Herstellerangabe und keine Zonennamen der neueren Versionen.
- **OpenRGB, andere Antworten:** „did not answer“ und ein Neuaufbau.
- **Corsair:** eine zweite Statusanfrage beim Verbinden (der wahrscheinliche Grund des sporadisch
  roten Corsair-Tests), im Betrieb ein als verpasst gezählter Frame.

**Korrektur:** Bei Fristablauf noch einmal nicht blockierend lesen und parsen, erst dann `None`.
Bei Corsair bei `left.is_zero()` einmal mit Timeout 0 lesen.

**Bewertung:** Niedrig. Selten, und bis auf Protokoll 0 heilt es sich mit dem nächsten Neuaufbau
selbst.

### P5v10-N4 (Niedrig, Test rot): Die Warnungstests in `worker.rs` hängen an einem Wettlauf von `tracing-core`

**Ursache** (`tracing-core` 0.1.36, `callsite.rs:308-320, 544-556`):

- Es gibt keinen globalen Subscriber. Mit genau einem `with_default`-Dispatcher gilt
  `has_just_one == true`.
- Registriert dann ein **anderer** Thread eine Callsite zum ersten Mal, berechnet `tracing` das
  Interesse aus dem Standard **dieses** Threads. Der hat keinen Subscriber, also `never`, und das
  Ergebnis wird zwischengespeichert.
- Der Recorder des Tests sieht danach kein Ereignis dieser Callsite mehr.

**Betroffen:**

- `repeated_failures_are_warned_once` und `device_errors_are_warned_once_across_reconnects`
  (`crates/rgb/src/worker.rs:1088-1145`).
- Ihre Warnungen (`worker.rs:286, 601`) kommen auch aus den Worker-Threads paralleler Tests, die
  scheiternde Verbindungen melden.
- Der Wettlauf öffnet sich zwischen dem Start von `with_default` und dem ersten eigenen Ereignis
  des Tests; unter Last wird das Fenster breiter.

**Nachgestellt:**

- `bug_p5a10_a_scoped_subscriber_misses_a_callsite_another_thread_registered` (allein laufend,
  ignoriert) ist **rot**: 0 statt 1 Ereignis.
- Ein zweiter Thread löst die Callsite aus, nachdem `with_default` begonnen hat und bevor der
  Test sie selbst auslöst.

**Korrektur:**

- Im Testprogramm einmal einen globalen Subscriber setzen, der für jede Callsite
  `Interest::sometimes()` meldet und nichts aufzeichnet. Dann bleibt keine Callsite auf `never`
  stehen, und der Recorder entscheidet über `enabled`.
- Oder die Tests prüfen den Zustand von `Ctx` (z. B. die zuletzt gewarnte Meldung) statt der
  `tracing`-Ereignisse.

**Bewertung:** Niedrig. Nur Tests. Im Betrieb setzt `tessera-fx` einen globalen Subscriber.

### Hinweise ohne Abzug

- **QuadCast S unter Volllast:**
  - Das Keepalive von 40 ms braucht Rechenzeit. Unter Volllast kamen im Test Lücken bis 113 ms
    vor.
  - Ob das Mikrofon dann kurz in seinen eigenen Effekt fällt, lässt sich nur am Gerät prüfen.
  - Eine höhere Thread-Priorität für HID-Worker mit kurzem Keepalive wäre eine billige
    Absicherung.
- **Latenz der nicht blockierenden Wartezeit:** Meine Loopback-Sonde (beide Seiten pollen mit
  1 ms) brauchte im Mittel etwa 18 ms je Hin und Zurück, blockierend 2.6 ms. Für den Client
  bedeutet das wenige Millisekunden mehr je Antwort beim Handshake und Aufzählen. Unerheblich.

## Ausgeführte Prüfungen

- **Arbeitskopie:** eigener Worktree, `git reset --hard dev` auf `b04f01f`. Am Ende
  `cargo clean`.
- **Formatierung und Clippy:**
  - `cargo +1.97.0 fmt --all -- --check` sauber;
  - `cargo +1.97.0 clippy -p tessera-fx -p tessera-rgb -p tessera-config --all-targets --locked
    -- -D warnings` sauber, auch mit eingehängten Review-Tests.
- **Tests** (1.97.0), alle grün:
  - `tessera-rgb` (Debug): 229 bestanden, 5 ignoriert, ohne meine Tests; dazu `short_waits_lose_no_packet_for_20_s` einzeln (8 Paare, je etwa 14 400 Pakete, nichts verloren);
  - `tessera-config`: alle bestanden;
  - `tessera-fx` (Release): 298 bestanden, 32 ignoriert.
- **Eigene Tests** (`review-tests/phase-5-attempt-10.rs`, danach entfernt):
  - `ok_p5a10_fragments_blocking_writes_and_list_updates_on_one_connection`: grün;
  - `ok_p5a10_a_reset_or_a_close_while_waiting_fails_and_reconnects`: grün;
  - `ok_p5a10_shutdown_while_waiting_for_an_answer_is_quick`: grün (0.8–1.8 ms);
  - `ok_p5a10_a_replica_of_the_client_sees_resets_promptly`: grün ohne Last, einmal rot unter
    Last (System);
  - `info_p5a10_cpu_while_waiting_for_an_answer_and_while_idle`: 1.6 % / 3.7 %;
  - `info_p5a10_assert_spaced_lets_bursts_of_two_through`: grün (zeigt P5v10-N2);
  - `info_p5a10_loopback_probe` (7 min während eines Builds): 8 Paare, 90 000–174 000 Hin und
    Zurück je Paar, das längste 161 ms;
  - `bug_p5a10_a_scoped_subscriber_misses_a_callsite_another_thread_registered`: **rot**
    (P5v10-N4).
  - Unter Last fielen meine OpenRGB-Tests in den Stillstandsfenstern selbst aus: 19-mal der
    Zerstückelungs-Test, 11-mal der Abbruch-Test, alle mit 60-s-Stillstand oder einem
    Neuaufbau. Danach habe ich sie mit Zeitprotokollen versehen und die Nachbildung ergänzt.
- **Belastungsläufe:** siehe oben, 452 Läufe.
- **Code-Lektüre:**
  - Diff von `cdc3511`;
  - `openrgb::Conn`, `OpenRgb::open/tick/close`, `worker`-Ticks und Leerlauf;
  - `corsair::Channel::exchange`, `net::connect`;
  - die Testhilfen in `support.rs` und alle geänderten Tests;
  - `tracing-core` 0.1.36 (`callsite.rs`).
- **Am echten Rechner:** nichts. Keine Geräte geöffnet, keine Tessera-Prozesse oder Pipes
  berührt, keine Registry, kein Browser. Nur Loopback-Sockets und simulierte HID-Geräte.

## Was nur an echter Hardware prüfbar bleibt

- **OpenRGB beim Auftraggeber:** Verschwinden die gelegentlichen Neuaufbauten mit „os error 997“
  oder „did not answer“?
- **QuadCast S während eines Builds:** Fällt das Mikrofon kurz in seinen eigenen Effekt?
- Weiter offen aus Versuch 6 bis 9: Fusion 2 beim Beenden, sofortige Wiederholung, Flackern alle
  2 s, Standby.

## Begründung der Note

- **Stark:**
  - Die Korrektur des Clients ist klein und richtig. Das Umschalten verliert nichts, und das
    Verhalten bei Abbruch und Stopp ist gut.
  - Die Tests sind unter Last deutlich robuster, die meisten Lockerungen sind begründet und
    behalten ihre Prüfkraft.
- **Warum nicht höher:**
  - Drei Tests bleiben lastempfindlich.
  - Zwei Lockerungen schwächen Orakel.
  - Die Warnungstests hängen an einem Wettlauf von `tracing`.
  - Im Client steckt ein kleines Fristproblem.
- **Ergebnis:** 9.1, **BESTANDEN**.

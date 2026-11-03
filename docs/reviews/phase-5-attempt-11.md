# Review Phase 5 – Animierte Wallpaper und RGB (Versuch 11, Nachprüfung)
**Note: 9.1 / 10** — BESTANDEN (Schwelle 8.5)

## Zusammenfassung

Nachgeprüft wird der Stand `dev` auf `0098ed8` mit zwei Änderungen seit Versuch 10:

- **`5a3b477`: Korrekturen der Befunde P5v10-N1 bis N4.**
  - N3: erst lesen, dann die Frist prüfen, an sechs Stellen: OpenRGB (`Conn::recv`), HTTP
    (`Input::fill`) sowie die HID-Austausche von Corsair, CoolIT, QMK und HyperX.
  - N1/N2: Tests und Prüfkraft (`spaced`, Roccat, HyperX, Zonen-Test, Referenzmessung in
    `manager.rs`).
  - N4: ein stiller globaler Subscriber für das Testprogramm (`test_tracing::install`).
- **`1004c03`: gestaffelte Verbindungen nach „Happy Eyeballs“** (`crates/rgb/src/net.rs:51-125`).
  - Jede Adresse wird 250 ms nach der vorigen versucht, oder sobald diese scheitert.
  - Jeder Versuch läuft in einem kurzen Thread; die Frist gilt für alle zusammen.
  - Das Stop-Flag wird alle 50 ms geprüft.

Kriterien und Gewichte sind die aus Versuch 3 bis 10. Am Produktcode habe ich nichts geändert.
Meine Tests liegen in `review-tests/phase-5-attempt-11.rs` (vorübergehend als
`crates/rgb/src/openrgb/review_p5a11.rs`; als Kindmodul sieht es das private `Conn`).

**Ergebnis:**

- **Alle vier Befunde aus Versuch 10 sind behoben.**
- **Die gestaffelten Verbindungen sind richtig und begrenzt:**
  - `localhost` erreicht einen Server, der nur auf IPv4 lauscht, in 252 ms statt 2 s.
  - Es gibt keine doppelten Verbindungen.
  - Übrig gebliebene Versuche enden spätestens mit der Frist; danach ist kein Thread mehr übrig.
- **Neu ist ein niedriger Befund:** Die N3-Korrektur in `Conn::recv` prüft die Frist nur noch
  nach einem Lesen ohne Daten. Ein Server, der ohne Pause fremde Pakete schickt, hält den Worker
  deshalb unbegrenzt in `reply`; nur das Stop-Flag beendet das (P5v11-N1). Vor `5a3b477` endete
  dasselbe nach der Frist; das habe ich gegen den alten Stand nachgemessen.

## Prüfung im Einzelnen

### P5v10-N3: erst lesen, dann die Frist (sechs Stellen)

| Stelle | Nach der Frist | Endlos möglich? |
|---|---|---|
| OpenRGB `Conn::recv` (`openrgb/mod.rs:550-568`) | liest, solange Daten da sind; erst ein leeres Lesen prüft die Frist | **ja, solange Daten ohne Pause kommen** (P5v11-N1) |
| HTTP `Input::fill` (`http.rs:196-220`) | genau ein Lesen nach der Frist (`late`), danach `Timeout` | nein |
| Corsair `Channel::exchange` (`corsair.rs:281-304`) | `read(0)` einmal; ein fremder Bericht bei `left == 0` beendet | nein |
| CoolIT (`coolit.rs:176-198`) | wie Corsair | nein |
| QMK `request` (`qmk.rs:500-517`) | wie Corsair | nein |
| HyperX `exchange` (`hyperx.rs:437-453`) | `Some(_) if !left.is_zero()` wartet weiter, sonst Ende | nein |

- **HID mit Frist 0:** `hid_windows.rs:319-350` rechnet 0 ms für `WaitForSingleObject`. Ein
  wartender Bericht wird also sofort genommen, sonst wird der Lesevorgang abgebrochen und mit
  `GetOverlappedResult` abgeschlossen. Das Lesen „einmal nach der Frist“ funktioniert damit
  wirklich ohne Warten.
- **Regressionstests:** `an_answer_that_came_is_taken_after_the_deadline` (OpenRGB),
  `a_response_that_came_is_read_after_the_deadline` (HTTP) und
  `a_reply_that_came_is_read_after_the_deadline` (Corsair) sind grün.
- **OpenRGB im Einzelnen:** Kommen Daten lückenlos, kehrt `recv` für jedes vollständige Paket
  zurück. `reply` überspringt fremde Pakete und ruft `recv` erneut auf. Ein Lesen, das nichts
  findet, kommt nie, also auch keine Prüfung der Frist.
  - Mein Test `bug_p5a11_a_flood_of_foreign_packets_outlasts_the_deadline`: Ein Server schreibt
    ohne Pause Pakete mit fremder ID (116 Byte), der Client wartet mit 200 ms Frist auf eine
    Antwort. Ergebnis: `Err(Stopped)` erst nach 5,0 s, als der Wächter das Stop-Flag setzte.
  - Gegen `5a3b477~1` (alter `Conn::recv`, vorübergehend ausgecheckt): `Ok(None)` nach 200 ms.

### P5v10-N1, N2, N4: Tests

- **N1:**
  - `zone_devices_update_only_their_zones` wartet auf `Event::Disconnected`, bevor es prüft
    (`tests/openrgb.rs:145-147`).
  - Roccat erlaubt Keepalives nur nach der Zeit des Simulators (`tests/roccat.rs:160-193`).
  - HyperX misst neu, wenn der Worker keine Rechenzeit bekam; die Obergrenzen gelten immer.
- **N2:**
  - `spaced` vergibt nur noch eine ausgeglichene kurze Lücke je Reihe
    (`tests/support.rs:789-806`). Der Review-Test ist jetzt
    `p5v10_n2_spaced_catches_bursts_of_two` und grün: Zweierschübe fallen auf.
  - `render_and_update_config_never_wait_for_the_network` misst gegen eine Referenz mit
    antwortendem Server: 100 ms oder höchstens das Vierfache, bis zu fünf Runden. 100 × 50 ms
    bestehen damit nicht mehr.
- **N4:** `test_tracing::install` setzt einmal einen globalen Subscriber, der jede Callsite auf
  `sometimes` hält und nichts aufzeichnet. Das entspricht genau der Korrektur aus Versuch 10;
  beide Warnungstests rufen es auf (`worker.rs:1090, 1118`).

### Gestaffelte Verbindungen (`net::connect`)

**Thread- und Socket-Lecks.**

- Jeder Versuch bekommt bei seinem Start `left`, also die Restzeit bis zur gemeinsamen Frist.
  `connect_timeout` endet spätestens dann, und mit ihm der Thread und sein Socket.
- Gewinnt ein Versuch, wird `rx` mit dem Rückgabewert verworfen. Ein später erfolgreicher Versuch
  scheitert an `send`, sein Stream wird fallen gelassen und geschlossen.
- Zahl der Threads je Aufruf: höchstens min(Adressen, Frist/250 ms + 1). Übrig bleiben nach einem
  Aufruf nur Versuche bis zu ihrer Frist.
- **Gemessen**, mit der Threadzahl des Prozesses über `Get-Process`:

  | Fall | vorher | direkt danach | später |
  |---|---|---|---|
  | 20 Verbindungen nacheinander zu `localhost`, Server nur auf 127.0.0.1 (je 252 ms, die Versuche auf `::1` laufen bis zur Absage nach etwa 2 s) | 7 | 13 | 7 (nach 3 s) |
  | 20 × Stopp nach 20 ms bei 192.0.2.1, Frist 400 ms | 6 | 7 | 6 (nach 1 s) |

  - Ein dauerhaft nicht erreichbarer Server (192.0.2.1) endet nach genau der Frist (400,7 ms)
    mit „no answer from 192.0.2.1:9 within 400 ms“.
  - Der Worker baut mit mindestens 1 s Backoff neu auf (`worker.rs:91`). Mehr als zwei, drei
    übrig gebliebene Threads entstehen so nicht.
- **Stop-Flag:** Alle 20 gestoppten Aufrufe endeten in unter 150 ms. Der Test des Umsetzers
  verlangt unter 2 s, die Prüfung erfolgt alle 50 ms.

**Doppelte Verbindungen.** Mit Listenern auf 127.0.0.1 und `::1` am selben Port ergaben 30
Aufrufe genau 30 Verbindungen, alle auf `::1`. Der erste Versuch gewinnt sofort, ein zweiter
startet gar nicht (`ok_p5a11_no_second_connection_when_both_families_listen`).

- Eine zweite Verbindung ist nur möglich, wenn der erste Versuch länger als 250 ms braucht und
  dann doch zustande kommt. Sie wird sofort geschlossen, der Server sieht Aufbau und Abbau ohne
  Daten. Das ist das Verhalten, das RFC 8305 erlaubt. Kein Befund.

**Hosts mit vielen Adressen.** Gelesen, nicht messbar ohne eigenen DNS-Eintrag:

- Bei 2 s Frist werden höchstens 9 Adressen versucht, spätere nie. Das ist sinnvoll.
- Scheitern Adressen sofort (Absage), rücken die nächsten ohne Wartezeit nach
  (`next_start = Instant::now()`).
- Die Reihenfolge ist die des Resolvers, ohne die abwechselnden Adressfamilien aus RFC 8305 §4.
  Windows sortiert nach RFC 6724; für `localhost` und einzelne Hosts im LAN spielt das keine
  Rolle. Kein Befund.

**Fehlermeldungen.** Gemeldet wird der Fehler des zuletzt beendeten Versuchs. Endete keiner,
ist es ein Timeout mit „loopback“, wenn alle Adressen lokal sind. Die Texte aus Versuch 9 bleiben
gültig (`error_texts`, `refused_connection_has_a_helpful_message`).

## Bewertung nach Kriterien

| Kriterium | Gewicht | Teilnote | Begründung |
|---|---|---|---|
| Korrektheit & Robustheit | 35 % | 9.1 | **Behoben:** P5v10-N3 an sechs Stellen, bei HTTP und HID mit genau einem Lesen nach der Frist. **Neu und gut:** Happy Eyeballs mit gemeinsamer Frist, ohne Lecks und ohne doppelte Verbindungen (gemessen). **Neu P5v11-N1 (niedrig):** In `Conn::recv` ist das Lesen nach der Frist nicht begrenzt, solange Daten lückenlos kommen. |
| Feature-Vollständigkeit | 20 % | 9.1 | OpenRGB auf IPv4 über `localhost` verbindet und verbindet neu in 252 ms statt 2,0 s. |
| Testqualität & Abdeckung | 15 % | 9.0 | **Gut:**<ul><li>N1, N2 und N4 behoben, mit Prüfkraft (`p5v10_n2_spaced_catches_bursts_of_two`, Referenzmessung).</li><li>Regressionstests für N3 an drei der sechs Stellen.</li><li>`net`-Tests für nur IPv4, nur IPv6, Absage und Stopp; die Messung als ignorierter Test.</li></ul>**Lücken:**<ul><li>Kein Test, dass das Lesen nach der Frist endet, wenn weiter Daten kommen (P5v11-N1).</li><li>Kein Test für übrig gebliebene Versuchs-Threads.</li></ul> |
| Performance / geringe Last | 10 % | 9.1 | Verbindungsaufbau zu `localhost` 2 s → 252 ms. Ein kurzer Thread je Versuch, beendet spätestens mit der Frist. |
| Codequalität | 10 % | 9.1 | `connect` ist kompakt und gut kommentiert (Grund, RFC, Verhalten des Verlierers). Die sechs Stellen tragen denselben Kommentar. `test_tracing` erklärt den Wettlauf. |
| Dokumentation | 10 % | 9.1 | Der CHANGELOG nennt Ursache und Folge beider Änderungen genau, auch die gemessenen 252 ms. |

**Rechnung:**
0.35 × 9.1 + 0.20 × 9.1 + 0.15 × 9.0 + 0.10 × 9.1 + 0.10 × 9.1 + 0.10 × 9.1
= 3.185 + 1.820 + 1.350 + 0.910 + 0.910 + 0.910 = **9.085 ≈ 9.1**

## Status der früheren Befunde

| Befund | Status | Beleg |
|---|---|---|
| P5v10-N1: drei lastempfindliche Tests | **BEHOBEN** | `tests/openrgb.rs:145-147`, `tests/roccat.rs:160-193`, `tests/review_p5a5.rs` (HyperX neu gemessen, Obergrenzen immer). Alle grün. |
| P5v10-N2: zwei Lockerungen kosten Prüfkraft | **BEHOBEN** | `tests/support.rs:789-806` (eine Ausgleichslücke je Reihe), `tests/manager.rs:270-319` (Referenz statt 10 s), CoolIT und Fusion 2 wiederholen bei zwei späten Zeiten. |
| P5v10-N3: Frist vor dem Lesen | **BEHOBEN** (Rest: P5v11-N1) | Sechs Stellen (Tabelle oben), drei Regressionstests grün. |
| P5v10-N4: Wettlauf in `tracing-core` | **BEHOBEN** | `crates/rgb/src/test_tracing.rs`, `worker.rs:1090, 1118`. |
| P5v4-N3: unbekannte Geräte-IDs an `0c04` | **OFFEN**, nicht berührt | Für den Auftraggeber belanglos. |

## Gefundene Probleme

### Kritisch, Hoch, Mittel
Keine gefunden.

### P5v11-N1 (Niedrig, Test rot): `Conn::recv` liest nach der Frist ohne Grenze weiter, solange Daten kommen

**Ursache:** `crates/rgb/src/openrgb/mod.rs:558-566`. Nach P5v10-N3 gilt:
`if conn.read_into_buffer()? { continue; }` vor `if Instant::now() >= deadline`. Die Frist wird
nur nach einem Lesen ohne Daten geprüft. `reply` (`:572-586`) überspringt fremde Pakete und
ruft `recv` erneut auf.

**Folge:**

- Ein Server, der ohne Pause Daten schickt (defekt, fremd oder böswillig), hält den Worker
  unbegrenzt im Warten auf eine Antwort.
- In dieser Zeit gibt es keine Frames und keinen Neuaufbau. Nur `shutdown` beendet es, über das
  Stop-Flag.
- Ein echter OpenRGB-Server schickt ungefragt nur `DEVICE_LIST_UPDATED`. Im Betrieb ist das also
  kaum zu erwarten.
- Vorher war das Warten durch die Frist begrenzt; der Auftrag fragte ausdrücklich nach „Lesen
  nach der Frist ohne Endlosschleife“.

**Beleg:** `bug_p5a11_a_flood_of_foreign_packets_outlasts_the_deadline` ist **rot**:
`Err(Stopped)` nach 5,0 s statt `Ok(None)` nach etwa 200 ms. Gegen `5a3b477~1` ist er grün
(200 ms).

**Korrektur:** wie bei HTTP mit `late`. Nach der Frist höchstens ein Lesen (oder einen begrenzten
Nachlauf) erlauben und dann `None` melden, auch wenn Daten kamen. Zum Beispiel
`let late = Instant::now() >= deadline;` vor `read_into_buffer`, und bei `late` nach dem Parsen
`return Ok(None)`. Dazu ein Test wie meiner. `reply` sollte außerdem die Frist zwischen zwei
fremden Paketen prüfen.

**Bewertung:** Niedrig. Er braucht einen Gegenüber, der dauernd sendet, und der Stopp funktioniert
weiter.

### Hinweise ohne Abzug

- **Reihenfolge der Adressen:** ohne die abwechselnden Adressfamilien aus RFC 8305; siehe oben.
- **Gewinner bei gleichzeitigem Erfolg:** Kommen zwei Erfolge kurz nacheinander, gewinnt der, der
  zuerst im Kanal liegt, nicht unbedingt die bevorzugte Adresse. Für Tessera ohne Bedeutung.

## Ausgeführte Prüfungen

- **Arbeitskopie:** eigener Worktree, `git reset --hard dev` auf `0098ed8`. Am Ende
  `cargo clean`.
- **Formatierung und Clippy:**
  - `cargo +1.97.0 fmt --all -- --check` sauber;
  - `cargo +1.97.0 clippy -p tessera-settings -p tessera-config -p tessera-rgb -p tessera-fx --all-targets --locked -- -D warnings`
    sauber, auch mit eingehängten Review-Tests.
  - `--target x86_64-pc-windows-gnu`: nicht geprüft, das Ziel ist für 1.97.0 nicht installiert.
- **Tests** (1.97.0, Debug):
  - `tessera-rgb`: ohne meine Tests 240 bestanden, 0 rot, 9 ignoriert;
  - `tessera-fx`: ohne meine Tests der Phase 11 alle 300 bestanden, 32 ignoriert;
  - `tessera-config`: alle bestanden.
- **Eigene Tests** (`review-tests/phase-5-attempt-11.rs`, danach entfernt):
  - `bug_p5a11_a_flood_of_foreign_packets_outlasts_the_deadline`: **rot** (P5v11-N1); gegen
    `5a3b477~1` grün;
  - `info_p5a11_threads_left_by_connects_to_an_ipv4_only_server`: grün (20 Verbindungen in
    5,05 s, Threads 7 → 13 → 7);
  - `info_p5a11_threads_with_an_unreachable_host_and_stop_requests`: grün (6 → 7 → 6, jeder
    Stopp < 150 ms);
  - `ok_p5a11_no_second_connection_when_both_families_listen`: grün (30 Verbindungen, alle auf
    `::1`).
- **Code-Lektüre:**
  - die Diffs von `5a3b477` und `1004c03`;
  - `Conn::recv/reply`, `Input::fill`, die HID-Austausche, `hid_windows::Link::overlapped`;
  - `net::connect` mit dem Backoff des Workers.
- **Am echten Rechner:** nichts. Keine Geräte geöffnet, keine Tessera-Prozesse oder Pipes
  berührt, keine Registry, kein Browser. Netzwerk nur über Loopback und 192.0.2.1.

## Was nur an echter Hardware prüfbar bleibt

- **OpenRGB beim Auftraggeber über `localhost`:** Fällt der Neuaufbau nach einem Neustart des
  Servers jetzt in etwa 250 ms?
- Weiter offen aus Versuch 6 bis 10: Fusion 2 beim Beenden, Flackern alle 2 s, Standby,
  QuadCast S unter Volllast.

## Begründung der Note

- **Stark:**
  - Alle vier Befunde sind sauber behoben, die Tests haben ihre Prüfkraft zurück.
  - Die gestaffelten Verbindungen sind eine kleine, gut begrenzte Änderung mit deutlich
    spürbarem Nutzen. Lecks und Doppelverbindungen habe ich gemessen ausgeschlossen.
- **Warum nicht höher:** Die N3-Korrektur hat bei OpenRGB die Grenze nach der Frist verloren
  (P5v11-N1). Zwei der neuen Verhaltensweisen sind nicht durch Tests abgesichert.
- **Ergebnis:** 9.1, **BESTANDEN**.

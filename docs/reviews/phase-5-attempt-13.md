# Review Phase 5 – Animierte Wallpaper und RGB (Versuch 13, Nachprüfung: P5v12-M1, N1–N5)
**Note: 9.1 / 10** — BESTANDEN (Schwelle 8.5)

## Zusammenfassung

Geprüft wird `cebb821` auf `dev`. Der Commit behebt die Befunde aus Versuch 12 (Gerätestatus).
Kriterien und Gewichte sind dieselben wie in Versuch 12. Am Produktcode habe ich nichts geändert.
Meine Tests liegen in `review-tests/phase-5-attempt-13.rs`. Ausgeführt habe ich sie
vorübergehend als `crates/rgb/src/tests/review_p5a13.rs`, danach ist alles zurückgesetzt.

**Ergebnis:** Alle sechs Befunde sind behoben. Die neuen Zustandsübergänge habe ich auf
Regressionen geprüft und keine gefunden:

- WLED aus/an, Prüfung endet während „aus“, Neuverbindung bei „aus“
- `since` und `attempts` bei Flattern, Retry und `Reopen`
- `status_generation` und der Vorgabewert von `From<String> for Failure`

Es bleibt ein kleiner neuer Befund zur Einordnung von Handshake-Fehlern nach dem Öffnen.

**Ausgeführt:**

- `cargo +1.97.0 fmt --all -- --check` und
  `cargo +1.97.0 clippy --workspace --all-targets -- -D warnings`: sauber.
- `cargo +1.97.0 test -p tessera-rgb -p tessera-fx -p tessera-settings`: alle grün
  (rgb 271, settings 378, fx 240 sowie die Integrationstests).
- Meine 4 Tests sind grün:
  - Rangfolge von `found_but_failed`
  - Corsair beim Öffnen mit Win32 32 → `InUse` und mit 1167 → `NotFound`
  - QMK mit Win32 5 → `InUse`

## Bewertung nach Kriterien

| Kriterium | Gewicht | Teilnote | Begründung |
|---|---|---|---|
| Korrektheit & Robustheit | 35 % | 9.1 | M1 und N1–N5 sind richtig behoben. Die Übergänge aus/an sind sauber: Endet eine Prüfung während „aus“, plant das Wiedereinschalten die nächste (`wled.rs:534`). Kleiner Abzug für P5v13-N1. |
| Feature-Vollständigkeit | 20 % | 9.3 | Retry nur noch, wo es wirkt. IPC und Einstellungen nutzen dasselbe Kriterium (`since`). Das Urteil der WLED-Prüfung bleibt über eine Neuverbindung erhalten. |
| Testqualität & Abdeckung | 15 % | 8.9 | Die Reviewer-Tests aus Versuch 12 sind übernommen und grün: Flattern, aus, Neuverbindung, Retry ohne Verbindung, `layout_file`. **Lücke:** kein Test der Suiten deckt N5 ab, also Öffnungsfehler mit `InUse` bei Corsair, Fusion 2 und HyperX. Belegt ist das nur durch meine Tests. |
| Performance / geringe Last | 10 % | 9.3 | Kein zusätzliches Aufwachen: `mark_stable` läuft in der vorhandenen Schleife. Die Generation ändert sich nur bei aus/an mit Urteil. |
| Codequalität | 10 % | 9.1 | `failed_attempt`, `connected_now` und `mark_stable` kapseln die Zählung im `Ctx` statt in lokalen Variablen von `run`. `carried_problem` ist ein schlanker Trait-Haken. `found_but_failed` ist zentral und dokumentiert. |
| Dokumentation | 10 % | 9.2 | `docs/rgb.md` beschreibt Flattern, „aus“ und Retry. `docs/ipc.md` nennt die neue Fehlerantwort. Die Doku-Kommentare an `Activity` sind angepasst. |

**Rechnung:**
0.35 × 9.1 + 0.20 × 9.3 + 0.15 × 8.9 + 0.10 × 9.3 + 0.10 × 9.1 + 0.10 × 9.2
= 3.185 + 1.860 + 1.335 + 0.930 + 0.910 + 0.920 = **9.14 ≈ 9.1**

## Status der früheren Befunde

| Befund | Status | Beleg |
|---|---|---|
| P5v12-M1: QMK-`layout_file` als Gerätefehler | **BEHOBEN** | `qmk.rs:544`: `read_layout_file` → `Problem::Config`. `qmk.rs:467`: abweichende LED-Zahl → `Config`. `found_but_failed` gibt `Config` Vorrang (`worker.rs:232`). Tests in `tests/qmk.rs` (Ursache `Configuration`). |
| P5v12-N1: „Not answering“ bei „aus“ | **BEHOBEN** | `wled.rs:518`: beim Wechsel auf „aus“ ohne Problem, beim Wechsel auf „an“ wieder mit dem Urteil. Eine Prüfung, die während „aus“ endet, wird verworfen (`wled.rs:364`). Test `status.rs:308`. |
| P5v12-N2: Flattern setzt `since`/`attempts` zurück | **BEHOBEN** | `worker.rs:854` hält den Beginn der Fehlerreihe (`episode`). `attempts` werden erst durch `mark_stable` nach `stable_after` zurückgesetzt, auch während die Verbindung weiterläuft (`worker.rs:1223`). Nach 60 s ist das Gerät rot statt „Reconnecting“. Test `roccat.rs:406`. |
| P5v12-N3: Retry ohne Worker | **BEHOBEN** | `device_layout.rs:259`: nur mit `since`. `service.rs:1450`: Fehler „has no connection to retry“. Die Zählung ohne Namen folgt jetzt `has_problem`, damit ist auch der Hinweis aus Versuch 12 erledigt. Test `status.rs:368` und die Tests des FX-Dienstes. |
| P5v12-N4: grün nach Retry auf WLED | **BEHOBEN** | `worker.rs:1141`: `connected_now(backend.carried_problem())`. `set_link` behält `since` bei gleichem Problem. Test `status.rs:335`: nie grün dazwischen, gleiches `since`. |
| P5v12-N5: Corsair/Fusion 2 pauschal `NoReply` | **BEHOBEN** (beim Öffnen) | `usb_problem` beim Öffnen: `corsair.rs:546`, `coolit.rs:394`, `fusion2.rs:1007`, HyperX `hyperx.rs:494`. Zusammengefasst über `found_but_failed` (`corsair.rs:509`, `fusion2.rs:1116`, `hyperx.rs:502`). Belegt durch `ok_p5a13_corsair_*` und `ok_p5a13_qmk_*`. |

## Gefundene Probleme

### P5v13-N1 (Niedrig): E/A-Fehler nach dem Öffnen verlieren ihre Einordnung

- `worker.rs:159`: `From<String> for Failure` macht jeden Text-Fehler zu `NoReply`.
- Das betrifft auch E/A-Fehler beim Senden und Lesen im Handshake, etwa `qmk.rs:451/455/457/502`
  (`map_err(|e| format!("cannot send to it: {e}"))`) und die `talk`-Fehler von CoolIT und
  Fusion 2.
- Folge: Wird ein Gerät mitten im Handshake abgezogen (Win32 1167), zeigt es „Not responding“
  statt „Not found“. Weist es das Schreiben ab (5/32), steht dort nicht „in use“.
- Das ist selten, denn der häufige Fall (ein anderes Programm hält das Gerät) scheitert schon
  beim Öffnen und ist richtig eingeordnet.
- **Korrektur:** an diesen Stellen `Failure::new(usb_problem(&e), …)` statt `format!`.

### Hinweise ohne Abzug

- Wechselt die Art des Fehlers innerhalb einer Fehlerreihe (z. B. `InUse` → `NotFound`), behält
  `since` den Beginn der Reihe (`worker.rs:858-861`). Das ist so dokumentiert (`status.rs:146`).
- Sind die LEDs aus und ist Schwarz gesendet, wacht die Schleife nicht auf (`quiet`). Dann läuft
  `mark_stable` erst beim nächsten Frame: Nach einer Neuverbindung bei ausgeschalteten LEDs steht
  „N failed attempts“ neben „Connected“, bis die LEDs wieder angehen. Das ist rein kosmetisch und
  zugunsten der geringen Last vertretbar.
- `found_but_failed` gibt `Config` Vorrang. Findet CoolIT unter `0c04` neben einem Kühler, der
  nicht antwortet, auch einen Commander („not a cooler“ → `Config`), heißt die Ursache
  „Konfiguration“. Das ist ein Randfall.

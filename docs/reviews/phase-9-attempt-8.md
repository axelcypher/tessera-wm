# Review Phase 9 – Wallpaper-Widgets (Audio-Trace) (Versuch 8, Nachprüfung)
**Note: 8.8 / 10** — BESTANDEN (Schwelle 8.5)

## Zusammenfassung

Nachprüfung des uncommitteten Stands auf `dev` (Basis `ce9cb5d`, `lyrics` nicht im Umfang). Die
Befunde aus Versuch 7 wurden so behoben: Die Erkennung je Band liegt jetzt im Analyzer
(`BandOnsets`, `onset.rs:206-337`). Sie arbeitet auf den Bandpegeln vor Glättung und Auto-Gain
und liefert `band_beats`/`band_beat` über `AudioFrame` an `AudioInput`. Dazu kommen
`device_changed()` (`audio/mod.rs:63-81`), `devices` im Audio-Status sowie überarbeitete Doku
und Hilfetexte. Kriterien und Gewichte wie in Versuch 4–7. Produktcode habe ich nicht geändert;
meine Tests liegen in `review-tests/phase-9-attempt-8.rs`.

**Ergebnis:** Der Kernmangel N1 ist behoben. Bass und Mitten treffen in den Fällen aus Versuch 7
und mit meinem eigenen, anders gebauten Schlagzeug 90–100 % der Schläge, und keine Testsituation
erzeugt Fehlbeats bei gleichmäßigen Klängen. Die Standardwerte zeichnen bitgenau wie vorher.
Offen sind nur noch niedrige Punkte: Zahlen in der Doku, die nur für gleich laute Hi-Hats gelten
(N1), Vibrato eines reinen Tons an einer Bandkante (N2), eine Bass-Linie auf der Offbeat (N3)
und ein Randfall der Geräteprüfung (N4).

## Bewertung nach Kriterien

| Kriterium | Gewicht | Teilnote | Begründung |
|---|---|---|---|
| Korrektheit & Robustheit | 35 % | 8.8 | Standardpfad bitgleich, auch ohne die neuen Felder (M0). Bass und Mitten 90–100 %, Höhen 62–91 %, und zwar gleich bei 30, 60 und 144 fps. Keine Fehlbeats bei Rauschen, rosa Rauschen, Crescendo, Bass-Glide und gesungenem Ton mit Vibrato. Abzüge: Vibrato eines reinen Tons an einer Bandkante pulst einmal pro Zyklus (N2); Kicks unter einer Offbeat-Bass-Linie nur 83 % (N3). Geräteprüfung robust bis auf einen Randfall (N4). |
| Feature-Vollständigkeit | 20 % | 9.0 | Alle Schlüssel sind in Konfiguration, Schema, Validierung, Doku und Einstellungen vorhanden. Die aktiven Geräte stehen jetzt in `fx status` (`audio.capture.devices`) und im Log. Das Feld `audio_device` bleibt Freitext, das ist vertretbar. |
| Testqualität & Abdeckung | 15 % | 8.7 | Neu sind Tests von Ende zu Ende über den Analyzer (`review_p9a7.rs`, `onset.rs:500-571`), `device_changed` mit allen Fehlerpfaden und der Status als JSON. Die Schwellen sind aber an demselben synthetischen Schlagzeug geeicht, an dem auch die Doku-Zahlen gemessen wurden. Mit anderen Signalen fallen die Werte niedriger aus (N1, N3). |
| Performance / geringe Last | 10 % | 9.0 | `BandOnsets` kostet O(16) pro Hop. Die Geräteliste wird nur bei gesetztem `audio_device` alle 2 s abgefragt. |
| Codequalität | 10 % | 9.0 | Klar und gut kommentiert. Kein `unwrap`/`expect` im Produktcode, alle 5 neuen `unsafe` haben `// SAFETY:`, keine Modellnamen. Threads: Der Gerätename wird in den Thread verschoben, `warned` ist thread-lokal, die Neustart-Kette bleibt unverändert (Stop → Retiring → Warten auf den Vorgänger). |
| Dokumentation | 10 % | 8.3 | Ausführlich und mit Grenzen (Sechzehntel, leise Hi-Hats, Klick der Kick in den Mitten). Die genannten Trefferquoten gelten aber nur für gleich laute Hi-Hats, und der Tipp für Trance passt nicht (N1, N3). |

**Rechnung:**
0.35 × 8.8 + 0.20 × 9.0 + 0.15 × 8.7 + 0.10 × 9.0 + 0.10 × 9.0 + 0.10 × 8.3
= 3.080 + 1.800 + 1.305 + 0.900 + 0.900 + 0.830 = **8.815 ≈ 8.8**

## Status früherer Befunde

| Befund | Status | Nachweis |
|---|---|---|
| P9v7-N1 (Mittel, `band` verfehlt die meisten Schläge) | **behoben** | Fälle aus Versuch 7: Bass und Mitten 100 % (auch bei gehaltenem Bass und −20 dB), Achtel-Hi-Hats ≥ 80 % (`review_p9a7.rs`, grün). Mein Schlagzeug: Bass 100 %, Mitten 91–100 %, ohne Fehlbeats (M1). |
| P9v7-N2 (Niedrig, Doku-Aussagen) | weitgehend behoben | Grenzen sind jetzt genannt (`wallpapers.md:1043-1053`, `widget_editor.rs:695`). Was an Zahlen noch zu optimistisch ist, steht in N1 und N3. |
| P9v7-N3 (Niedrig, Rückfall bei vorübergehenden Fehlern) | behoben | `device_changed`: Eine fehlgeschlagene Aufzählung oder ein unlesbarer Name ändert nichts (`audio/mod.rs:70-80`, Test `the_device_check_switches_only_for_real_changes`). Restfall siehe N4. |
| P9v7-N4 (Niedrig, Gerätenamen nicht auflistbar) | behoben | `AudioStatus::Running.devices`, Log beim Start der Erfassung, Doku `wallpapers.md` „Choosing the output device“. |
| Doku-Kleinigkeit aus Versuch 6, offene Live-Prüfungen | unverändert, ohne Gewicht | keine Live-Prüfung erlaubt |

## Geprüft

- `cargo test -p tessera-config -p tessera-fx -p tessera-settings`: grün (config 283, fx 239,
  settings 354 Unit-Tests; `review_p9a1`–`a4` und `a7` grün).
- `cargo +1.97.0 clippy` für die drei Crates und für `tessera-fx` mit `--target x86_64-pc-windows-gnu`
  (beides `--all-targets -D warnings`): sauber. `cargo +1.97.0 fmt --all -- --check`: sauber.
- Eigene Tests: `review-tests/phase-9-attempt-8.rs`, vorübergehend per `include!` als
  `crates/fx/tests/review_p9a8_tmp.rs` ausgeführt und danach entfernt; 4 Tests grün. Sie
  verwenden ein menschlich gespieltes Schlagzeug mit Kick samt Tonhöhenabfall, Anschlagstärken
  0.5–1, ±10 ms Timing, heller Snare, Hi-Hats als zweite Differenz, Offbeat-Bass, offenen
  Hi-Hats und Pad. Dazu Proben auf Fehlbeats.
- Code gelesen: `onset.rs`, `analysis.rs`, `trace.rs` (Pfad `band`/`smoothing`), `audio/mod.rs`,
  `win/audio.rs`, `service.rs`, `control.rs`, `widget_editor.rs`, Schema, Doku, CHANGELOG.

**M0 Standard:** Mit dem Standard-Widget sind Pulse und Auslenkung (Vergleich per `to_bits`) mit
und ohne die neuen Felder in `AudioInput` identisch, im Beat- und im Level-Modus, bei 30, 60 und
144 fps.

**M1 (Sensitivität 0.5 / 0.8, gleich bei 30, 60 und 144 fps, Fehlbeats überall 0.0 pro 10 s):**
Kit mit 128 BPM: Bass 100 %, Mitten 100 %, Höhen 78 / 96 %. Kit mit Pad: Mitten 91 %.
Offene Hi-Hats: Höhen 91 / 96 %. Sechzehntel bei 120 und 150 BPM: Höhen 73–84 / 84–92 %.
Offbeat-Bass: Kicks 83 / 100 %, Bassnoten 37 / 63 %. Snare mit weißem Rauschen: Mitten 100 %
bis −20 dB, Höhen 70 % (bei −20 dB 41 %). Helle Snare bei −20 dB: Mitten 0 %, weil sie kaum
Anteile in den Mitten hat. Das ist kein Befund.

## Neue Befunde

| ID | Schweregrad | Datei:Zeile | Befund |
|---|---|---|---|
| P9v8-N1 | Niedrig | `docs/wallpapers.md:1045-1053`, `CHANGELOG.md:42-45`, `crates/fx/src/audio/onset.rs:261` | Die Doku nennt für die Höhen „every hi-hat“, 98 % der Achtel und 93 % bei −20 dB. Das gilt nur, wenn alle Hi-Hats gleich laut sind. Die Stärke wird relativ zum stärksten Onset des Bandes gemessen, und den setzen Snare und Hi-Hat zusammen. Hi-Hats mit wechselnder Anschlagstärke fallen deshalb unter `(1 − 0.5) / 2`. Gemessen: 62–81 %, Offbeat-Hi-Hats allein 68 %, bei −20 dB 41–78 %; mit Sensitivität 0.8 sind es 95–96 %. **Vorschlag:** Die Zahlen mit dieser Einschränkung nennen und für die Höhen eine Sensitivität von 0.7–0.8 empfehlen, oder die Mindeststärke der Bänder lockern. |
| P9v8-N2 | Niedrig | `crates/fx/src/audio/onset.rs:314-323` | Ein reiner Ton mit Vibrato (±3 %, 5.5 Hz) an einer Bandkante pulst einmal pro Vibrato-Zyklus: bei 1164 Hz 32 Pulse pro 10 s in `mid`, bei 3.6 kHz 55 in `mid` und 47 in `treble`. Über dem Kit kommen 5.7 zusätzliche Pulse pro 10 s in `mid` hinzu. Ursache: Der Fluss summiert nur Anstiege. Wandert Energie zwischen zwei Bändern derselben Gruppe, zählt das als Anstieg. Ein gesungener Ton mit Obertönen ist nicht betroffen, wohl aber Pfeifen, Flöte oder ein Sinus-Lead. **Vorschlag:** Abfälle benachbarter Bänder gegenrechnen. |
| P9v8-N3 | Niedrig | `docs/wallpapers.md:1139-1141`, `CHANGELOG.md:44` | Mit einer gezupften Offbeat-Bass-Linie trifft `band = "bass"` bei Sensitivität 0.5 nur 83 % der Kicks und 37 % der Bassnoten. Ursache ist die Totzone der schmalen Bassbänder (bis 12 dB). Die Doku empfiehlt für „trance with an off-beat bass“ aber gerade `band = "bass"` und verspricht „pulses on kick drums and bass notes“. Das Ergebnis pulst unregelmäßig auf Kicks und einen Teil der Bassnoten. **Vorschlag:** Den Tipp streichen oder die Einschränkung nennen. |
| P9v8-N4 | Niedrig | `crates/fx/src/audio/mod.rs:75-78`, `crates/fx/src/win/audio.rs:316-321` | Restfall von P9v7-N3: Ist der Name des gewählten Geräts kurz unlesbar und enthält ein anderes Gerät den Text (`"Speakers"` gegenüber „Speakers (USB Audio)“), schaltet die Prüfung um. Scheitert die Aufzählung beim Start der Sitzung, meldet die Warnung „no active output device matches“, obwohl das Gerät vielleicht existiert. Beides korrigiert sich nach 2 s. |

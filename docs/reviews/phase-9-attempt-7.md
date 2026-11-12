# Review Phase 9 – Wallpaper-Widgets (Audio-Trace) (Versuch 7, Nachtrag)
**Note: 8.3 / 10** — NICHT BESTANDEN (Schwelle 8.5)

## Zusammenfassung

Geprüft wird der uncommittete Nachtrag auf `dev` (Basis `ac5dc1c`): Das Heartbeat-Widget
(`kind = "audio-trace"`) bekommt `band` (`all`/`bass`/`mid`/`treble`, mit eigenem Onset-Detektor
`BandOnsets`) und `smoothing` (0–1). Dazu kommt das globale `[wallpaper] audio_device`
(Auswahl über einen Teil des Namens oder die Endpoint-ID, Rückfall auf das Standardgerät mit
Warnung, Neustart bei Änderung). Nur die genannten Hunks wurden geprüft, `lyrics` nicht.
Kriterien und Gewichte sind die aus Versuch 4–6. Produktcode habe ich nicht geändert; meine
Tests liegen in `review-tests/phase-9-attempt-7.rs`.

**Ergebnis:** Die Standardwerte verhalten sich exakt wie bisher. Konfiguration, Schema,
Validierung, Einstellungen und Capture-Neustart sind sauber umgesetzt. Durchgefallen ist der
Nachtrag am Kern der neuen Funktion: Der Schwellwert von `BandOnsets` wurde an idealisierten
Pegelkurven eingestellt. Gibt man echte Musik durch den echten `Analyzer`, verfehlt `band` bei
der Standard-`sensitivity` in häufigen Fällen die meisten oder alle Schläge (P9v7-N1). Die Doku
verspricht dagegen „bass pulses on kick drums“ und „treble on hi-hats“.

**Was gut gelungen ist:**

- **Standard unverändert:** Bei `band = "all"` gilt die alte Beat-Regel, und mit
  `smoothing = 0` ist `drive == level` (`trace.rs:516-535`). Mein Nachbau mit der alten Regel
  trifft die Auslenkung des Produkts bei 30, 60 und 144 fps auf < 1e-4.
- **`smoothing`** ist exponentiell pro Teilschritt, also unabhängig von der Bildrate. Der Test
  dafür deckt 30 bis 240 fps ab.
- **Capture:** `set_device` nutzt die bewährte Kette aus Stop, Retiring und Vorgänger-Warten.
  Der Gerätename wird in den Thread verschoben, es gibt keinen geteilten Zustand. Die
  Warnung erscheint einmal, bis das Gerät zurückkommt; die Prüfung alle 2 s schaltet zurück.
- **`pick_device`** ist rein und getestet. Exakte ID und voller Name haben Vorrang vor einem
  Teilstring.

## Bewertung nach Kriterien

| Kriterium | Gewicht | Teilnote | Begründung |
|---|---|---|---|
| Korrektheit & Robustheit | 35 % | 8.0 | Standardpfad bit-gleich, Nachbau = Produkt; `BandOnsets` deterministisch, ohne Fehlbeats (0.0 pro 10 s in allen Fällen). **Aber** bei Standard-Sensitivität kaum Treffer in häufigen Fällen (N1). Kleiner Robustheitsmangel bei der periodischen Geräteprüfung (N3). |
| Feature-Vollständigkeit | 20 % | 8.3 | Alle geforderten Schlüssel in Konfiguration, Schema, Doku und Einstellungen (`band`, `smoothing` im Widget-Editor; `audio_device` im generischen Optionen-Tab). Die Wirkung von `band` bleibt bei den Standardwerten hinter der Beschreibung zurück (N1). Gerätenamen lassen sich in Tessera nirgends auflisten (N4). |
| Testqualität & Abdeckung | 15 % | 8.3 | Gute Einheitstests (Refraktärzeit, Stärke, Bildrate, Glättung, Editor, Service, Status-JSON). Es fehlt ein Test von Ende zu Ende über `Analyzer` (Abklingen 0.3 s, gemeinsame Auto-Gain); genau das hat N1 verdeckt (`trace.rs:1272` speist ideale Kurven mit 0.1 s Abklingzeit ein). |
| Performance / geringe Last | 10 % | 9.0 | Der Detektor arbeitet O(64) pro Teilschritt. Bei gesetztem `audio_device` werden alle 2 s die Endpunkte samt Property-Store aufgezählt, vertretbar. |
| Codequalität | 10 % | 9.0 | Klar, kommentiert, keine `unwrap`/`expect` im Produktcode, jedes `unsafe` mit `// SAFETY:`, keine Modellnamen. |
| Dokumentation | 10 % | 8.3 | `wallpapers.md`, `configuration.md`, `settings.md`, Schema und CHANGELOG sind vollständig. Die Aussagen zu Treble, leiser Musik und Bass sind aber durch Messungen widerlegt (N2). |

**Rechnung:**
0.35 × 8.0 + 0.20 × 8.3 + 0.15 × 8.3 + 0.10 × 9.0 + 0.10 × 9.0 + 0.10 × 8.3
= 2.800 + 1.660 + 1.245 + 0.900 + 0.900 + 0.830 = **8.335 ≈ 8.3**

## Status früherer Befunde

| Befund | Status | Nachweis |
|---|---|---|
| Kleinigkeiten der Doku aus Versuch 6 (Liste der Kosten von 60 ms) | unverändert offen, ohne Gewicht | `wallpapers.md` nicht im Umfang dieses Nachtrags |
| Offene Live-Prüfungen (D3D11, echtes Loopback, GPU-Last, echte Musik) | weiter offen | keine Live-Prüfung erlaubt |

## Neue Befunde

| ID | Schweregrad | Datei:Zeile | Befund |
|---|---|---|---|
| P9v7-N1 | **Mittel** | `crates/config/src/trace.rs:229`, `:289` | Die Schwelle `0.35 − 0.3 × sensitivity` (0.2 bei 0.5) passt nicht zu den echten Bandpegeln des `Analyzer`: Das Abklingen über 0.3 s und die gemeinsame Auto-Gain machen die Anstiege klein. Messung M1 bei Sensitivität 0.5: Kick unter gehaltenem Bass mit `bass` **0 %**, Achtel-Hi-Hats mit `treble` **26 %**, Sechzehntel **0 %**, Snare in leiser Musik (−20 dB) mit `mid` **0 %**. Fehlbeats gibt es selbst bei Sensitivität 1.0 keine (dort 100 / 74 / 36 / 100 %). Die Schwelle ist also deutlich zu hoch. **Vorschlag:** die Schwelle senken oder relativ zum eigenen Pegelumfang des Bands setzen; dazu einen Test über `Analyzer` (Vorlage: `review-tests/phase-9-attempt-7.rs`). |
| P9v7-N2 | Niedrig | `docs/wallpapers.md:1026-1031`, `crates/settings/src/ui/widget_editor.rs:690`, `CHANGELOG.md:43` | Diese Aussagen stimmen bei den Standardwerten nicht: „treble pulses on the hi-hats“, „pulses on its own rises even in quiet music“ (die Normierung ist eine gemeinsame Auto-Gain mit `MIN_PEAK`, keine je Band) und „bass pulses on kick drums“ (bei gehaltenem Bass nicht). Nach der Korrektur von N1 die Grenzen nennen: Sechzehntel-Hi-Hats wegen 0.18 s Refraktärzeit und Abklingen, gehaltener Bass. |
| P9v7-N3 | Niedrig | `crates/fx/src/win/audio.rs:282-297`, `:457` | Schlägt bei der Prüfung alle 2 s `EnumAudioEndpoints` vorübergehend fehl oder lässt sich ein Name nicht lesen (der Name wird dann `""`), liefert `select_device` das Standardgerät. Die Sitzung wechselt dann grundlos mit Warnung auf das Standardgerät und bei der nächsten Prüfung zurück. **Vorschlag:** in der periodischen Prüfung nur bei erfolgreicher Aufzählung umschalten. |
| P9v7-N4 | Niedrig | `crates/settings/src/ui/fx.rs:423-428`, `crates/fx/src/audio/mod.rs:73-80` | `audio_device` ist ein freies Textfeld. Die aktiven Ausgabegeräte listet Tessera nirgends auf (der Status nennt nur das erfasste Gerät), also muss man den Namen aus den Windows-Einstellungen abschreiben. Eine Auswahlliste im Optionen-Tab oder eine Liste in `fx status` wäre hilfreich. |

## Messtabellen

### M1: Ende zu Ende (Synthese mit 120 BPM → `Analyzer` 48 kHz → `Trace`, Release; gefunden %, Latenz bei 60 fps)

| Fall | `all` | `bass` | `mid` (Snare) | `treble` (Hi-Hats) |
|---|---|---|---|---|
| Kick, Snare, Achtel-Hats | 100 %, 30 ms | 100 %, 48 ms | 100 %, 45 ms | 26 %, 50 ms |
| dasselbe −20 dB | 100 % | 100 % | **0 %** | 26 % |
| mit gehaltenem Bass (55 Hz) | 100 % | **0 %** | 100 % | 26 % |
| Sechzehntel-Hats | 100 % | 100 % | 100 % | **0 %** |
| nur Kick | 100 % | 100 % | 0 Pulse | 0 Pulse |

Fehlbeats überall 0.0 pro 10 s. Bei 30, 60 und 144 fps sind die Trefferquoten gleich. Die
Latenz der Bänder liegt bei 67, 48 und 27 ms gegenüber 26 bis 36 ms bei `all`, also bei
30 fps etwa ein Frame mehr (kein Befund). Sensitivität 0.8 und 1.0: gehaltener Bass 73 und
100 %, Achtel-Hats 67 und 74 % (bei doppelt lauten Hats 74 und 100 %), Sechzehntel bei vierfach
lauten Hats 0 und 36 %, leise Snare 73 und 100 %.

## Ausgeführte Prüfungen

- `cargo test -p tessera-config -p tessera-fx -p tessera-settings`: alles grün (config 282,
  fx 236, settings 352 Unit-Tests; `review_p9a1`–`a4` grün).
- `cargo +1.97.0 clippy -p tessera-config -p tessera-fx -p tessera-settings --all-targets -- -D warnings`
  und `cargo +1.97.0 clippy -p tessera-fx --all-targets --target x86_64-pc-windows-gnu -- -D warnings`:
  sauber; `cargo +1.97.0 fmt --all -- --check` sauber.
- Eigene Tests (`review-tests/phase-9-attempt-7.rs`, zeitweise über `include!` als
  `crates/fx/tests/review_p9a7_tmp.rs` ausgeführt, danach entfernt): Nachbau = Produkt in allen
  Bändern bei 30, 60 und 144 fps, Messung M1, Randfälle von `pick_device`; 4 Tests grün.
- Code-Lektüre aller genannten Hunks, darunter `win/audio.rs` (Neustart, Rückfall, Threads).
- **Nicht durchgeführt:** echtes Loopback-Audio, echte Geräte, echte Musik.

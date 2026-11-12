# Review Phase 4 – Statusleiste tessera-bar (Versuch 9, Nachtrag kurz: Widget `lyrics`)
**Note: 8.8 / 10** — BESTANDEN (Schwelle 8.5)

## Zusammenfassung
Kurzer Nachtrags-Review des neuen Leisten-Widgets `lyrics` (uncommittete Änderungen auf `dev`:
`crates/bar/src/lyrics.rs`, `lyrics/{lrc,lrclib,store}.rs`, `platform/lyrics.rs` und die
zugehörigen Teile in `platform/{app,weather,media,mod}.rs`, `sources.rs`, `widget.rs`, `lib.rs`,
`doc_examples.rs`, `config/src/{bar,validate}.rs`, Doku, Schema, CHANGELOG). Die Teile zu
`band`/`smoothing` und `[wallpaper] audio_device` gehören zu einem anderen Review und blieben außen
vor. Kriterien und Gewichte wie in Versuch 7/8. Am Produktcode habe ich nichts geändert; meine
Tests liegen in `review-tests/phase-4-attempt-9.rs`.

Der Wunsch ist vollständig umgesetzt: Uhr mit Interpolation und Sprungerkennung, LRCLIB (exakte
Abfrage, dann Suche mit Längenprüfung), Enhanced LRC und Silbenschätzung (auch CJK), Cache mit
Ablauf für „nichts gefunden“ und Obergrenze, lokale `.lrc`-Dateien, Zustände für Pause, Pausen
in der Musik, Instrumental, Suche und fehlenden Text, Offset, `online`, `reveal`, `fallback`. Die
Logik ist plattformunabhängig und mit Fake-Store, Fake-HTTP und vorgegebener Zeit getestet; kein
Test geht ins Netz. Die Doku nennt klar, welche Daten an wen gehen. Es bleiben sechs niedrige
Befunde, zwei davon Robustheit gegen fremde Eingaben (N1, N2).

## Bewertung nach Kriterien
| Kriterium | Gewicht | Teilnote | Begründung |
|---|---|---|---|
| Korrektheit & Robustheit | 35 % | 8.7 | Engine, Uhr, `show` und Retry-Backoff korrekt; späte Antworten für übersprungene Titel werden nur gecacht; Zufallstest über LRC-Fragmente hält die Invarianten. Abzüge: winzige Abspielrate beendet die Leiste (N1), absurde Zeitstempel überlaufen (N2), doppelte Abfragen bei Längenwechsel (N3). |
| Feature-Vollständigkeit (Wunsch) | 20 % | 9.2 | Alle Punkte des Wunsches vorhanden, inkl. Platzhaltern `{line}`, `{full_line}`, `{next}`, `{source}` und Tooltip mit nächster Zeile. |
| Testqualität & Abdeckung | 15 % | 8.6 | Gute Engine-, Parser-, LRCLIB- (Mock-HTTP) und Store-Tests (Temp-Ordner). Ohne direkte Tests: `lyrics_content` (Zustände, Muted, Fallback-Texte) und die neuen Prüfungen in `validate.rs` (N5). |
| Performance / geringe Last | 10 % | 8.6 | Schläft bis zum nächsten Wort, postet nur Änderungen, pausiert bei unsichtbarer Leiste. Eine pausierte Sitzung wird aber weiter alle 0.5 s gelesen, die Eigenschaften alle 2 s (N4). |
| Codequalität | 10 % | 9.0 | Klare Trennung Logik/Plattform über `Http`- und `LyricsStore`-Traits, kein `unwrap`/`expect` im Produktcode, `// SAFETY:` vorhanden. Ein verrutschter Doku-Kommentar (N6). |
| Dokumentation | 10 % | 8.9 | Abschnitt `lyrics` in `docs/bar.md` gründlich (Quellen, Netzwerkdaten, User-Agent, Cache, Zeitverhalten, Zustände), Optionstabellen, `docs/configuration.md`, Schema und CHANGELOG stimmen. Ungenau: Last bei Pause (N4), `lyrics_dir` ohne Angabe zu Unterordnern und relativen Pfaden (N6). |

Rechnung: 0.35·8.7 + 0.20·9.2 + 0.15·8.6 + 0.10·8.6 + 0.10·9.0 + 0.10·8.9
= 3.045 + 1.840 + 1.290 + 0.860 + 0.900 + 0.890 = **8.825 ≈ 8.8**

## Status früherer Befunde
Nicht Gegenstand dieses Nachtrags. P4v8-N1 laut README in `fe434ca` behoben (nicht nachgeprüft);
V3-N6 (Migration) und `--stats` unter Windows unverändert offen.

## Geprüft
- `cargo test -p tessera-bar -p tessera-config`: alle grün (u. a. 186 Lib-Tests der Leiste,
  282 der Konfiguration).
- `cargo +1.97.0 clippy -p tessera-bar -p tessera-config --all-targets -- -D warnings`: sauber.
- `cargo +1.97.0 clippy -p tessera-bar --all-targets --target x86_64-pc-windows-gnu -- -D warnings`:
  sauber (nur die bekannte `windres`-Warnung des Build-Skripts).
- `cargo +1.97.0 fmt --all -- --check`: sauber.
- Reviewer-Tests `review-tests/phase-4-attempt-9.rs` (6 Fälle, vorübergehend als
  `crates/bar/tests/review_p4v9.rs` eingebunden, danach entfernt): 4 grün, 2 rot wie erwartet
  (N1, N2).

## Neue Befunde
### Kritisch / Hoch / Mittel
Keine.

### Niedrig
- **P4v9-N1 – Winzige Abspielrate beendet die Leiste** (`crates/bar/src/lyrics.rs:185`, `:206`).
  `Clock::sync` lässt jede endliche Rate > 0 zu; bei z. B. `1e-20` (von einem fehlerhaften Player
  gemeldet) ergibt `Duration::from_secs_f64(ahead / 1000 / rate)` mehr als `u64::MAX` Sekunden und
  paniert, auch im Release-Build; `spawn_worker` beendet daraufhin die Leiste. Test
  `p4v9_tiny_playback_rate_does_not_panic`. Vorschlag: Rate auf einen sinnvollen Bereich klemmen
  (etwa 0.0625–16) oder `try_from_secs_f64` mit `checked_add`.
- **P4v9-N2 – Überlauf bei absurden Zeitstempeln** (`crates/bar/src/lyrics/lrc.rs:347`, ebenso
  `:321`, `:342`; Ursache `:111`). `parse_stamp` akzeptiert Minuten bis knapp `u64::MAX / 60000`;
  `[307445734561825:51.10]x` (kaputte Datei oder LRCLIB-Eintrag) läuft bei `start_ms + span`
  über: Panik im Debug-Build, still falsche Zeiten im Release. Test
  `p4v9_huge_time_stamp_does_not_overflow`. Vorschlag: Stempel über z. B. 24 h verwerfen oder
  `saturating_add`.
- **P4v9-N3 – Länge gehört zur Titel-Identität** (`crates/bar/src/lyrics.rs:278`,
  `crates/bar/src/platform/lyrics.rs:150-152`). Die Länge wird bei jeder Lesung übernommen; meldet
  ein Player sie erst später (Browser) oder ändert sich die Timeline vor den Eigenschaften (alter
  Titel mit neuer Länge), gilt das als neuer Titel: zweite LRCLIB-Abfrage (bis zu zwei Requests),
  zusätzliche Cache-Einträge und kurz „Searching“ (bei `fallback = "hide"` verschwindet das Widget
  kurz). Dokumentiert in `p4v9_a_length_change_is_a_new_track`. Vorschlag: Identität ohne Länge
  vergleichen und die Abfrage kurz zurückstellen, bis eine Länge bekannt ist.
- **P4v9-N4 – Pausierte Sitzung wird voll abgefragt** (`crates/bar/src/platform/lyrics.rs:216`,
  `:144`; Doku `docs/bar.md:942`). Auch bei pausiertem Titel wird alle `interval` (0.5 s) gelesen
  und alle 2 s `TryGetMediaPropertiesAsync` aufgerufen, ggf. stundenlang. Die Doku sagt „every
  0.5 s while a track plays“. Vorschlag: bei Pause `IDLE_READ` verwenden (das Fortsetzen erkennt
  die nächste Lesung) und die Doku anpassen.
- **P4v9-N5 – Testlücken in Darstellung und Validierung** (`crates/bar/src/widget.rs:1204`,
  `crates/config/src/validate.rs:675-681`). `lyrics_content` wird nur über die Options-Probes
  berührt: Musikpause/Instrumental (`♪`), Muted bei Pause und Fallback, Fallback-Texte für
  „Searching“/„Missing“ und der Tooltip sind ungetestet, ebenso Fehler für `offset_ms` außerhalb
  des Bereichs und leeres `lyrics_dir`.
- **P4v9-N6 – Kleinigkeiten in Code und Doku** (`crates/bar/src/widget.rs:1181`,
  `docs/bar.md:151`). Der Kommentar „Placeholders of the weather widget.“ steht jetzt über
  `LYRICS_MAX_LENGTH`, `weather_content` (`:1258`) hat keinen mehr. Die Doku zu `lyrics_dir` sagt
  nicht, dass Unterordner nicht durchsucht werden und ein relativer Pfad vom Arbeitsverzeichnis der
  Leiste abhängt; bei Netzwerkfehlern sagt der Tooltip „no synchronized lyrics“ statt eines
  Hinweises auf den Fehler.

## Begründung der Note
Saubere, gut getestete Umsetzung mit vollständigem Funktionsumfang und klarer Datenschutz-Doku.
Die Befunde sind Randfälle und kleine Lücken, keiner betrifft den normalen Ablauf. Rechnerisch
**8.825 ≈ 8.8**. **BESTANDEN.**

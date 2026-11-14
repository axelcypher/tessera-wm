# Phase 9 – Wallpaper-Widgets (Nachtrag: Lyrics als Wallpaper-Widget, gemeinsame Lyrics-Crate), Versuch 9
**Note: 8.9 / 10** — BESTANDEN (Schwelle 8.5)

## Zusammenfassung

Nachtrags-Review der Commits `3f5fb36` (Lyrics-Logik in die neue Crate `tessera-lyrics`),
`94edc68` (Widget-Art `lyrics` in der Konfiguration), `6a748d1` (Zeichnen in `tessera-fx`) und
`f4a072d` (Doku) auf `dev`. Der Teil der Einstellungen (`8b055bc`) gehört nicht zum Umfang.
Kriterien und Gewichte wie in Versuch 4–8. Produktcode habe ich nicht geändert; meine Tests liegen
in `review-tests/phase-9-attempt-9.rs`.

**Ergebnis:** Der Wunsch des Auftraggebers ist erfüllt. Das Widget zeigt immer die aktuelle Zeile,
und ein Wort erscheint erst, wenn es gesungen ist. Die ganze Zeile wird gesetzt, nur der gesungene
Teil wird gezeichnet. Die gesungenen Wörter behalten dabei Pixel für Pixel ihr Aussehen (geprüft).
Der Umbau der Leiste ist verhaltensgleich: Reader-Thread, Engine und WinHTTP-Client wurden
unverändert verschoben, die Leiste beendet sich bei einer Panik weiterhin. Die Pfade für
Geräteverlust, DPI und Span-Modus sind sauber gelöst: Gerastert wird auf der CPU, nach `release()`
wird neu hochgeladen, die Schrift skaliert je Monitor, gerechnet wird in den Monitorflächen der
Surface. Pausieren und Stoppen sind richtig umgesetzt: Gepaust blockiert der Thread in `recv()`,
ohne Widget wird er beendet, und ein stilles Wallpaper zeichnet nur ein Bild pro Wort. Ein echter
Mangel: Glyphen, die über ihr Layout-Rechteck hinausragen, werden am Bildrand abgeschnitten (N1).

## Bewertung nach Kriterien

| Kriterium | Gewicht | Teilnote | Begründung |
|---|---|---|---|
| Korrektheit & Robustheit | 35 % | 8.5 | Geräteverlust (`release` leert `texts`, Neuaufbau aus `wanted_texts`), WARP, DPI je Monitor, Span und Pause sind korrekt. COM-Lebensdauer stimmt (`_com` wird als Letztes gedroppt). Der Viewport liegt auf ganzen Pixeln, die Abtastung ist 1:1. Abzug: Bei Schriften mit Überhang werden Glyphen und Schatten abgeschnitten (N1). Kleinere Randfälle in N2, N3 und N5. |
| Feature-Vollständigkeit | 20 % | 9.2 | Alle Schlüssel sind in Konfiguration, Schema, Validierung (inkl. Warnung bei Schlüsseln der anderen Art) und Doku vorhanden. Wort-für-Wort-Aufbau, `♪`, Titel als Ersatz, Umbruch und Verkleinerung sind umgesetzt. Bestehende Audio-Trace-Konfigurationen bleiben unverändert (geprüft). |
| Testqualität & Abdeckung | 15 % | 8.8 | Gute Unit-Tests: `shown_text`, Layout, `compose`, `set_lyrics`, `lyrics_run` im Service, Rasterizer und WARP-Zeichnung. Es fehlen Tests mit Schriften mit Überhang und für Fehlerpfade (Rasterizer/Pipeline nicht verfügbar). |
| Performance / geringe Last | 10 % | 9.3 | Gerastert wird nur bei Änderung der `TextRequest`, sonst nur ein Quad pro Bild. Kein Composite wie bei einer Szene. Der Thread schläft bis zum nächsten Wort bzw. bis zur nächsten Lesung (0.5 s / 2 s) und gepaust ohne Timeout. Gepostet werden nur Änderungen. |
| Codequalität | 10 % | 9.0 | Klar gegliedert, gut kommentiert. Alle neuen `unsafe` haben `// SAFETY:` (text.rs 5/5, source.rs 3/3, https.rs 10/10, gpu.rs). Kein `unwrap`/`expect` im Produktcode, keine Modellnamen. |
| Dokumentation | 10 % | 9.0 | `wallpapers.md`, `configuration.md` und CHANGELOG sind genau (Ressourcen, Datenschutz, Status, Rückweg auf 0.4.0). Nicht erwähnt ist, dass Schrift-Überhänge abgeschnitten werden können (siehe N1). |

**Rechnung:**
0.35 × 8.5 + 0.20 × 9.2 + 0.15 × 8.8 + 0.10 × 9.3 + 0.10 × 9.0 + 0.10 × 9.0
= 2.975 + 1.840 + 1.320 + 0.930 + 0.900 + 0.900 = **8.865 ≈ 8.9**

## Status früherer Befunde

Die Befunde P9v8-N1 bis N4 (Audio-Trace) betreffen diese Änderung nicht. Ihr Status ist
unverändert.

## Geprüft

- `cargo +1.97.0 fmt --all -- --check`: sauber.
- `cargo +1.97.0 clippy --workspace --all-targets -- -D warnings`: sauber. Ebenso
  `tessera-fx`, `tessera-lyrics` und `tessera-bar` mit `--target x86_64-pc-windows-gnu`.
- `cargo +1.97.0 test -p tessera-lyrics -p tessera-config -p tessera-fx -p tessera-bar`: grün
  (lyrics 32, config 293, fx 254 + Integrationstests `review_p9a1`–`a8`, bar 158 + `review_p4*`).
- Eigene Tests: `review-tests/phase-9-attempt-9.rs`. Ich habe sie vorübergehend als Modul in
  `crates/fx/src/win/mod.rs` eingebunden (per `#[path]`) und das danach zurückgesetzt. 4 grün,
  1 rot (`glyphs_and_shadow_are_not_cut_off`, belegt N1).
- Verglichen: alter Reader-Thread der Leiste gegen `tessera-lyrics::source` (bis auf Namen und
  Sink identisch), WinHTTP-Session (identisch), `LyricsQuery::new` gegen `of` (gleiche Klemmung und
  gleiche Defaults). LRCLIB wird nur über `engine.observe`/`due_fetch` angefragt, mit derselben
  `online`-Logik wie vorher.

## Neue Befunde

| ID | Schweregrad | Datei:Zeile | Befund |
|---|---|---|---|
| P9v9-N1 | Mittel | `crates/fx/src/win/text.rs:151-157` | Der Bildrand wird nur aus `DWRITE_TEXT_METRICS` bestimmt, plus 1 px oder der Reichweite des Schattens. Überhänge der Glyphen bleiben unberücksichtigt. Gemessen bei 64 px: Mit „Gabriola“ und „Segoe Script“ hat der äußerste Pixelrand Alpha 255 (ohne Schatten), Glyphen werden also sichtbar abgeschnitten. Bei Gabriola ist mit Schatten auch der Schatten angeschnitten (Alpha 7–11). Segoe UI und Palatino sind sauber. `font_family` erlaubt jede installierte Schrift. **Vorschlag:** `IDWriteTextLayout::GetOverhangMetrics` in Rand und Ursprung einrechnen. |
| P9v9-N2 | Niedrig | `crates/lyrics/src/store.rs:200-201` | Leiste und Wallpaper-Dienst schlagen denselben Titel jetzt gleichzeitig nach. Dabei schreiben beide Prozesse dieselbe Datei `<name>.<ext>.tmp`, und LRCLIB wird doppelt gefragt. Die Folge ist meist nur ein fehlgeschlagenes `rename` (Debug-Log). **Vorschlag:** die Prozess-ID in den Namen der Temp-Datei aufnehmen. |
| P9v9-N3 | Niedrig | `crates/fx/src/widgets.rs:430`, `crates/fx/src/win/render.rs:929` | `fx status` meldet `drawing`, sobald Text vorliegt. Das gilt auch dann, wenn der Rasterizer oder die Text-Pipeline fehlt und nichts gezeichnet wird. Der Fehler steht nur einmal im Log. |
| P9v9-N4 | Niedrig | `crates/fx/src/lyrics.rs:114-121` | `clean` kann `MAX_CHARS + 1` Zeichen liefern, weil das Leerzeichen vor dem nächsten Wort erst nach der Längenprüfung angehängt wird. Ohne Folgen für `visible` (Präfix bleibt erhalten, geprüft). |
| P9v9-N5 | Niedrig | `crates/fx/src/win/render.rs:909` | Schlägt der Pass der Audio-Traces mit `Failed` fehl, bricht `draw_widgets` ab, bevor die Lyrics derselben Surface gezeichnet werden. Ein Trace-Fehler lässt dann auch den Text verschwinden. |

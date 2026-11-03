# Review Phase 11 – Wallpaper-Canvas über alle Monitore, Bild- und Video-Hintergründe (Versuch 6, Nachprüfung)
**Note: 9.3 / 10** — BESTANDEN (Schwelle 8.5)

## Gegenstand und geprüfter Stand

Nachgeprüft wird die Korrektur von P11v5-N1 in `d20c6e5` (Stand `dev` auf `0098ed8`).

- **Neu in `emit_before_scan`** (`crates/fx/src/service.rs:1129-1172`): Wurde vor dem ersten
  Scan schon ein Plan ausgegeben, plant jede neue Entscheidung neu (`:1140`).
  - Bei `rgb.enabled = false` ohne `rgb`.
  - Sonst mit `canvas: None`, wenn die LEDs nicht früh laufen dürfen (`source = "off"` oder
    `"wallpaper"`, ein eigener Effekt).
  - Gab es noch keinen Plan, bleibt es wie bisher ohne Plan bis zum Scan.
- Mein roter Test aus Versuch 5 ist als `ok_p11v5_n1_a_reload_before_the_scan_stops_the_early_leds`
  übernommen (`crates/fx/tests/review_p11a5.rs:174-242`).
- CHANGELOG und `docs/wallpapers.md:893-897` nennen das Verhalten.

Kriterien und Gewichte sind die aus Versuch 1 bis 5. Am Produktcode habe ich nichts geändert.
Meine Tests liegen in `review-tests/phase-11-attempt-6.rs` (vorübergehend als
`crates/fx/tests/review_p11a6.rs`, Controller und Service über die öffentliche API, erster Scan
über eine Sperre angehalten).

**Ergebnis:** P11v5-N1 ist behoben. Keine neuen Befunde.

- **Der Renderer setzt beide Fälle richtig um** (`win/render.rs:1343-1398`):
  - `rgb: None` schaltet die LEDs in einem eigenen Thread ab (`rgb_ext::shutdown`).
  - `canvas: None` ruft einmal `all_off` und hält die Geräte schwarz.
- **Gegenrichtung:** Nach dem Abschalten vor dem Scan kommen die LEDs mit einem Built-in wieder,
  sobald die nächste Konfiguration es erlaubt. Das gilt von `source = "off"` aus (Plan mit Canvas)
  und von `enabled = false` aus (neuer `DeviceManager`). Der Scan behält dann den Effekt (mein
  Test).
- **Ohne frühe LEDs ändert sich nichts:** Ein Start mit `source = "off"` und ein Neuladen auf
  `enabled = false` ergeben vor dem Scan keinen einzigen Plan. Der Desktop behält also sein Bild,
  und kein Renderer startet zu früh (mein Test).
- **Die Pausenregeln** (`pause_decision`) werden nur noch befragt, wenn die LEDs früh laufen. Ohne
  sie gibt es ohnehin keinen Canvas. Richtig.

## Kriterien und Gewichte

| Kriterium | Gewicht | Teilnote | Begründung |
|---|---|---|---|
| Korrektheit der Leinwand (Nahtlosigkeit) | 20 % | 9.3 | Unverändert, Shader nicht berührt. |
| Robustheit Bild/Video | 15 % | 9.3 | **Behoben:** P11v5-N1. Ausschalten und Umstellen vor dem Scan erreichen die LEDs sofort, Einschalten ebenso. |
| Kompatibilität | 10 % | 9.2 | Unverändert. |
| Performance / geringe Last | 15 % | 9.3 | Unverändert. Ein Plan je geänderter Entscheidung, gleiche Pläne werden weiter nicht erneut ausgegeben (`:1163`). |
| Feature-Vollständigkeit | 15 % | 9.2 | Unverändert. |
| Testqualität & Abdeckung | 10 % | 9.3 | **Gut:** Der übernommene Test deckt alle vier Fälle aus Versuch 5 ab, samt dem richtigen Plan nach dem Scan. Meine Tests für Wiedereinschalten und „ohne Plan bleibt ohne Plan“ sind grün. |
| Codequalität & Sicherheit | 5 % | 9.2 | **Klar:** eine Bedingung mit Kommentar, `rgb` über `enabled.then`. **Unverändert:** Die Planbildung ist weiter aus `emit` dupliziert. |
| Dokumentation | 10 % | 9.3 | Der Doc-Kommentar von `emit_before_scan`, der CHANGELOG und `wallpapers.md` beschreiben das neue Verhalten knapp und richtig. |

**Rechnung:**
0.20 × 9.3 + 0.15 × 9.3 + 0.10 × 9.2 + 0.15 × 9.3 + 0.15 × 9.2 + 0.10 × 9.3 + 0.05 × 9.2 + 0.10 × 9.3
= 1.860 + 1.395 + 0.920 + 1.395 + 1.380 + 0.930 + 0.460 + 0.930 = **9.270 ≈ 9.3**

## Status früherer Befunde

| Befund | Status | Nachweis |
|---|---|---|
| P11v5-N1: Ein Neuladen vor dem ersten Scan stoppt die frühen LEDs nicht | **BEHOBEN** | <ul><li>`service.rs:1139-1162`.</li><li>`ok_p11v5_n1_a_reload_before_the_scan_stops_the_early_leds` grün: je 2 Pläne; bei `enabled = false` ohne `rgb`, sonst mit `rgb` ohne Canvas; nach dem Scan der richtige Plan.</li><li>Meine Tests `ok_p11a6_early_leds_come_back_before_the_scan` und `ok_p11a6_no_plan_before_the_scan_without_early_leds` grün.</li></ul> |
| Kleinigkeit: duplizierte Planbildung in `emit_before_scan` | unverändert, ohne Befund | Siehe Codequalität. |

## Neue Befunde

Keine.

## Testlauf

- **Arbeitskopie:** eigener Worktree, `git reset --hard dev` auf `0098ed8`. Am Ende
  `cargo clean`.
- **Formatierung und Clippy:**
  - `cargo +1.97.0 fmt --all -- --check` sauber;
  - `cargo +1.97.0 clippy -p tessera-settings -p tessera-config -p tessera-rgb -p tessera-fx --all-targets --locked -- -D warnings`
    sauber, auch mit eingehängten Review-Tests.
- **Tests** (1.97.0, Debug): `tessera-fx` 300 bestanden, 32 ignoriert (ohne meine Tests), darunter
  `review_p11a5` (2 Tests).
- **Eigene Tests** (`review-tests/phase-11-attempt-6.rs`, danach aus der Crate entfernt):
  - `ok_p11a6_early_leds_come_back_before_the_scan`: grün (je 3 Pläne);
  - `ok_p11a6_no_plan_before_the_scan_without_early_leds`: grün (0 Pläne vor dem Scan).
- **Nicht ausgeführt:**
  - Prüfung mit `--target x86_64-pc-windows-gnu` (Ziel nicht installiert);
  - keine Tessera-Programme, kein `tesserac`.

## Nur an echter Hardware prüfbar

- Anmelden mit abwesendem NAS: LEDs sofort mit dem Built-in; ausgeschaltet in den Einstellungen
  vor dem Scan gehen sie wirklich aus.
- Weiter aus Versuch 1 bis 5: Gerätverlust mit laufendem Video, HEVC/VP9/AV1, HDR, gemischte DPI.

# Review Phase 11 – Wallpaper-Canvas über alle Monitore, Bild- und Video-Hintergründe (Versuch 5, Nachprüfung)
**Note: 9.2 / 10** — BESTANDEN (Schwelle 8.5)

## Gegenstand und geprüfter Stand

Nachgeprüft wird die Korrektur von P11v4-N1 aus Versuch 4 in `44af23c` (Stand `dev` auf
`b04f01f`):

- **P11v4-N1:** Vor dem ersten Paket-Scan plant der Dienst die LEDs allein, wenn sie kein Paket
  des Nutzers brauchen: `source = "screen"` oder ein eingebauter Effekt
  (`Service::emit_before_scan`, `service.rs:1121-1163`). Die Programme der Built-ins sind von
  Anfang an bekannt (`offload::builtin_programs`, `offload.rs:158-172`; `service.rs:379`). Ein
  gleichnamiges Nutzerpaket ersetzt den Built-in, wenn der Scan kommt (`apply_scan`,
  `service.rs:663-680`). Ein eigener Effekt und `source = "wallpaper"` warten auf den Scan, die
  Wallpaper auch.
- **Kleinigkeiten aus Versuch 4:**
  - Eine Anfrage, die die Maschinenrichtlinie ablehnt, wartet nicht mehr auf den Scan
    (`service.rs:491-494`).
  - `wallpaper set` sagt vor dem ersten Scan „it appears once the package directories are
    scanned“ (`service.rs:1443-1446`).
  - Doku: CHANGELOG und `wallpapers.md:891-899` nennen die LEDs, `fx effects` und das Warten der
    Listen bis 2 s.

Kriterien und Gewichte sind die aus Versuch 1 bis 4. Am Produktcode habe ich nichts geändert.
Meine Tests liegen in `review-tests/phase-11-attempt-5.rs` (vorübergehend als
`crates/fx/tests/review_p11a5.rs`, Controller und Service über die öffentliche API, erster Scan
über eine Sperre in der Suchfunktion angehalten).

**Ergebnis:** P11v4-N1 ist behoben, die Kleinigkeiten auch.

- Mit einem eingebauten Effekt kommt der erste Plan mit LEDs, während der Scan aussteht.
- Der Wechsel auf das Nutzerpaket nach dem Scan ist frei von Wettläufen.
- Die LEDs starten beim Scan nicht neu, wenn das Programm gleich bleibt.
- Die Wallpaper warten weiter auf den Scan: kein Surface, keine Fensterkonfiguration.

Neu ist ein niedriger Befund: Eine Konfiguration, die **vor** dem ersten Scan geladen wird und
die frühen LEDs abschaltet oder auf eine wartende Quelle stellt, erreicht den Renderer nicht. Der
Built-in läuft dann bis zum Scan weiter (P11v5-N1).

### Was gut gelungen ist

- **Kein Neustart der LEDs beim Scan** (`service.rs:663-680`, `render.rs:1343-1395`):
  - `rgb_canvas` legt das Programm des Built-ins vor dem Scan in `programs` ab.
  - `apply_scan` ersetzt es nur, wenn sich der Hash ändert. Ohne gleichnamiges Nutzerpaket bleibt
    es dasselbe `Arc` (der übernommene Test prüft `Arc::ptr_eq`).
  - Der Renderer vergleicht die RGB-Konfiguration per Zeiger oder Wert. Bei gleichem
    `RgbConfig` ruft er weder `update_config` noch einen neuen `DeviceManager` auf. Der
    vollständige Plan nach dem Scan fügt also nur Surfaces hinzu.
- **Nutzerpaket mit dem Namen eines Built-ins:**
  - Nach dem Scan liefert `build_program` das Programm des Nutzers mit anderem Hash.
  - `resolve_params` liest dann das Manifest des Nutzers (`self.effects` kommt aus dem Scan).
  - Der nächste Plan trägt beides zusammen. Der übernommene Test
    `ok_a_user_effect_replaces_the_built_in_of_its_name_after_the_scan` deckt das ab.
  - Zwischen Scan und Plan gibt es keinen Zustand, in dem das Programm des Nutzers mit den
    Parametern des Built-ins geplant würde: Beides geschieht im selben `handle`-Aufruf des
    Controllers.
- **Die Wallpaper warten wirklich:**
  - `emit_before_scan` setzt `surfaces: Vec::new()` und gibt keine `WindowConfig` aus.
  - Mein Test zählt 0 Fensterkonfigurationen vor dem Scan und eine danach.
  - Die UI legt ohne Konfiguration keine Fenster an, der Desktop behält sein Bild.
- **Pausenregeln gelten auch früh:** `emit_before_scan` nutzt `pause_decision()` und
  `rgb_canvas()`. Gesperrte Sitzung, Bildschirm aus und Standby schalten die frühen LEDs also aus
  (`rgb_off`), wie nach dem Scan.
- **Neuladen innerhalb der frühen Quellen wirkt sofort:** Ein Wechsel von `rainbow` über
  `breathing` auf `wave` vor dem Scan ergibt sofort den neuen Plan, und `wave` bleibt nach dem
  Scan (mein Test).
- **Richtlinie:** `scan_for` prüft mit `locked_setting_among` und `settings_changed_by` dieselbe
  Regel, die auch `request` anwendet. Listen ändern keine Einstellung und warten weiter.

## Kriterien und Gewichte

Wie in Versuch 1 bis 4.

| Kriterium | Gewicht | Teilnote | Begründung |
|---|---|---|---|
| Korrektheit der Leinwand (Nahtlosigkeit) | 20 % | 9.3 | Unverändert, Shader nicht berührt. |
| Robustheit Bild/Video | 15 % | 9.2 | **Behoben:** P11v4-N1, die LEDs warten nicht mehr auf einen Scan, den sie nicht brauchen. **Neu:** P11v5-N1, ein Neuladen vor dem Scan erreicht die frühen LEDs nicht, wenn es sie abschaltet oder auf eine wartende Quelle stellt. |
| Kompatibilität | 10 % | 9.2 | Unverändert. `builtin_programs` ist neu öffentlich, sonst keine Änderung der API. |
| Performance / geringe Last | 15 % | 9.3 | Unverändert. `builtin_programs` erzeugt beim Start 13 Programme ohne Dateizugriff. |
| Feature-Vollständigkeit | 15 % | 9.2 | **Besser:** Mit Built-in oder `screen` leuchten die LEDs auch bei einem Paketverzeichnis auf einem abwesenden Laufwerk sofort. |
| Testqualität & Abdeckung | 10 % | 9.2 | **Gut:** <ul><li>Meine Tests aus Versuch 4 übernommen.</li><li>Neu: früher Plan, kein Neustart (`Arc::ptr_eq`), `screen`, eigener Effekt und `wallpaper` warten, Ersetzung durch ein gleichnamiges Nutzerpaket.</li><li>Unit-Test zur Richtlinie und zur Antwort von `wallpaper set`.</li></ul> **Lücke:** Ein Neuladen vor dem Scan ist nicht geprüft (P11v5-N1). |
| Codequalität & Sicherheit | 5 % | 9.2 | **Klar:** `emit_before_scan` mit Doku, die Entscheidung `early` in einem `match`. **Kleinigkeit:** Die Planbildung (`RenderPlan`, `RgbPlan`, `emitted`) ist aus `emit` dupliziert; P11v5-N1 kommt genau aus dieser Abzweigung. |
| Dokumentation | 10 % | 9.3 | **Korrigiert:** CHANGELOG und `wallpapers.md:891-899` nennen die LEDs, `fx effects` und das Warten der Listen bis 2 s. Genau und knapp. |

**Rechnung:**
0.20 × 9.3 + 0.15 × 9.2 + 0.10 × 9.2 + 0.15 × 9.3 + 0.15 × 9.2 + 0.10 × 9.2 + 0.05 × 9.2 + 0.10 × 9.3
= 1.860 + 1.380 + 0.920 + 1.395 + 1.380 + 0.920 + 0.460 + 0.930 = **9.245 ≈ 9.2**

## Status früherer Befunde

| Befund | Status | Nachweis |
|---|---|---|
| P11v4-N1: LEDs und Built-ins warten auf den ersten vollständigen Scan | **BEHOBEN** (Rest: P11v5-N1) | <ul><li>`service.rs:379, 1121-1169`, `offload.rs:158-172`.</li><li>Tests `ok_p11v4_n1_the_leds_do_not_wait_for_the_package_scan`, `ok_an_effect_of_the_user_waits_for_the_scan`, `ok_a_user_effect_replaces_the_built_in_of_its_name_after_the_scan` (`crates/fx/tests/review_p11a4.rs:448-522`) grün.</li><li>Mein Test `ok_p11a5_early_leds_follow_a_reload_and_the_wallpaper_waits` grün.</li></ul> |
| Kleinigkeit: `wallpaper set` meldet vor dem ersten Scan „showing …“ | **BEHOBEN** | `service.rs:1443-1446`; Unit-Test `only_requests_that_can_use_a_scan_wait_for_it` (`service/tests.rs:1203`). |
| Kleinigkeit: von der Richtlinie abgelehnte Anfrage wartet auf den Scan | **BEHOBEN** | `service.rs:491-494`; derselbe Unit-Test. |
| Doku: `fx effects` im CHANGELOG, Warten der Listen in `wallpapers.md`, „auch RGB wartet“ | **BEHOBEN** | `CHANGELOG.md:82-88`, `wallpapers.md:891-899`. |
| Reihenfolge gegenüber anderen Anfragen (Beobachtung aus Versuch 4) | unverändert, ohne Befund | Ein einzelner Client wartet je Aufruf auf die Antwort. |

## Neue Befunde

### Kritisch, Hoch, Mittel
Keine gefunden.

### P11v5-N1 (Niedrig, Test rot): Ein Neuladen vor dem ersten Scan stoppt die frühen LEDs nicht

**Ursache:**

- `emit_before_scan` (`crates/fx/src/service.rs:1127-1139`) gibt nur dann einen Plan aus, wenn
  die LEDs früh starten dürfen (`early`).
- Sonst kehrt es ohne Plan zurück. `self.emitted.plan` behält den früheren Plan mit dem
  Built-in, und der Renderer bekommt nichts Neues.
- Nach dem Scan bildet `emit` den Plan vollständig, deshalb betrifft es nur die Zeit davor.

**Gemessen** (`bug_p11a5_a_reload_before_the_scan_does_not_stop_the_early_leds`, rot): Start mit
`effect = "rainbow"`, Scan angehalten, dann `ControlEvent::ConfigLoaded` mit einer der
folgenden Konfigurationen. In allen vier Fällen ist nach 500 ms der letzte Plan weiter der mit
`rainbow` (ein Plan insgesamt):

- `rgb.enabled = false`;
- `source = "off"`;
- ein eigener Effekt (`effect = "mine"`);
- `source = "wallpaper"`.

**Folge:** Liegt ein Paketverzeichnis auf einem abwesenden Laufwerk, gilt nach dem Anmelden
etwa 20 s lang:

- Schaltet der Nutzer die LEDs in den Einstellungen aus, laufen sie mit dem Built-in weiter, bis
  der Scan kommt.
- Wählt er einen eigenen Effekt, läuft bis dahin der alte Built-in.

Danach stimmt alles. Vor `44af23c` gab es in dieser Zeit gar keinen Plan, das Ausschalten konnte
also nicht „hängen bleiben“.

**Korrektur:**

- Wenn früh nichts geplant werden darf, aber schon ein früher Plan ausgegeben wurde: einen Plan
  ohne RGB (`rgb: None`, bei `enabled = false`) oder mit `canvas: None` ausgeben. Das schaltet
  die LEDs aus, bis der Scan den richtigen Plan bringt.
- Einfacher: in `emit_before_scan` statt `return out` den RGB-Teil als „aus“ planen, sobald
  `self.emitted.plan` gesetzt ist.
- Dazu ein Test wie meiner.

**Bewertung:** Niedrig. Nur vor dem ersten Scan, nur mit abwesendem Paketverzeichnis, und es
heilt sich mit dem Scan.

### Beobachtungen ohne Befund

- **Antwort von `wallpaper set` nach 2 s ohne Scan:** Der Zusatz erscheint nur, wenn der Scan
  bis dahin nicht kam. Kommt er innerhalb der 2 s, bleibt die Antwort ohne Zusatz. Das ist
  richtig, denn dann wird das Wallpaper gezeigt.
- **Ersetzung durch ein gleichnamiges Nutzerpaket:** Der Renderer übersetzt das neue Programm.
  Was die LEDs währenddessen zeigen, hängt wie bei jedem Effektwechsel vom Renderer ab. Am
  echten Rechner nicht geprüft.

## Testlauf

- **Arbeitskopie:** eigener Worktree, `git reset --hard dev` auf `b04f01f`. Am Ende
  `cargo clean`.
- **Formatierung und Clippy:**
  - `cargo +1.97.0 fmt --all -- --check` sauber;
  - `cargo +1.97.0 clippy -p tessera-fx -p tessera-rgb -p tessera-config --all-targets --locked
    -- -D warnings` sauber, auch mit eingehängten Review-Tests.
- **Tests** (1.97.0), alle grün:
  - `tessera-fx` (Release): 298 bestanden, 32 ignoriert (Lib und Integrationstests);
  - `tessera-config`: alle bestanden.
- **Eigene Tests** (`review-tests/phase-11-attempt-5.rs`, Release, danach aus der Crate
  entfernt):
  - `ok_p11a5_early_leds_follow_a_reload_and_the_wallpaper_waits`: grün (4 Pläne, 0
    Fensterkonfigurationen vor dem Scan, 1 danach);
  - `bug_p11a5_a_reload_before_the_scan_does_not_stop_the_early_leds`: **rot** (P11v5-N1).
- **Nicht ausgeführt:** Prüfung mit `--target x86_64-pc-windows-gnu` (Ziel nicht installiert).
- **Code-Lektüre:**
  - Diff von `44af23c`;
  - im Kontext `Service::emit/rgb_canvas/program/build_program/apply_scan/scan_for`,
    `offload::scan_packages`;
  - im Renderer `apply_plan/apply_rgb`.

## Nur an echter Hardware prüfbar

Ich habe kein Tessera-Programm gestartet und nicht mit dem laufenden Tessera gesprochen. Offen:

- **Anmelden mit abwesendem NAS:** Leuchten die LEDs sofort mit dem Built-in? Bleibt der Desktop
  beim Windows-Hintergrund, bis der Scan kommt?
- Weiter aus Versuch 1 bis 4: Gerätverlust mit laufendem Video, HEVC/VP9/AV1, HDR, gemischte DPI.

## Priorisierte Korrekturliste

1. **P11v5-N1:** Vor dem Scan die LEDs abschalten, wenn sie nicht mehr früh laufen dürfen, aber
   schon ein früher Plan ausgegeben wurde. Dazu ein Test.

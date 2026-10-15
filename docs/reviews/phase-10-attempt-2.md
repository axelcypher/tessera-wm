# Review Phase 10 – Desktop-Icons (Versuch 2)
**Note: 8.8 / 10** — BESTANDEN (Schwelle 8.5)

## Zusammenfassung

Geprüft wurden die Korrekturen zu Versuch 1 (8.0, nicht bestanden): Commit `14643b5` auf `dev`,
Stand `a3de046`. Kriterien und Gewichte sind die von Versuch 1. Am Produktcode habe ich nichts
geändert. Meine Tests liegen in `review-tests/phase-10-attempt-2.rs`.

**Wunsch des Auftraggebers und Ergebnis:**

| Wunsch | Ergebnis |
|---|---|
| 1. Deckkraft einstellbar | Erfüllt (API-seitig), wie in Versuch 1. Neu: Die Doku sagt jetzt ehrlich, dass die sichtbare Wirkung nicht unter Windows erprobt ist. Sie nennt die Wege zurück (`opacity = 100`, `show-desktop-icons`, `tesserac stop`, Tabelle entfernen). Die Testmatrix auf echten Systemen steht weiter aus (offener Punkt, kein Befund). |
| 2. Aus-/Einblenden per Befehl oder Hotkey, ohne die Shell-Einstellung zu ändern | Erfüllt. `HideIcons` wird nur gelesen; neu wird auch die Richtlinie `NoDesktop` (HKCU und HKLM) respektiert. Die Knöpfe im Einstellungs-Tab sind bei Policy-Sperre deaktiviert. |
| 3. Auto-Hide nach N s ohne Mausaktivität über dem Desktop; zurück bei Maus auf dem sichtbaren Desktop, Klick oder Win+D | **Erfüllt.** Der Fokus auf dem Desktop zählt einmal als Aktivität und hält die Icons nicht mehr; auf leeren Arbeitsbereichen blenden sie nach der Verzögerung aus (Manager-Test mit `focus-workspace`). Maus, Klick und Win+D holen sie zurück. Kleinere Abweichungen: P10v2-N2 (bei fokussiertem Desktop zählt auch Eingabe anderswo) und P10v2-N3 (Flackern bei 1 s Verzögerung). |
| Harte Grenze: nichts in den Explorer laden | Eingehalten. Nur Fensteraufrufe aus Tessera; das Raw Input entfällt ganz, statt dessen `GetLastInputInfo` im eigenen Prozess. Registry nur lesend. |

**Was gut gelungen ist:**

- **P10-H1 sauber gelöst.** `foreground` zählt den Desktop-Fokus nur noch als Aktivität
  (`desktop_icons.rs:209-214`). `auto_hide_armed` (`:358`) kennt keine Fokus-Sperre mehr. Meine
  beiden Bug-Tests aus Versuch 1 sind in die Suites übernommen und grün.
- **Ein Worker, der das Fenster ansieht statt seines Caches** (`win/icons.rs`):
  - Jeder Look wird gegen Stil, Alpha und `WS_VISIBLE` des echten Fensters verglichen.
  - Die Ansicht wird über Handle und Prozess-ID wiedererkannt (`:192-218`). Nur eine neue Ansicht
    wird als `Found` gemeldet und vom Manager aus „normal“ eingeblendet.
  - `TaskbarCreated` ohne Neustart sendet nur den aktuellen Look erneut. Versteckte Icons blitzen
    nicht mehr auf (Test `taskbar_created_does_not_show_hidden_icons`).
- **Wiederherstellung präzise.** `{layered, hidden}` wird vor jeder Änderung vereinigt
  geschrieben; das alte `true` wird weiter gelesen (Daemon und CLI). `restore_icon_view` entfernt
  nur eine Alpha-Ebene (keinen Colour-Key) und zeigt nur, wenn weder `HideIcons` noch `NoDesktop`
  gilt. Beim Stopp bleibt die Schnittmenge aus Liste und dem, was der Worker nicht rückgängig
  machen konnte. Mein Zufallstest auf Manager-Ebene bestätigt: Jeder ausgegebene Look ist vorher
  in der Liste, und ein sauberer Stopp hinterlässt nichts.
- **Last.** Kein Raw Input mehr: ein 250-ms-Timer, pro Tick ein `GetLastInputInfo`. Cursor,
  Fenster unter dem Cursor und Vordergrund werden nur nach Eingabe gelesen. Die Maus-Report-Rate
  ist egal. Der Timer läuft nur, solange Auto-Hide beobachtet: nicht bei Befehls-Versteckt, Pause,
  Vollbild oder gesperrter Sitzung. Bei hängendem Explorer wartet nur der letzte Look
  (`StyleQueue::submit_latest`, mit Test, der den Reset davor erhält).
- **Doku ehrlich und vollständig.** Abschnitt „Not tried on Windows yet“, Fehlersuche-Zeile,
  „Resource use“, das Verhalten auf leeren Arbeitsbereichen, Keep-Awake-Werkzeuge, die
  Wiederholungen und die Shell-Einstellung stehen in `daemon.md`. `configuration.md`,
  `settings.md`, `ipc.md`, Schema und CHANGELOG sind nachgezogen. Die unbelegte Aussage zum raised
  desktop ist gestrichen.
- **Prüfungen grün:** fmt, Clippy (Linux und `x86_64-pc-windows-gnu`) und die Tests aller sieben
  Crates.

**Was gefunden wurde:** keine hohen oder mittleren Befunde, vier niedrige.

- **P10v2-N1:** Eine Statusabfrage kurz nach einem Explorer-Neustart hält die neue, normale
  Ansicht für „von der Shell gezeigt“ und verwirft das Verstecken.
- **P10v2-N2:** Bei fokussiertem Desktop zählt jede Eingabe ohne Mausbewegung als Aktivität, auch
  das Mausrad über Fenstern auf einem anderen Monitor, Tessera-Hotkeys und Keep-Awake-Tasten.
- **P10v2-N3:** Bei der kleinsten Verzögerung (1 s) blenden die Icons aus und wieder ein, während
  die Maus über den Desktop fährt (Meldeintervall ≈ Verzögerung).
- **P10v2-N4:** Kleinigkeiten in Doku, Einstellungs-Tab und Code.

## Bewertung nach Kriterien

| Kriterium | Gewicht | Teilnote | Begründung |
|---|---|---|---|
| Korrektheit & Robustheit | 35 % | 8.7 | **Gut gelöst:** <ul><li>H1 und N1–N6 behoben.</li><li>Der Worker vergleicht mit dem echten Fenster und erkennt neue Ansichten an Handle und PID.</li><li>Ein Verstecken nach gepostetem Zeigen wird immer gepostet.</li><li>Die Recovery nimmt nur Tesseras Änderungen zurück und beachtet `HideIcons` und `NoDesktop`.</li><li>Zufallstests: Zustandsmaschine (übernommen) und Manager (neu): Liste vor Änderung, Deadlines in der Zukunft, sauberer Stopp.</li></ul> **Abzüge:** <ul><li>P10v2-N1: Rennen zwischen Neustart und Statusabfrage (bestätigt, enges Fenster).</li><li>P10v2-N3: Flackern bei 1 s Verzögerung (bestätigt in der Logik).</li><li>P10v2-N2: Eingabe außerhalb des Desktops zählt.</li><li>Die sichtbare Wirkung der Ebene unter Windows ist weiter unbelegt (jetzt dokumentiert).</li></ul> |
| Feature-Vollständigkeit | 20 % | 8.8 | <ul><li>Alle drei Wünsche erfüllt, auch auf leeren Arbeitsbereichen.</li><li>Einstellungs-Tab mit Statuszeile und Policy-Sperre, CLI, IPC, Schema.</li><li>Bleibt: Mit einer Vollbild-App auf einem Monitor holt die Maus allein die Icons auf dem anderen nicht zurück (dokumentiert).</li><li>Die Statuszeile ist eine Momentaufnahme (P10v2-N4).</li><li>Die Definition von Aktivität ist breiter als „Maus über dem Desktop“ (P10v2-N2).</li></ul> |
| Testqualität & Abdeckung | 15 % | 8.7 | **Vorhanden:** <ul><li>18 Tests der Zustandsmaschine (mit dem übernommenen Zufallstest).</li><li>19 Manager-Tests, je einer pro Befund: leerer Arbeitsbereich, Wiederholungen, `TaskbarCreated`, Shell-Anzeige, Start-Vordergrund, Recovery-Format.</li><li>`submit_latest`, Recovery-Formate, CLI-Lesen beider Formate, Render- und Statuszeilen-Tests des Tabs.</li></ul> **Lücken:** <ul><li>`IconView` (Handle/PID, `show_posted`, Fallback-Prüfungen) und `desktop_look` sind nur unter Windows prüfbar und ohne Test.</li><li>Die Entscheidungslogik von `desktop_look` (bewegt / über dem Desktop / fokussiert) ist nicht als reine Funktion herausgelöst und testbar.</li><li>Kein Test für eine Statusabfrage während eines Neustarts (P10v2-N1).</li></ul> |
| Performance / geringe Last | 10 % | 9.2 | **Gut:** <ul><li>Raw Input ersetzt durch einen 4-Hz-Timer mit einem Systemaufruf pro Tick.</li><li>Arbeit nur nach Eingabe; Meldungen an den Manager ≤ 1/s.</li><li>Timer aus bei Befehls-Versteckt, Pause, Vollbild, Sperre.</li><li>Nur der letzte Look wartet.</li></ul> **Rest:** <ul><li>Der Timer läuft auch, wenn sich sichtbar nichts ändern kann: Desktop vollständig von gekachelten Fenstern bedeckt, Bildschirm aus ohne Sperre. 4 Weckrufe/s, dokumentiert und vertretbar.</li></ul> |
| Codequalität | 10 % | 8.9 | <ul><li>Klare Schichten, `SAFETY`-Kommentare, Clippy auf beiden Zielen sauber.</li><li>Toter Code entfernt; das Entfernen der Ebene steht nur noch in `common` (`remove_layering`).</li></ul> **Kleinigkeiten (P10v2-N4):** <ul><li>Drei Darstellungen derselben Änderungen: `IconChanges` (common), `IconsRecord`/`IconsRecordFile` (daemon) und das JSON-Lesen von Hand in der CLI.</li><li>`reset` setzt `show_posted` auch, wenn nur die Ebene entfernt wurde.</li></ul> |
| Dokumentation | 10 % | 8.9 | **Ehrlich und genau:** <ul><li>Nicht erprobte Deckkraft, Wege zurück, Grenzen der Prüfungen.</li><li>Auto-Hide-Regeln, leere Arbeitsbereiche, Keep-Awake-Werkzeuge.</li><li>Ressourcen, Wiederholungen „one attempt per interval“, Recovery-Semantik, `ipc.md` „asked for last“.</li></ul> **Reste (P10v2-N4):** <ul><li>README: „faded out while the mouse is elsewhere“.</li><li>`settings.md`: Die Statuszeile „shows what the running Tessera does“, ist aber eine Momentaufnahme.</li><li>Eine CHANGELOG-Zeile mit 154 Zeichen.</li><li>Kein Hinweis auf das Flackern bei Verzögerungen um 1 s.</li></ul> |

**Rechnung:**
0.35 × 8.7 + 0.20 × 8.8 + 0.15 × 8.7 + 0.10 × 9.2 + 0.10 × 8.9 + 0.10 × 8.9
= 3.045 + 1.760 + 1.305 + 0.920 + 0.890 + 0.890 = **8.810 ≈ 8.8**

## Status früherer Befunde

| Befund | Status | Beleg |
|---|---|---|
| **P10-H1** (Hoch): Fokus auf dem Desktop setzt Auto-Hide aus | **Behoben** | <ul><li>`desktop_icons.rs:209-214`: Desktop-Fokus ruft nur `activity`.</li><li>`:358`: `auto_hide_armed` ohne Fokus-Bedingung.</li><li>Tasten bei fokussiertem Desktop: `win/ui.rs:679` (`desktop_focused()` für Eingabe ohne Bewegung), nur gelesen.</li><li>Tests: `the_desktop_getting_the_focus_is_activity_and_does_not_hold_the_icons`, `a_focused_desktop_keeps_the_delay_running`, `auto_hide_fades_the_icons_on_an_empty_workspace` (`focus-workspace 1` → `FocusDesktop` → Progman aktiv → nach 2 s versteckt), `auto_hide_follows_the_desktop_focus_and_the_mouse`.</li></ul> |
| **P10-M1** (Mittel): Wirkung nur über API geprüft, Doku zu weit | **Behoben** (Doku und zusätzliche Prüfung); Testmatrix offen | <ul><li>`daemon.md:143-155` „Not tried on Windows yet“, mit drei Wegen zurück.</li><li>`:156-162`: Die Prüfungen lesen nur Attribute.</li><li>Fehlersuche-Zeile `:358`.</li><li>Dazu `configuration.md`, CHANGELOG und der Hinweis im Tab.</li><li>Neue Prüfung `icons.rs:236/256`: Eine vorher gezeigte Ansicht muss nach dem Schichten weiter sichtbar sein und eine Fläche haben, sonst Fallback.</li><li>Diese Prüfung erkennt Kompositionsfehler kaum; die Doku sagt das selbst.</li><li>Die Testmatrix (10, 11 23H2, 11 24H2; Live-Wallpaper; Klick, Drag & Drop, Auswahl) ist nicht ausgeführt. Sie bleibt ein offener Punkt vor dem Release, wie die Hardware-Prüfungen der Phasen 5 und 9.</li></ul> |
| **P10-N1**: Ein Fade verbraucht alle Wiederholungen | **Behoben** | <ul><li>`manager.rs:1730-1743`: Ein neuer Versuch wird nur geplant, wenn keiner aussteht; die Warnung kommt einmal.</li><li>Test `a_start_up_fade_leaves_the_retries_for_a_missing_icon_view`: 10 Versuche im 2-s-Abstand.</li><li>Mein Test `ok_attempts_after_taskbar_created_are_spaced` zeigt dasselbe nach `TaskbarCreated` mit einem Fade dazwischen.</li></ul> |
| **P10-N2**: `TaskbarCreated` zeigt versteckte Icons kurz | **Behoben** | <ul><li>`manager.rs:799-809`: nur `resend`.</li><li>`icons.rs:192-218`: Handle und PID werden gemerkt; nur eine neue Ansicht wird `Found` und nicht verändert.</li><li>`desktop_icons.rs:235` `new_view` fadet von „normal“.</li><li>Tests `taskbar_created_does_not_show_hidden_icons`, `a_new_icon_view_fades_in_from_normal`; mein `ok_a_restart_without_a_query_hides_the_new_view`.</li><li>Rest: P10v2-N1.</li></ul> |
| **P10-N3**: Erneutes Anwenden prüft den Cache | **Behoben** | <ul><li>`icons.rs:142-145`: Der Merker `layered` fällt, wenn der Explorer den Stil zurückgesetzt hat.</li><li>`:248`: Alpha wird gegen `GetLayeredWindowAttributes` verglichen.</li><li>`:305-313`: Verstecken prüft `WS_VISIBLE`.</li><li>Von der Shell wieder gezeigte Icons: `manager.rs:1766-1781` (`observe_icons`, frühestens 2 s nach dem Verstecken) und `desktop_icons.rs:245` (`shown_by_shell`).</li><li>Test `icons_the_shell_showed_again_count_as_shown`.</li><li>Rest: P10v2-N1.</li></ul> |
| **P10-N4**: Recovery grob | **Behoben** | <ul><li>`recovery.rs:56-101`: `{layered, hidden}`, `true` liest als beides.</li><li>`manager.rs:1684-1690`: Vereinigung vor der Änderung.</li><li>`:602-605`: Schnittmenge beim Stopp.</li><li>`:1749-1757`: `layered` fällt, wenn der Worker keine Ebene hält.</li><li>`common/desktop.rs:208-240`: nur Alpha-Ebene, Zeigen nur ohne `HideIcons`/`NoDesktop` (`:147-155`, HKCU und HKLM).</li><li>CLI `main.rs:418-428` liest beide Formate (Test).</li><li>Tests `the_recovery_list_records_what_was_changed`, Roundtrip in `recovery.rs`; mein `ok_the_record_follows_the_changes` und der Manager-Zufallstest.</li></ul> |
| **P10-N5**: Verstecken nach gepostetem Zeigen geht verloren | **Behoben** (nur gelesen) | <ul><li>`icons.rs:293-313`: `show_posted` wird nach einem geposteten Zeigen gesetzt.</li><li>`hide` postet dann auch ohne `WS_VISIBLE`.</li><li>Ein überflüssiges `SW_HIDE` bei schon verstecktem Fenster ist harmlos.</li></ul> |
| **P10-N6**: Raw-Input-Last, Stau bei hängendem Explorer | **Behoben** | <ul><li>`ui.rs:579-597`: periodischer `SetTimer` 250 ms statt Raw Input.</li><li>`:670-690`: ein `GetLastInputInfo` pro Tick, der Rest nur nach Eingabe.</li><li>`sync_raw_mouse` nur noch für Fokus-folgt-Maus.</li><li>`worker.rs:277-283` mit `style_queue.rs:41-50`: nur der letzte Look wartet (Test `only_the_latest_of_superseding_commands_waits`).</li><li>Doku `daemon.md:175-184` und `:332-335`.</li></ul> |
| **P10-N7**: Kleinigkeiten | **Behoben** | <ul><li>`changes_icons` entfernt.</li><li>Vordergrund beim Start (`manager.rs:555`, Test `the_foreground_window_at_the_start_counts`).</li><li>`ipc.md` „the look Tessera asked for last“, CLI „requested:“.</li><li>Statuszeile, Grund für gesperrte Knöpfe und Render-/Statuszeilen-Tests im Tab (`settings/src/ui/desktop_icons.rs`).</li></ul> |

## Neue Befunde

### P10v2-N1 (Niedrig, BESTÄTIGT): Statusabfrage nach einem Explorer-Neustart verwirft das Verstecken

- **Ursache:**
  - `observe_icons` (`manager.rs:1766-1781`) liest mit `desktop_icons_look` die Ansicht, die
    `find_icon_view` *jetzt* findet (`win/icons.rs:121-125`). Ob der Worker sie kennt, prüft es
    nicht (Handle/PID aus `IconView::window`).
  - Startet der Explorer neu und kommt `TaskbarCreated` vor der neuen Ansicht, meldet der Worker
    `NotFound`. Der nächste Versuch kommt nach `SHELL_SETTLE_MS` = 3 s; der Schutz
    `ICON_HIDE_SETTLE_MS` endet nach 2 s.
  - Erscheint die neue (sichtbare, normale) Ansicht in dieser Zeit und fragt jemand den Status ab
    (`tesserac desktop-icons`, Betreten der Wallpaper-Seite in der Einstellungsanwendung), hält
    `shown_by_shell` sie für „vom Nutzer per Windows-Einstellung gezeigt“. Es setzt
    `hidden = false`.
  - Dasselbe gilt ohne Zeitgrenze, wenn die Ansicht erst nach den zehn Versuchen erscheint.
- **Folge:** Die Icons bleiben nach dem Neustart sichtbar, obwohl `hidden = true` konfiguriert
  oder per Befehl versteckt war. Ein Reload stellt es nur her, wenn sich `hidden` ändert.
  - Befehle sind unkritisch: Ein Toggle versteckt dann das, was man sieht.
  - Das Fenster ist eng (etwa 1 s nach `TaskbarCreated`), daher Niedrig.
- **Bestätigt:** `bug_a_status_query_after_an_explorer_restart_drops_the_hiding`. Der Status ist
  danach `hidden: false, visible: true`. Ohne Abfrage wird die neue Ansicht korrekt versteckt
  (`ok_a_restart_without_a_query_hides_the_new_view`).
- **Korrektur:** `observe_icons` nur gegen die Ansicht laufen lassen, die der Worker kennt. Dazu
  Handle und PID der bekannten Ansicht neben den `CHANGED_*`-Bits veröffentlichen und in
  `current_look` vergleichen. Oder einfacher: nicht beobachten, solange ein
  `DesktopIconsRetry` aussteht oder `problem` „not found“ meldet.

### P10v2-N2 (Niedrig, Logik): Bei fokussiertem Desktop zählt jede Eingabe ohne Mausbewegung

- **Ursache:** `win/ui.rs:679`: `let active = if moved { over } else { desktop_focused() };`.
  Ohne Cursorbewegung zählt jede Eingabe, sobald der Desktop den Fokus hat. Wo der Cursor steht,
  spielt keine Rolle. Den Desktop fokussiert Tessera selbst auf jedem leeren Arbeitsbereich.
- **Folgen:**
  - Leerer Arbeitsbereich auf Monitor A, Leser auf Monitor B scrollt mit dem Mausrad in einem
    nicht fokussierten Fenster (Windows scrollt inaktive Fenster unter dem Cursor): Die Icons auf
    A blenden nie aus, solange er scrollt.
  - Tessera-Hotkeys auf einem leeren Arbeitsbereich (eine App starten, den Arbeitsbereich
    wechseln) und Klicks auf die nicht aktivierende Leiste blenden die Icons kurz ein.
  - Keep-Awake-Werkzeuge, die Tasten senden (z. B. F15 alle 59 s), holen die Icons auf einem
    leeren Arbeitsbereich regelmäßig zurück.
  - Der Wunsch lautet „ohne **Mausaktivität über dem Desktop**“.
- **Doku:** `daemon.md:170-172` nennt Rad, Klick und Keep-Awake „while the desktop has the
  focus“. Dass das auch über anderen Fenstern und Monitoren gilt, steht dort nicht.
- **Korrektur (Vorschlag):** Eingabe ohne Bewegung nur zählen, wenn der Desktop fokussiert ist
  **und** der Cursor nicht über einem anderen Top-Level-Fenster steht (`over` oder kein Fenster).
  Tippen auf dem Desktop bei Cursor über einem fremden Fenster zählte dann nicht; das ist
  vertretbar. Die Doku entsprechend ergänzen.

### P10v2-N3 (Niedrig, BESTÄTIGT in der Logik): Bei 1 s Verzögerung flackern die Icons, während die Maus über den Desktop fährt

- **Ursache:**
  - Der UI-Thread meldet Aktivität bei anhaltender Bewegung höchstens alle `DESKTOP_REPORT_MS` =
    1000 ms, und zwar an seinen 250-ms-Ticks (`ui.rs:66-69`, `:684-689`). Der Abstand beträgt
    also 1000 ms oder, wenn vier Timer-Intervalle knapp unter einer Sekunde liegen, 1250 ms.
    Dazu kommt die Laufzeit bis zum Manager.
  - Die kleinste erlaubte Verzögerung ist 1 s (`config/src/desktop_icons.rs:15`; der
    Schieberegler im Tab beginnt dort).
- **Folge:** Die Verzögerung läuft zwischen zwei Meldungen ab. Die Icons faden aus (bei 1250 ms
  vollständig, `SW_HIDE`) und sofort wieder ein, und das jede Sekunde, solange die Maus über dem
  Desktop bewegt wird. Ab etwa 1.3 s Verzögerung tritt es nicht auf.
- **Bestätigt:** `bug_a_one_second_delay_fades_out_while_the_mouse_moves_over_the_desktop`:
  Meldungen alle 1250 ms ergeben in 10 s 150 Looks mit Alpha < 255, davon acht `HIDDEN`. Mit 2 s
  Verzögerung bleiben die Icons stehen (`ok_a_two_second_delay_holds_while_the_mouse_moves_over_the_desktop`).
- **Korrektur:** Das Meldeintervall unter die kleinste Verzögerung legen (z. B. 500 ms, das
  bleibt ≤ 2 Weckrufe/s für den Manager). Oder die Untergrenze von `auto_hide_delay` auf 2 s
  heben.

### P10v2-N4 (Niedrig, Doku/Code): Kleinigkeiten

- **README** (`README.md:39-41`): „faded out while the mouse is elsewhere“. Die Icons blenden nach
  der Verzögerung ohne Aktivität aus, auch wenn die Maus ruhig auf dem Desktop steht.
- **Statuszeile des Tabs:**
  - Sie wird nur beim Betreten der Seite, nach dem Start des Daemons und nach den eigenen Knöpfen
    abgefragt (`settings/src/ui/mod.rs:275`, `:307`, `:932`). Nach dem Speichern, nach Auto-Hide
    oder nach einem Hotkey bleibt sie alt.
  - `settings.md:185-187` sagt dagegen „shows what the running Tessera does with the icons“.
- **CHANGELOG:** Zeile 31 hat 154 Zeichen (sonst ≤ 100).
- **Code:**
  - Dieselbe Information steht dreimal: `IconChanges` (common), `IconsRecord`/`IconsRecordFile`
    (`recovery.rs:56-101`) und das Lesen von Hand in der CLI (`cli/src/main.rs:418-428`). Serde
    auf `IconChanges` in `common` würde beides ersetzen.
  - `IconView::reset` (`win/icons.rs:174`) setzt `show_posted` auch, wenn `Restored` nur die
    Ebene betraf (harmlos: höchstens ein überflüssiges `SW_HIDE`).

## Priorisierte Korrekturliste

1. **P10v2-N3:** Meldeintervall < kleinste Verzögerung (oder Untergrenze 2 s). Den Bug-Test
   übernehmen.
2. **P10v2-N1:** `observe_icons` nur gegen die vom Worker bekannte Ansicht (Handle/PID), oder
   nicht während ausstehender Suche. Den Bug-Test übernehmen.
3. **P10v2-N2:** Eingabe ohne Bewegung nur zählen, wenn der Cursor nicht über einem fremden
   Fenster steht; Doku ergänzen.
4. **P10v2-N4:** README-Satz, Statuszeile nach Speichern/Reload und bei Fokus der Seite
   aktualisieren (oder `settings.md` präzisieren), CHANGELOG umbrechen, `IconChanges` mit Serde
   in `common`.
5. **Vor dem Release (aus P10-M1):** die Testmatrix auf echten Systemen (10, 11 23H2, 11 24H2;
   mit und ohne Live-Wallpaper; Klick, Drag & Drop, Auswahl, Umbenennen). Dazu ein Blick auf die
   Weckrufe des 250-ms-Timers mit dem Leistungsmonitor.

## Ausgeführte Prüfungen

- **Arbeitskopie:** `git merge --ff-only dev` (bereits auf `a3de046`). Ein eigenes
  `target`-Verzeichnis mit `CARGO_INCREMENTAL=0` und `CARGO_PROFILE_DEV_DEBUG=0`, am Ende
  gelöscht.
- **Formatierung und Clippy:**
  - `cargo fmt --all -- --check`: sauber.
  - `cargo clippy --workspace --all-targets -- -D warnings`: sauber.
  - `cargo clippy --target x86_64-pc-windows-gnu -p tessera-daemon -p tessera-common -p tessera-cli --all-targets -- -D warnings`:
    sauber.
- **Tests:**
  `PROPTEST_CASES=300 cargo test -p tessera-core -p tessera-config -p tessera-common -p tessera-ipc -p tessera-daemon -p tessera-cli -p tessera-settings`
  ist grün:
  - core 254;
  - config 203 + 104 Integrationstests;
  - common 11;
  - ipc 19 + 8;
  - daemon 171 + 17 (davon 18 + 19 zu den Desktop-Icons), mit den Property-Tests in mittlerer
    Größe;
  - cli 20 + 26;
  - settings 154 + 51.

  Die Bless-Tests für Schema, `commands.md` und `cli.md` sind grün; die erzeugten Dateien sind
  also aktuell.
- **Eigene Tests** (`review-tests/phase-10-attempt-2.rs`, vorübergehend als
  `crates/daemon/src/manager/review_p10a2.rs` eingebunden):
  - 5 `ok_*` grün:
    - Neustart ohne Abfrage;
    - Wiederholungen nach `TaskbarCreated`;
    - Recovery-Liste über Befehle, hängenden und sauberen Stopp;
    - 2 s Verzögerung bei bewegter Maus;
    - Zufallstest auf Manager-Ebene, 60 Fälle × 40 Eingaben, über 500 geprüfte Looks: Liste vor
      Änderung, Deadlines in der Zukunft, sauberer Stopp.
  - 2 `bug_*` rot wie erwartet (P10v2-N1, P10v2-N3).
  - Die Datei ist mit `rustfmt` formatiert und clippy-sauber.
- **Code-Lektüre:**
  - der vollständige Diff von `14643b5`;
  - `win/icons.rs` und `common/desktop.rs` vollständig;
  - `win/ui.rs` (Timer, `desktop_look`, `desktop_focused`), `win/worker.rs`, `style_queue.rs`;
  - im Manager Start, Stopp, Notfall, Timer, `drive_icons`, `observe_icons`, `on_icons_report`;
  - `recovery.rs`, CLI (`stop`, beide Formate), der Einstellungs-Tab und seine Abfragezeitpunkte;
  - die Doku in `daemon.md`, `configuration.md`, `ipc.md`, `settings.md`, README und CHANGELOG.
- **Nicht durchgeführt:**
  - Ausführung unter Windows: sichtbare Wirkung der Ebene, `GetLastInputInfo` mit echter
    Eingabe und Keep-Awake-Werkzeugen, Reihenfolge von `TaskbarCreated` und neuer Ansicht beim
    Explorer-Start, tatsächliche Tick-Abstände von `SetTimer`;
  - die Einstellungsanwendung unter Xvfb (nur gelesen, Render-Test vorhanden).
- **Aufräumen:** Die temporäre Testdatei ist entfernt, `manager.rs` ist zurückgesetzt, der
  Produktcode ist unverändert. `target` ist gelöscht.

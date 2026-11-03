# Review Phase 10 – Desktop-Icons (Versuch 1)
**Note: 8.0 / 10** — NICHT BESTANDEN (Schwelle 8.5)

## Zusammenfassung

Geprüft wurde das neue Feature „Desktop-Icons“: Deckkraft, Ein- und Ausblenden per Befehl und
Auto-Hide. Stand: `bdae96c` auf `dev`, mit den Commits `e5d4a2b` (Feature) und `4932f5c`
(Einstellungen, Doku, erneutes Anwenden nach Anzeigeänderungen). Kriterien und Gewichte sind die
der bisherigen Code-Phasen. Am Produktcode habe ich nichts geändert. Meine Tests liegen in
`review-tests/phase-10-attempt-1.rs`.

**Wunsch des Auftraggebers und Ergebnis:**

| Wunsch | Ergebnis |
|---|---|
| 1. Deckkraft einstellbar | Erfüllt (API-seitig): `opacity` 10–100 %, `WS_EX_LAYERED` + `SetLayeredWindowAttributes` auf `SysListView32`, bei 100 % wird die Ebene entfernt. Ob das Ergebnis auf Windows 10, 11 vor 24H2 und 24H2+ sichtbar und richtig aussieht, ist nirgends belegt; die Doku verspricht mehr, als der Fallback erkennen kann (P10-M1). |
| 2. Aus-/Einblenden per Befehl oder Hotkey, ohne die Shell-Einstellung zu ändern | Erfüllt: `toggle-`/`show-`/`hide-desktop-icons`, `ShowWindowAsync`; `HideIcons` wird nur gelesen. Policy-Sperre auf `desktop_icons.hidden` (auch auf die ganze Tabelle, mein Test). |
| 3. Auto-Hide nach N s ohne Mausaktivität über dem Desktop; zurück bei Maus auf dem sichtbaren Desktop, Klick oder Win+D | **Teilweise.** Maus, Klick und Win+D holen die Icons zurück. Aber solange der Desktop den Fokus hat, blendet Auto-Hide nie aus. Tessera selbst gibt dem Desktop den Fokus, sobald man auf einen leeren Arbeitsbereich wechselt. Gerade dort, wo man den Desktop sieht, bleiben die Icons also für immer stehen (P10-H1). |
| Harte Grenze: nichts in den Explorer laden | Eingehalten: nur Fensteraufrufe aus Tessera (`SetWindowLongPtrW`, `SetLayeredWindowAttributes`, `ShowWindowAsync`, `RedrawWindow`, `SendMessageTimeoutW(WM_NULL)`), WinEvent-Hooks out-of-context, Raw Input im eigenen Prozess, Registry nur lesend. |

**Was gut gelungen ist:**

- **Saubere Schichten.** Die Entscheidungen trifft eine portable Zustandsmaschine mit injizierter
  Uhr (`desktop_icons.rs`). Der Style-Worker führt alles aus, unter einem eigenen Schlüssel
  (`ICONS_KEY`); ein hängender Explorer hält nur die Icons auf, nie die Fensterverwaltung. Die
  UI-Schicht meldet nur „Maus über dem Desktop“.
- **Mit den Standardwerten passiert nichts.** Ein Look ≠ normal wird erst nach dem Eintrag in die
  Recovery-Liste geschickt. Normale Looks werden nur geschickt, wenn Tessera vorher etwas geändert
  hat. Mein Test `ok_defaults_never_touch_the_icons` jagt Befehle, Pause, Fokus, Pointer,
  `TaskbarCreated` und Anzeigeänderungen durch: kein einziger Aufruf.
- **Fades ohne Sprünge, auch bei Befehlen mitten im Fade.** Mein Zufallstest
  (`ok_random_inputs_keep_the_looks_consistent`, 400 Fälle × 60 Eingaben, über 10 000 geprüfte
  Looks) prüft:
  - alle Deadlines liegen in der Zukunft;
  - ohne Deckkraft ist jeder sichtbare Look opak;
  - mit Fade ändert sich Alpha pro Schritt um höchstens eine Stufe; ausgeblendet wird erst nach dem
    Ausfaden;
  - in Ruhe ist der zuletzt ausgegebene Look das Ziel des Zustands.

  Alles grün. Dazu `ok_commands_in_the_middle_of_a_fade` über den Manager.
- **Shell-Einstellung respektiert.** Gezeigt wird nur, was Tessera versteckt hat, und nur wenn
  `HideIcons` es erlaubt (`icons.rs:222-229`). Verstecken merkt sich nur ein Fenster, das sichtbar
  war (`:231-239`). Den Fall aus dem Auftrag (der Nutzer schaltet „Desktopsymbole anzeigen“ aus,
  während Tessera sie versteckt; dann Absturz und Neustart) behandelt `restore_icon_view` richtig:
  Die Ebene wird entfernt, das Fenster bleibt versteckt.
- **Fallback.** Hält der Stil nicht oder lässt sich Alpha nicht zurücklesen, wird die Ansicht
  sofort opak gemacht, der Manager stellt auf nur Ein-/Ausblenden um, und der Status meldet „not
  available“ mit Grund (Manager-Test und Code geprüft).
- **Suche nach dem Icon-Fenster.** `find_defview` deckt alle drei Layouts ab: `SHELLDLL_DefView`
  in `Progman` (vor dem Split und auf dem „raised desktop“ ab 24H2) oder in einem Top-Level-`WorkerW`
  (nach dem Split vor 24H2). Ein fremdes `WorkerW` ohne DefView wird übersprungen. Im Unterschied
  zu `crates/fx/src/host.rs` muss es das Layout nicht unterscheiden. Ein Split nach dem Start hängt
  die DefView um; der Handle bleibt gültig (`is_icon_view` prüft Klasse und Elternklasse).
- **Raw Input mit Fokus-folgt-Maus geteilt.** `sync_raw_mouse` (`ui.rs:582`) registriert, solange
  einer der beiden es braucht. FFM läuft nur noch bei gesetztem Flag (`ui.rs:664-680`).
  Desktop-Prüfung höchstens alle 250 ms, Meldung höchstens einmal pro Sekunde, sofort beim
  Betreten.
- **Prüfungen grün:** fmt, Clippy (Linux und `x86_64-pc-windows-gnu` für daemon/common/cli) und
  die Tests aller sieben betroffenen Crates.

**Was gefunden wurde:** ein hoher, ein mittlerer und sieben niedrige Befunde.

- **P10-H1:** Auto-Hide ist ausgesetzt, solange der Desktop den Fokus hat. Leere Arbeitsbereiche
  fokussieren den Desktop, also blendet Auto-Hide dort nie aus.
- **P10-M1:** Die Deckkraft wird nur über API-Rückgaben geprüft. „Aufruf gelingt, aber sichtbar
  passiert nichts (oder etwas Falsches)“ wird nicht erkannt. Die Doku verspricht trotzdem, ein
  Fehler lasse die Icons nie unsichtbar, und verweist bei Problemen auf einen Status, der dann
  „verfügbar“ meldet.
- **P10-N1:** Ein einziger Fade verbraucht alle zehn Wiederholungen für ein fehlendes Icon-Fenster.
- **P10-N2:** `TaskbarCreated` ohne echten Explorer-Neustart zeigt versteckte Icons kurz an.
- **P10-N3:** Das erneute Anwenden prüft den zwischengespeicherten Zustand statt des tatsächlichen.
- **P10-N4:** Die Wiederherstellung nach einem Absturz kennt nicht, was Tessera geändert hat.
- **P10-N5:** Ein Verstecken direkt nach dem Zeigen kann verloren gehen (gepostetes
  `ShowWindowAsync`).
- **P10-N6:** Last durch Raw Input, und die Warteschlange wächst bei hängendem Explorer.
- **P10-N7:** Kleinigkeiten in Code, Start-Zustand und Doku.

## Bewertung nach Kriterien

| Kriterium | Gewicht | Teilnote | Begründung |
|---|---|---|---|
| Korrektheit & Robustheit | 35 % | 8.0 | **Gut gelöst:** <ul><li>Zustandsmaschine: Fades stetig, Befehle mitten im Fade setzen am aktuellen Alpha an, Ruhezustand stimmt (Zufallstest).</li><li>Policy-Sperre, Pause zeigt die Icons, gesperrte Sitzung und Vollbild stoppen das Tracking.</li><li>Recovery-Eintrag vor der ersten Änderung, sauberer Stopp löscht ihn, hängender Explorer lässt ihn stehen.</li><li>`HideIcons` wird beim Zeigen respektiert; Fallback auf opak.</li><li>Alle Aufrufe mit Nachrichten an den Explorer erst nach `responds`.</li></ul> **Abzüge:** <ul><li>P10-H1: auf leeren Arbeitsbereichen falsches Verhalten.</li><li>P10-N1: Wiederholungen.</li><li>P10-N2: Aufblitzen bei `TaskbarCreated`.</li><li>P10-N3: erneutes Anwenden ist für die Deckkraft wirkungslos.</li><li>P10-N5: Race zwischen Zeigen und Verstecken.</li><li>P10-N4: grobe Wiederherstellung.</li><li>Die sichtbare Wirkung unter Windows ist unbelegt (P10-M1).</li></ul> |
| Feature-Vollständigkeit | 20 % | 7.3 | <ul><li>Variante 1 und 2 vollständig, mit Einstellungs-Tab, CLI (`tesserac desktop-icons [--json]`), IPC, Schema, Hotkey-Beispiel.</li><li>Variante 3 ist im Hauptfall eines Tiling-WMs nicht erfüllt: Den Desktop sieht man vor allem auf leeren Arbeitsbereichen, und genau dort fokussiert Tessera den Desktop. Auch nach Win+D oder einem Klick bleiben die Icons, bis ein anderes Fenster den Fokus bekommt (P10-H1).</li><li>Mehrere Monitore mit Vollbild-App: Die Maus allein holt die Icons auf dem anderen Monitor nicht zurück (dokumentiert).</li></ul> |
| Testqualität & Abdeckung | 15 % | 8.3 | **Vorhanden:** <ul><li>14 Tests der Zustandsmaschine (Fades, Hide/Show, Fokus, Vollbild, Pause, Explorer-Neustart, Fallback, Reload, Schritte, Not-found).</li><li>10 Manager-Tests mit Fake-Plattform (Befehle, Stopp, Recovery, Fallback, Auto-Hide, Policy, Reload, Neustarts).</li><li>Recovery-Roundtrip mit Altformat, Validierung, CLI-Ausgabe.</li></ul> **Lücken:** <ul><li>Kein Test mit `FocusDesktop`/leerem Arbeitsbereich: Der vorhandene Test `tests_desktop_icons.rs:312-315` schreibt das Festhalten sogar fest.</li><li>Kein Test mit wiederholten `NotFound`-Meldungen pro Look (P10-N1).</li><li>`IconView`, `restore_icon_view` und das Tracking in `ui.rs` sind nur unter Windows prüfbar, und dafür gibt es keinen Test.</li><li>Der Einstellungs-Tab hat keinen Test außer der Seitenzuordnung.</li></ul> |
| Performance / geringe Last | 10 % | 8.7 | **Gut:** <ul><li>Mit Standardwerten keine Arbeit.</li><li>Ausgeblendet: kein Timer, nur Raw Input.</li><li>Pro Fade zehn Schritte; Timer nur bei Bedarf.</li><li>Fensterprüfung ≤ 4/s, Meldungen ≤ 1/s.</li></ul> **Abzüge** (P10-N6): <ul><li>Jeder Maus-Report weckt den UI-Thread, bei der 1000-Hz-Maus des Auftraggebers bis zu 1000-mal pro Sekunde, auch wenn der Desktop fokussiert ist und Auto-Hide ohnehin ruht.</li><li>Fade-Schritte stauen sich bei hängendem Explorer unbegrenzt und werden danach im Schwall nachgespielt.</li></ul> |
| Codequalität | 10 % | 8.7 | <ul><li>Klare Trennung von Logik, Worker und UI.</li><li>`SAFETY`-Kommentare überall.</li><li>Clippy auf beiden Zielen sauber.</li><li>Gut kommentiert.</li></ul> **Kleinigkeiten:** <ul><li>`DesktopIconsConfig::changes_icons` ist toter Code.</li><li>Die Logik zum Entfernen der Ebene steht doppelt (`icons.rs` und `common/desktop.rs`).</li><li>`opacity_ok` wird in Worker und Manager getrennt geführt.</li></ul> |
| Dokumentation | 10 % | 7.8 | **Ausführlich:** <ul><li>`daemon.md` (Mechanismus, Auto-Hide, Neustarts, Recovery, Fehlersuche).</li><li>`configuration.md` mit Tabelle und Beispiel, dazu `ipc.md`, `settings.md`, README, CHANGELOG.</li><li>Schema, `commands.md` und `cli.md` sind aktuell (Bless-Tests grün).</li></ul> **Ungenau oder zu weit:** <ul><li>„An error never leaves the icons invisible“ und die Fehlersuche-Zeile setzen voraus, dass Windows Fehler meldet (P10-M1).</li><li>„ten times“ stimmt nicht (P10-N1).</li><li>„four times per second“ verschweigt die Weckrufe (P10-N6).</li><li>Dass ein leerer Arbeitsbereich den Desktop fokussiert und Auto-Hide damit aussetzt, steht nirgends (P10-H1).</li><li>Unbelegte Aussage „raised desktop … not affected“.</li></ul> |

**Rechnung:**
0.35 × 8.0 + 0.20 × 7.3 + 0.15 × 8.3 + 0.10 × 8.7 + 0.10 × 8.7 + 0.10 × 7.8
= 2.800 + 1.460 + 1.245 + 0.870 + 0.870 + 0.780 = **8.025 ≈ 8.0**

## Status früherer Befunde

Entfällt: Dies ist der erste Versuch der Phase 10.

## Neue Befunde

### P10-H1 (Hoch, BESTÄTIGT): Auto-Hide blendet bei fokussiertem Desktop nie aus, auch auf leeren Arbeitsbereichen

- **Ursache:**
  - `desktop_icons.rs:343-345`: `auto_hide_armed` verlangt `!self.desktop_focused`.
  - `desktop_icons.rs:207-214`: Der Fokus auf dem Desktop setzt das Flag. Zurückgesetzt wird es
    erst, wenn ein anderes Fenster den Fokus bekommt.
- **Auslöser durch Tessera selbst:**
  - Beim Wechsel auf einen leeren Arbeitsbereich erzeugt der Kern `Effect::FocusDesktop`
    (`core/src/wm/mod.rs:1545-1548`).
  - Unter Windows aktiviert das `GetShellWindow()`, also `Progman` (`win/platform.rs:625-630`).
  - `desktop_foreground` erkennt das als Desktop (`manager.rs:1677-1683`).
- **Folge:**
  - Auf einem leeren Arbeitsbereich, dem typischen Ort, an dem man in einem Tiling-WM Desktop und
    Live-Wallpaper sieht, bleiben die Icons stehen, egal wie lange die Maus ruht.
  - Dasselbe gilt nach Win+D und nach einem Klick auf den Desktop: Die Icons bleiben, bis ein
    anderes Fenster aktiv wird.
  - Der Wunsch lautet: ausblenden nach N s ohne Mausaktivität. Klick und Win+D sind dort Auslöser
    für das Zurückholen, kein Festhalten.
- **Bestätigt:**
  - `bug_auto_hide_never_fades_the_icons_on_an_empty_workspace`: `focus-workspace 1` erzeugt
    `FocusDesktop`, dann die Vordergrundmeldung für `Progman`. Nach 60 s ohne Maus kein einziger
    Look.
  - `bug_a_focused_desktop_disarms_auto_hide` zeigt dasselbe in der Zustandsmaschine.
- **Doku:** `daemon.md:152-153` nennt das Festhalten nur beim Tippen („typing to select an
  icon“), `configuration.md:1072` gar nicht als Festhalten. Die Folge für leere Arbeitsbereiche
  steht nirgends.
- **Korrektur:**
  - Den Fokuswechsel auf den Desktop als einmalige Aktivität zählen (die Verzögerung startet neu),
    nicht als Sperre.
  - Wer beim Tippen auf dem Desktop die Icons halten will, kann den Tastaturfokus als Aktivität
    melden, ohne Auto-Hide abzuschalten.
  - Den vorhandenen Test `tests_desktop_icons.rs:312-315` anpassen und einen Manager-Test mit
    `focus-workspace` auf einen leeren Arbeitsbereich aufnehmen.

### P10-M1 (Mittel, Doku/Risiko): „Aufruf gelingt, aber sichtbar passiert nichts“ ist nicht erkannt und nicht dokumentiert

- **Was geprüft wird:** Der Fallback (`icons.rs:134-180`) erkennt nur zwei Fälle: dass
  `WS_EX_LAYERED` nicht hält und dass Alpha nicht zurückgelesen werden kann. Beides prüft nur
  Fensterattribute.
- **Was offen bleibt:** Ob DWM die geschichtete `SysListView32` in den drei Layouts sichtbar und
  richtig zusammensetzt, sagt keine dieser Prüfungen. Die Layouts sind:
  - Windows 10 und Windows 11 vor 24H2, ohne Split (`Progman`);
  - dieselben nach dem Split (Top-Level-`WorkerW` vor dem Wallpaper-`WorkerW`);
  - Windows 11 24H2+ mit dem „raised desktop“. Dort hat `Progman` laut `fx/src/host.rs:10-13`
    kein Redirection-Surface; Kinder dort müssen selbst geschichtet sein, um zu zeichnen.

  Denkbar sind keine sichtbare Wirkung, eine abgedunkelte oder gefüllte Fläche statt des
  Live-Wallpapers oder ein Stillstand beim Neuzeichnen. Der Status meldet dann
  `opacity_supported = true`.
- **Ebenfalls ungeprüft:** Hit-Test, Drag & Drop und Auswahlrahmen (bei konstantem Alpha > 0
  laut Windows-Doku unverändert; bei Alpha 0, im ersten Einblendschritt für einen Fade-Schritt,
  gehen Klicks durch). Auch dass das Umbenennungsfeld (Kind der Listview) mit transparent wird,
  ist ungeprüft.
- **Doku zu weit:**
  - `daemon.md:144`: „An error never leaves the icons invisible“.
  - `daemon.md:314`: Bei „do not become translucent“ verweist die Fehlersuche auf
    `tesserac desktop-icons`. Das hilft im beschriebenen Fall nicht.
  - `icons.rs:13-15` und `daemon.md:134-137`: Dass der raised desktop „not affected“ ist, ist
    nicht belegt.
  - Nirgends steht, dass der Mechanismus nicht unter Windows erprobt ist.
- **Korrektur:**
  - In `daemon.md` ehrlich schreiben: Die Wirkung ist nur über die API geprüft. Sieht man keine
    oder eine falsche Wirkung, `opacity = 100` setzen; Hide und Auto-Hide funktionieren
    unabhängig davon.
  - Die Fehlersuche-Zeile entsprechend ergänzen.
  - Vor dem Merge eine kurze Testmatrix auf echten Systemen (10, 11 23H2, 11 24H2; mit und ohne
    Live-Wallpaper; Klick, Drag & Drop, Auswahl) ausführen und das Ergebnis eintragen.

### P10-N1 (Niedrig, BESTÄTIGT): Ein Fade verbraucht alle Wiederholungen

- **Ursache:**
  - `icons.rs:117-120`: Fehlt das Icon-Fenster, meldet der Worker `NotFound` bei jedem Look.
  - `manager.rs:1688-1696`: Jede Meldung zählt als eine der zehn Wiederholungen.
- **Folge:** Beim Start mit Fade (zehn Schritte) und einem Explorer, dessen Desktop noch nicht
  steht, bleibt statt zehn Versuchen über 20 s einer nach 2 s. Folgt kein `TaskbarCreated`, weil
  die Taskleiste schon da war, bekommt das Fenster die Deckkraft erst mit der nächsten
  Anzeigeänderung, Pause oder einem Befehl.
- **Bestätigt:** `bug_a_start_up_fade_uses_up_the_retries_for_a_missing_icon_view`: ein Versuch
  in 25 s.
- **Doku:** `daemon.md:162` sagt „every two seconds, ten times“.
- **Korrektur:**
  - `NotFound` nur beim Übergang „gefunden → fehlt“ melden (wie `Found`), oder
  - Wiederholungen nur aus dem Retry-Timer zählen.

### P10-N2 (Niedrig, BESTÄTIGT in der Logik): `TaskbarCreated` zeigt versteckte Icons kurz an

- **Ursache:** `shell_restarted` (`desktop_icons.rs:234-239`) nimmt immer ein neues, normales
  Icon-Fenster an und fadet von „sichtbar, opak“ aus.
- **Wenn das Fenster nicht neu ist:** `TaskbarCreated` wird vermutlich auch ohne
  Explorer-Neustart verschickt, etwa wenn Windows die Taskleiste nach einem DPI-Wechsel neu
  aufbaut. Der Worker bekommt dann für das noch existierende, von Tessera versteckte Fenster
  `visible, 255`. Er entfernt die Ebene, zeigt es (`SW_SHOWNA`) und fadet wieder aus. Die
  versteckten Icons blitzen kurz auf; translucente springen kurz auf opak.
- **Bestätigt:** `bug_taskbar_created_hands_out_a_visible_look_while_hidden`.
- **Korrektur:** Den aktuellen Look nur erneut senden (der Worker erkennt ein neues Fenster
  selbst, `icons.rs:107-116`), statt `sent` auf normal zu setzen.

### P10-N3 (Niedrig, Code): Erneutes Anwenden prüft den Cache, nicht das Fenster

- **Ursache:**
  - Nach Anzeigeänderungen sendet der Manager den Look erneut (`manager.rs:1244-1246`).
  - Der Worker kehrt aber zurück, sobald sein Cache `layered`/`alpha` passt (`icons.rs:154-156`).
- **Folge:**
  - Setzt der Explorer den Stil desselben Fensters zurück, wird die Deckkraft nicht neu
    angewendet. Nur das Verstecken prüft den echten Zustand (`visible_now`).
  - Schaltet der Nutzer „Desktopsymbole anzeigen“ ein, während Tessera sie versteckt, zeigt der
    Explorer sie. Der Status meldet weiter `hidden`, und ein Toggle zeigt nur (zweimal drücken).
- **Korrektur:** Beim erneuten Senden `GetWindowLongPtrW(GWL_EXSTYLE)` und
  `GetLayeredWindowAttributes` gegen den Cache prüfen; beides schickt dem Explorer keine
  Nachricht.

### P10-N4 (Niedrig, Code): Wiederherstellung nach Absturz ist grob

`recovery.json` kennt nur `desktop_icons: true`, nicht was Tessera getan hat. Deshalb macht
`restore_icon_view` (`common/desktop.rs:163-183`) Folgendes:

- **Ebene:** Es entfernt jede `LWA_ALPHA`-Ebene, auch eine, die die Shell selbst gesetzt hat. Hat
  Tessera nur den Fallback erlebt („the shell made the icon view layered itself“,
  `icons.rs:136-138`), entfernt der nächste Start genau diese Ebene der Shell.
- **Sichtbarkeit:** Es zeigt jedes versteckte Icon-Fenster, wenn `HideIcons` aus ist, auch wenn
  es aus anderem Grund versteckt ist (z. B. die Richtlinie `NoDesktop`).

Der Fall aus dem Auftrag (`HideIcons` an, Absturz, Neustart) ist richtig behandelt.

**Korrektur:** In der Recovery-Liste vermerken, ob Tessera geschichtet und/oder versteckt hat, und
nur das zurücknehmen; die Richtlinie `NoDesktop` respektieren.

### P10-N5 (Niedrig, Code, vermutet): Verstecken direkt nach dem Zeigen kann verloren gehen

- **Ursache:**
  - `show` postet `SW_SHOWNA` und setzt `hidden = false` (`icons.rs:222-229`).
  - `hide` versteckt nur, wenn `WS_VISIBLE` schon gesetzt ist (`:231-239`).
- **Folge:** Hat ein beschäftigter Explorer das gepostete Zeigen noch nicht verarbeitet, wenn das
  Verstecken kommt (Fade 0, schneller Toggle, Explorer unter Last), bleibt `WS_VISIBLE` aus. Das
  Verstecken entfällt, danach zeigt der Explorer das Fenster. Tessera meldet „hidden“, die Icons
  sind sichtbar.
- **Kein Schutz durch `responds`:** Gesendete Nachrichten werden vor geposteten verarbeitet.
- **Korrektur:** Die eigene Absicht merken (ein ausstehendes Zeigen) und dann immer `SW_HIDE`
  posten; oder statt `visible_now` `shell_hides_icons()` prüfen.

### P10-N6 (Niedrig, Performance/Doku): Raw Input weckt pro Maus-Report; Stau bei hängendem Explorer

- **Raw Input:**
  - Solange Auto-Hide aktiv ist, landet jeder Maus-Report als `WM_INPUT` auf dem UI-Thread
    (`ui.rs:664`, `RIDEV_INPUTSINK`). Bei der 1000-Hz-Roccat des Auftraggebers sind das bis zu
    1000 Weckrufe pro Sekunde, solange die Maus sich bewegt.
  - Das gilt auch bei fokussiertem Desktop, wo Auto-Hide ohnehin ruht: `wants_tracking`,
    `desktop_icons.rs:314-316`, beachtet `desktop_focused` nicht.
  - Die Doku nennt nur „a look … at most four times per second“ (`daemon.md:150`, `:290-291`).
- **Stau:** Bei hängendem Explorer hängt `StyleQueue::submit` jeden Look an
  (`style_queue.rs:30-35`, Schlüssel `ICONS_KEY`), pro Fade zehn Stück, ohne Grenze. Danach werden
  sie im Schwall nachgespielt.
- **Korrektur:**
  - Das Tracking bei fokussiertem Desktop abschalten.
  - Für `ICONS_KEY` nur den letzten wartenden Look behalten.
  - Die Weckrufe in „Resource use“ nennen.

### P10-N7 (Niedrig, Code/Doku): Kleinigkeiten

- **Toter Code:** `DesktopIconsConfig::changes_icons` (`config/src/desktop_icons.rs:68-73`) wird
  nur im eigenen Test benutzt.
- **Start-Zustand:** Beim Start wird der aktuelle Vordergrund nicht an die Icons gemeldet
  (`manager.rs:544-546`, `desktop_foreground` läuft nur bei Ereignissen). Bei einer
  Vollbild-Anwendung im Vordergrund läuft das Tracking bis zum nächsten Fokuswechsel; ein
  fokussierter Desktop wird anders behandelt als später.
- **Status-Wortwahl:** `ipc.md:127` sagt „what Tessera applies now“. `visible`/`alpha` sind aber
  der zuletzt angeforderte Look, nicht der angewendete (so steht es richtig im Struct).
- **Einstellungs-Tab:** keine Anzeige des Status (`opacity_supported`, `problem`). Die Knöpfe
  bleiben bei gesperrter Policy aktiv. Kein Test außer der Seitenzuordnung.

## Priorisierte Korrekturliste

1. **P10-H1:** Fokus auf dem Desktop als Aktivität zählen statt als Sperre. Test mit
   `focus-workspace` auf einen leeren Arbeitsbereich. Doku zu Klick, Win+D und Tastatur
   anpassen.
2. **P10-M1:** Doku ehrlich machen: Wirkung nur über die API geprüft; bei fehlender oder falscher
   Wirkung `opacity = 100`; Fehlersuche ergänzen; „raised desktop not affected“ belegen oder
   streichen. Kurze Testmatrix auf echten Systemen (10, 11 23H2, 11 24H2, mit und ohne
   Live-Wallpaper; Klick, Drag & Drop, Auswahl) ausführen und eintragen.
3. **P10-N1:** `NotFound` nur beim Übergang melden oder nur Timer-Versuche zählen. Test mit einer
   Meldung pro Look.
4. **P10-N5 und P10-N3:** Verstecken nach eigener Absicht statt nach `WS_VISIBLE`. Beim erneuten
   Senden Stil und Alpha des Fensters gegen den Cache prüfen.
5. **P10-N2:** Bei `TaskbarCreated` nur erneut senden, nicht von „normal“ aus faden.
6. **P10-N4:** In der Recovery-Liste vermerken, was Tessera geändert hat; `NoDesktop` beachten.
7. **P10-N6:** Tracking bei fokussiertem Desktop aus; nur den letzten wartenden Look behalten;
   Doku zur Last.
8. **P10-N7:** Toten Code entfernen, Vordergrund beim Start melden, `ipc.md` präzisieren, Status
   im Einstellungs-Tab.

## Ausgeführte Prüfungen

- **Arbeitskopie:** `git merge --ff-only dev` (bereits auf `bdae96c`). Ein eigenes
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
  - core 251;
  - config 201 + Integrationstests;
  - common 11;
  - ipc 19 + 8;
  - daemon 152 (davon 14 + 10 zu den Desktop-Icons), mit den Property-Tests in mittlerer Größe;
  - cli 19 + 17;
  - settings 151 + Integrationstests.

  Die Bless-Tests für Schema, `commands.md` und `cli.md` sind grün; die erzeugten Dateien sind
  also aktuell.
- **Eigene Tests** (`review-tests/phase-10-attempt-1.rs`, vorübergehend als
  `crates/daemon/src/manager/review_p10a1.rs` eingebunden):
  - 4 `ok_*` grün (Zufallstest der Zustandsmaschine, Policy auf die ganze Tabelle,
    Standardwerte, Befehle mitten im Fade);
  - 4 `bug_*` rot wie erwartet (zweimal P10-H1, P10-N1, P10-N2).
  - Die Datei ist mit `rustfmt` formatiert und clippy-sauber.
- **Code-Lektüre:**
  - `common/desktop.rs`, `daemon/desktop_icons.rs`, `win/icons.rs`, `win/worker.rs`,
    `style_queue.rs`, `win/ui.rs` (Raw Input, Tracking, `TaskbarCreated`), `win/platform.rs`
    (`FocusDesktop`), `win/info.rs`;
  - im Manager Start, Stopp, Notfall, Timer, Befehle und Reload;
  - `recovery.rs`, CLI (`stop`, `desktop-icons`, Format), Konfiguration, Validierung, Policy;
  - der Einstellungs-Tab, Vergleich mit `fx/src/host.rs`;
  - die Doku in `daemon.md`, `configuration.md`, `ipc.md`, `settings.md`, README und CHANGELOG.
- **Nicht durchgeführt:**
  - Ausführung unter Windows (sichtbare Wirkung der Ebene in den drei Layouts, Hit-Test, Drag &
    Drop, Verhalten bei `TaskbarCreated` ohne Neustart, Raw-Input-Last);
  - die Einstellungs-App unter Xvfb (der Tab ist einfach; nur gelesen).
- **Aufräumen:** Die temporäre Testdatei ist entfernt, `manager.rs` ist zurückgesetzt, der
  Produktcode ist unverändert. `target` ist gelöscht.

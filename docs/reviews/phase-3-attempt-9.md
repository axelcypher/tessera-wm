# Review Phase 3 – Windows-Daemon (Versuch 9, Nachtrag: Neugestaltung der Stackbar)
**Note: 8.8 / 10** — BESTANDEN (Schwelle 8.5)

## Zusammenfassung
Geprüft werden die Commits `e357447`, `98a341a` und `10f2647`, auf `dev` zusammengeführt (Stand
`263ed9e`). Anlass: Die Stackbar fiel optisch aus dem Rahmen, und der Alpha-Kanal von
`"#rrggbbaa"` ging beim Zeichnen mit GDI verloren.

Die Umsetzung:
- **Zeichnen:** Direct2D/DirectWrite in ein Software-Render-Target (`ID2D1DCRenderTarget`) auf
  einer 32-Bit-DIB mit vormultipliziertem BGRA. Ausgegeben wird per `UpdateLayeredWindow`
  (`ULW_ALPHA`) (`win/stackbar_paint.rs`).
- **Fensterpool:** `win/stackbar.rs` zeichnet einen Balken nur neu, wenn sich sein `Look` ändert:
  Titel, Fokus, Größe, DPI, Icons oder Einstellungen.
- **Reine Logik:** `crates/daemon/src/stackbar.rs` (Layout, Hit-Test, Teile eines Tabs, Radien,
  Vormultiplikation, Icon-Pixel).
- **Icons:** `win/app_icon.rs` nutzt nur Klassen-Icon und Exe-Icon und schickt dem Fenster keine
  Nachricht.
- **Fokusrand:** Der Overlay-Fokusrand umschließt Stackbar und Fenster zusammen (`framed`).
- **Neue Schlüssel:** `gap`, `corner_radius` und `show_icons`. Neue Standardfarben aus der Palette
  der Einstellungen; `font_size` ist jetzt 10 pt.

Kriterien, Gewichte und Format sind die der Versuche 5 bis 8. Am Produktcode habe ich nichts
geändert.

Ergebnis:
- **Ressourcen sind sauber.**
  - 1 500 Neuzeichnungen mit wechselnder Größe (300 bis 3 800 px), DPI (96/120/144/192), Titeln
    und Icons ändern die Zahl der GDI- und USER-Objekte des Prozesses nicht (8/2 vorher und
    nachher).
  - 300 Icon-Extraktionen aus Exe-Dateien ebenso nicht (4/2).
  - Die DIB wächst nur und wird beim Wachsen ersetzt. COM-Objekte (Text-Layouts, Bitmaps) sind
    RAII und leben nur innerhalb eines Zeichenvorgangs.
- **Kein Neuzeichnen ohne Änderung.**
  - Ändert sich ein Titel (Browser, Musik-Player), wird nur der betroffene Balken neu gezeichnet.
    Die übrigen werden nur per `SetWindowPos` platziert.
  - Eine Neuzeichnung kostet etwa 0.7 ms (Release, 1 270 × 28 px, drei Tabs). Wechselnde DPI
    zwischen zwei Monitoren kostet fast nichts mehr (0.72 ms).
- **Kein Blockieren durch hängende Programme.**
  - Gezeichnet wird auf dem Plattform-Thread.
  - Die Icon-Quellen schicken keine Nachrichten: `GetClassLongPtrW`, `OpenProcess`/
    `QueryFullProcessImageNameW`, `PrivateExtractIconsW`.
  - Einziger Rest: Die Datei-Ein-/Ausgabe beim ersten Holen eines Exe-Icons (P3v9-N4).
- **Darstellung:**
  - Alpha, Ellipse, Ecken und DPI-Skalierung sind offscreen geprüft, von den Tests der Umsetzung
    und von meinen.
  - Die Standardfarben haben über weißem, grauem und schwarzem Inhalt mindestens 5.4:1 Kontrast
    (WCAG).
- **Kompatibilität:** Alle alten Schlüssel gelten weiter, die Bedeutung von `font_size` (Punkt)
  ist unverändert. Die geänderten Standardwerte stehen im CHANGELOG. Es fehlt dort aber der
  Hinweis, dass der Streifen neben den Tabs jetzt durchsichtig ist (P3v9-N2).
- **Fünf neue Befunde, alle Niedrig.**

Rechnerisch **8.820 ≈ 8.8**.

## Bewertung nach Kriterien
| Kriterium | Gewicht | Teilnote | Begründung |
|---|---|---|---|
| Korrektheit & Robustheit | 35 % | 8.8 | Keine Lecks, kein Blockieren durch hängende Programme. Vormultiplikation, Klick-Durchlass bei Alpha 0 und DPI je Monitor sind richtig umgesetzt. Klein: veraltete Klickziele, wenn das Zeichnen fehlschlägt (N5). Unverändert offen: R3-4. |
| Feature-Vollständigkeit vs. komorebi | 20 % | 8.9 | Alpha je Pixel, abgerundete Ecken, Abstand, Programm-Icons, Ellipse und Fokusrand um Leiste und Fenster gehen über komorebis Stackbar hinaus. `active` wird nicht genutzt (N1). |
| Testqualität & Abdeckung | 15 % | 8.6 | Gute Offscreen-Tests für Alpha, Ecke oben links, Ellipse (über die Layout-Metrik), Icons und DPI, dazu ein Zeit-Test. Es fehlten Tests auf Lecks, die Ecke oben rechts, den Radius 0, die Textfarbe mit Alpha und auf gezeichnete Tinte bis zur Ellipse (N3; meine Tests decken das ab). Simulation grün. |
| Performance / geringe Last | 10 % | 9.1 | Neu gezeichnet wird nur bei Änderung, etwa 0.7 ms pro Balken. Icons werden je Fenster und Größe zwischengespeichert. Vorher hat jede Meldung alle Balken ungültig gemacht. |
| Codequalität | 10 % | 8.9 | Klare Trennung von reiner Logik (testbar, ohne Fenster) und Windows-Code. Jeder `unsafe`-Block hat einen `SAFETY`-Kommentar, Fehlerpfade räumen auf. Klein: Log-Meldung bei jedem Neuaufbau des Textformats (N4). |
| Dokumentation | 10 % | 8.7 | `configuration.md` erklärt Layout, Alpha, Klicks, Icons und Rand gut, auch das Schema und die Beschriftungen der Einstellungen sind aktualisiert. Im CHANGELOG fehlt der durchsichtige Streifen neben den Tabs, der linksbündige Titel und der Weg zum alten Aussehen (N2). |

Rechnung: 0.35·8.8 + 0.20·8.9 + 0.15·8.6 + 0.10·9.1 + 0.10·8.9 + 0.10·8.7
= 3.080 + 1.780 + 1.290 + 0.910 + 0.890 + 0.870 = **8.820 ≈ 8.8**

## Status früherer Befunde
| Befund | Status | Beleg |
|---|---|---|
| R3-4 Wettlauf Mover-Thread / neue Position | **unverändert offen** (dokumentiert) | — |
| R3-7 Kein Integrationstest des echten Executors | **offen** | — |

## Besonders geprüft

### Ressourcen
- **`Canvas`** (`stackbar_paint.rs:56-119`): Ein Memory-DC und eine DIB-Section je `Painter`.
  - Beim Wachsen wird die alte zuerst freigegeben (`ensure_canvas`, `:172-180`). Das Render-Target
    wird bei jedem Zeichnen per `BindDC` neu gebunden (`:277`), also nie an einen gelöschten DC.
  - `Drop` wählt die alte Bitmap zurück und löscht beide.
- **Pro Zeichnung** entstehen nur COM-Objekte: `IDWriteTextLayout` je Tab und `ID2D1Bitmap` je
  Icon. Sie werden am Ende des Schleifendurchlaufs freigegeben.
  - Zwischen `BeginDraw` und `EndDraw` gibt es kein `?`. Clips werden paarweise gesetzt und
    entfernt.
  - Bei `D2DERR_RECREATE_TARGET` wird das Target verworfen. Ein Software-Target verliert man
    praktisch nie.
- **Icons** (`app_icon.rs`):
  - Klassen-Icons gehören der Klasse und werden zu Recht nicht zerstört.
  - Icons aus `PrivateExtractIconsW` werden mit `DestroyIcon` freigegeben (`:70-73`).
  - `draw_over` wählt die Bitmap zurück und löscht DIB und DC (`:114-116`).
- **Gemessen** (Reviewer-Tests, ein Thread):
  - 1 500 Zeichnungen: GDI/USER `(8, 2)` → `(8, 2)`.
  - 300 Exe-Icons: `(4, 2)` → `(4, 2)`.
  - 76 Vergrößerungen der DIB: unverändert.
- **Fensterpool:** Höchstens vier Ersatzfenster bleiben, der Rest wird zerstört (`stackbar.rs:316-324`).
  Der Icon-Cache vergisst Fenster, die keinen Tab mehr haben (`:258-260`).

### Neuzeichnen und Last
`Look` (`stackbar.rs:87-96`) umfasst Tabs mit Titeln, Fokus, Größe, DPI, vorhandene Icons und die
Generation der Einstellungen.
- Der Kern meldet Stackbars nur, wenn sich die Menge ändert (`wm/mod.rs`, `apply_stackbars`). Ein
  Titelwechsel in einem Stapel zeichnet also genau diesen Balken neu.
- Bloßes Verschieben bewegt nur das Fenster.
- `set_settings` zeichnet nur bei echten Änderungen neu (`:127-135`).
- Kosten: etwa 0.68 ms pro Neuzeichnung. Auch ein Musik-Player, der den Titel jede Sekunde ändert,
  oder ein Browser mit Fortschritt im Titel erzeugt keine nennenswerte Last.

### Nebenläufigkeit und Blockieren
- **Thread:** Gezeichnet wird auf dem Plattform-Thread (`ui.rs:806-815`), im selben Thread wie
  WinEvent-Hooks, Hotkeys und Rand.
- **D2D:** Die Fabrik ist single-threaded und gehört diesem Thread. Ein CoInitialize braucht es
  nicht.
- **Kein Wiedereintritt:**
  - Während `Stackbars::set` pumpt nichts Nachrichten (D2D in Software, `UpdateLayeredWindow` und
    `SetWindowPos` auf eigene Fenster).
  - `TARGETS` wird nur geklont und am Ende geschrieben. Die Fensterprozedur liest es mit
    `try_borrow`.
- **Hängende Programme blockieren nicht:** Keine der Icon-Quellen schickt dem fremden Fenster eine
  Nachricht (`app_icon.rs:33-53`).
- **Datei-Ein-/Ausgabe:** `PrivateExtractIconsW` liest beim ersten Mal die Exe-Datei, im Mittel
  0.76 ms bei warmem Cache. Liegt die Exe auf einem langsamen oder getrennten Netzlaufwerk, kann
  das den Plattform-Thread einmalig aufhalten (N4).

### Darstellung
- **DPI je Monitor:**
  - Der Kern skaliert die Höhe mit dem Monitor (`wm/mod.rs:1530`). `dpi_for` ermittelt die
    effektive DPI des Monitors unter dem Balken (`stackbar.rs:45-56`).
  - Tab-Breite, Abstand, Radius, Innenabstand, Icon und Schrift werden damit skaliert. Der
    Prozess ist Per-Monitor-v2 (`win/mod.rs:163`).
  - Ein DPI-Wechsel ist Teil von `Look` und löst ein Neuzeichnen aus. Icons werden in der neuen
    Größe geholt.
- **Klicks:**
  - Windows prüft geschichtete Fenster mit Alpha pro Pixel auf Alpha 0. Lücken, der Streifen neben
    den Tabs und durchsichtige Tabs lassen Klicks also durch.
  - `WM_LBUTTONUP` → `hit_test` über dieselben `TabSpan` wie beim Zeichnen → `StackbarClicked`
    fokussiert. `WM_MOUSEACTIVATE` liefert `MA_NOACTIVATE`.
- **Z-Reihenfolge:**
  - Balken und Overlay-Rand werden beide direkt unter dem sichtbaren Fenster des Stapels
    eingeordnet.
  - Sie überlappen sich nur an den inneren Rundungen des Randes (Radius 8 gegenüber 6 an den
    Tabs). Welcher oben liegt, hängt von der Reihenfolge der Befehle ab. Höchstens ein Pixel
    Unterschied, siehe „Nur am echten Desktop prüfbar“.
  - Der Standard-Rand (`implementation = "system"`) zeichnet DWM. Dort gilt `framed` nicht.
- **Modi:**
  - `never`: keine Balken; alle Pool-Fenster werden versteckt, `look` wird zurückgesetzt.
  - `always`: auch einzelne Fenster bekommen einen Tab.
  - Versteckter Workspace: Der Kern meldet keinen Balken.
  - Monocle: nur der fokussierte Container hat ein Rechteck und damit höchstens einen Balken.
  - Von Tessera maximiert: kein Balken.
  - Natives Vollbild: Der Balken liegt unter dem Fenster und ist verdeckt.
  - Das alles hat sich durch die Änderung nicht verschoben.
- **Optik:**
  - Schrift und Glättung entsprechen der Statusleiste: Segoe UI Variable Text, Ersatz Segoe UI,
    Graustufen-Glättung. 10 pt sind 13.3 px, die Leiste hat 13 DIP.
  - Die Farben stammen aus `crates/settings/src/ui/theme.rs` und `docs/settings.md`: Akzent
    `#6a4bf0`, Fläche `#1c1c20`, Text `#f2f2f5`.
  - Kontrast nach WCAG (Reviewer-Test):

    | Untergrund | nicht fokussierter Tab (`#1c1c20cc`) | fokussierter Tab |
    |---|---|---|
    | weiß | 7.98:1 | 5.42:1 |
    | grau | 11.79:1 | 5.42:1 |
    | schwarz | 16.10:1 | 5.42:1 |

  - Der Text ist auch auf der halbtransparenten Fläche deckend (Kerne mit Alpha 255, geprüft).

### Kompatibilität
- **Alte Schlüssel:** `mode`, `height`, `tab_width`, `font_family`, `font_size` und die vier
  Farben bleiben. `deny_unknown_fields` betrifft nur unbekannte Schlüssel. Die neuen haben
  Standardwerte.
- **`font_size`:** war auch unter GDI schon in Punkt (`CreateFontW` mit `-(pt · dpi / 72)`). Ein
  gesetzter Wert sieht also gleich groß aus.
- **Geänderte Standardwerte:** Wer keine Farben gesetzt hat, bekommt die neue Palette, 10 statt
  12 pt, runde Ecken, 4 px Abstand und Icons. Das steht im CHANGELOG unter „Configuration“.
- **Alpha-Kanal:** Dass er jetzt zählt, steht ebenfalls dort.
- **Nicht genannt** (N2):
  - Der Streifen neben den Tabs und die Lücken waren vorher mit `unfocused_background` gefüllt und
    sind jetzt durchsichtig.
  - Titel sind linksbündig statt zentriert.

### Tests der Umsetzung
- `stackbar_paint.rs:434-554`:
  - Alpha der Fläche (exakt vormultipliziert), deckender und geglätteter Text.
  - Ecke oben links geschnitten und geglättet, Unterkante bündig.
  - Alpha 0 ganz unsichtbar; Icon mit Alpha.
  - Ellipse über `GetMetrics` des gekürzten Layouts und saubere Innenabstände; DPI 150 %.
  - Zeitgrenze 20 ms.
- Reine Logik `stackbar.rs:185-325`, `framed` in `border.rs`, Icon-Umwandlung in `app_icon.rs`.
- Die Tests prüfen Alpha, Ellipse und Ecken wirklich am Pixel. Lücken: siehe N3.

## Ausgeführte Prüfungen
- **Stand:** Worktree per `git reset --hard dev` auf `263ed9e`; Windows 11 (26200),
  `cargo +1.97.0`. Freier Platz auf F: vor den Builds 111 GB.
- **Diffs gelesen:** `git show e357447 98a341a 10f2647`, dazu die alte GDI-Fassung
  (`5c5f4be:crates/daemon/src/win/stackbar.rs`), `wm/mod.rs` (`desired_layout`,
  `apply_stackbars`), `win/ui.rs`, `win/border.rs`.
- **Lints:**
  - `cargo +1.97.0 fmt --all -- --check`: sauber.
  - `cargo +1.97.0 clippy -p tessera-core -p tessera-daemon -p tessera-config --all-targets --locked -- -D warnings`:
    sauber.
  - Das Ziel `x86_64-pc-windows-gnu` ist hier nicht installiert; nicht geprüft.
- **Tests:**
  - `cargo +1.97.0 test -p tessera-daemon --release`: Bibliothek 250 bestanden, 3 ignoriert;
    `review_p8a1` bis `review_p8a6` und `picture_in_picture_example` grün.
  - `cargo +1.97.0 test -p tessera-config -p tessera-core --release` grün, darunter der
    Schema-Abgleich (kein Unterschied) und der Kern mit 370 bestanden, 1 ignoriert.
  - `cargo +1.97.0 test -p tessera-settings --release` grün (304 bestanden, 2 ignoriert in der
    Bibliothek).
- **Simulation:** `PROPTEST_CASES=2000`, Release: `random_desktop_sessions_hide` und
  `random_desktop_sessions_minimize` grün (100 s). Kern und Simulation sind durch die Änderung
  nicht berührt.
- **Reviewer-Tests:**
  - `review-tests/phase-3-attempt-9.rs` (in `stackbar_paint.rs` eingebunden) und
    `review-tests/phase-3-attempt-9-icons.rs` (in `app_icon.rs` eingebunden).
  - 11 Tests, alle grün; ausgeführt mit `--test-threads=1`, weil die GDI-Zählung je Prozess gilt.
    Danach wieder entfernt.
  - Inhalt: GDI/USER-Objekte über 1 500 Zeichnungen und 300 Icons; wachsende DIB; Textfarbe mit
    Alpha `0x80`; beide oberen Ecken und Radius 0; gezeichnete Tinte bis zur Ellipse; Standard-
    Schrift installiert; WCAG-Kontrast der Standardfarben; Kosten bei wechselnder DPI;
    `finding_inactive_stacks_look_like_the_active_one` (N1).
- **Nichts gestartet:** Es lief kein Tessera-Programm, und kein Fenster wurde erzeugt. Gezeichnet
  wurde nur offscreen in DIBs.
- **Aufräumen:** `cargo clean` am Ende.

## Gefundene Probleme

### Kritisch, Hoch, Mittel
Keine.

### Niedrig
- **P3v9-N1 – `active` wird nicht genutzt** (`crates/daemon/src/win/stackbar_paint.rs:281-285`).
  - Der sichtbare Tab jedes Stapels auf jedem Monitor bekommt `focused_background`, den kräftigen
    Akzent `#6a4bf0`, auch wenn der Container nicht den Fokus hat. Der Kern liefert das Merkmal
    (`Stackbar::active`).
  - Bei mehreren Stapeln zeigt die Stackbar nicht, wo der Fokus ist. Das war unter GDI schon so,
    fällt mit dem Akzent aber stärker auf.
  - Vorschlag: In nicht aktiven Balken den sichtbaren Tab gedämpft zeichnen, z. B. Akzent mit
    geringerem Alpha, oder eigene Farben anbieten.
  - Beleg: `finding_inactive_stacks_look_like_the_active_one`.
- **P3v9-N2 – CHANGELOG unvollständig für bestehende Nutzer** (`CHANGELOG.md:53-56`).
  - Es fehlt, dass der Streifen neben den Tabs und die Lücken jetzt durchsichtig sind. Vorher
    füllte die GDI-Fassung den ganzen Balken mit `unfocused_background`.
  - Es fehlt, dass Titel linksbündig statt zentriert stehen.
  - Es fehlt, wie man dem alten Aussehen nahekommt: `gap = 0`, `corner_radius = 0`,
    `show_icons = false`.
  - `configuration.md` beschreibt das neue Verhalten, nicht aber den Unterschied.
- **P3v9-N3 – Testlücken der Umsetzung** (`crates/daemon/src/win/stackbar_paint.rs:434-554`).
  Diese Punkte waren nicht abgedeckt:
  - Lecks über viele Zeichnungen und Icons (GDI/USER-Zählung).
  - Die Ecke oben rechts und der Radius 0.
  - Eine Textfarbe mit Alpha unter 255.
  - Ob die gekürzte Zeile tatsächlich bis an das Ende des Textbereichs gezeichnet wird. Die
    Ellipse wird nur über die Layout-Metrik geprüft.

  Meine Tests decken das ab und können übernommen werden.
- **P3v9-N4 – Exe-Icons werden synchron auf dem Plattform-Thread gelesen; Log-Rauschen beim
  Schriftersatz** (`crates/daemon/src/win/app_icon.rs:65`, aufgerufen aus
  `crates/daemon/src/win/stackbar.rs:193`; `crates/daemon/src/win/stackbar_paint.rs:206`).
  - Das erste Icon eines Fensters liest die Exe-Datei (im Mittel 0.76 ms).
  - Bei einer Exe auf einem langsamen oder getrennten Netzlaufwerk hält das einmalig Hooks und
    Hotkeys auf.
  - Der Cache vergisst Fenster, die keinen Tab mehr haben (`stackbar.rs:260`). Nach jedem
    Workspace-Wechsel wird also neu gelesen.
  - Außerdem schreibt `ensure_font` bei fehlender Schrift (Windows 10) bei jedem Neuaufbau des
    Textformats eine `info`-Zeile. Bei Monitoren mit verschiedener DPI geschieht das bei jedem
    Wechsel.
- **P3v9-N5 – Veraltete Klickziele, wenn das Zeichnen fehlschlägt**
  (`crates/daemon/src/win/stackbar.rs:288-297`, `:299-314`).
  - Schlägt `paint` für einen Platz fehl, behält er Pixel und `TARGETS` des vorigen Balkens.
    `SetWindowPos` schiebt ihn trotzdem an die Stelle des neuen Balkens.
  - Ein Klick fokussiert dann ein Fenster des alten Stapels.
  - Mit einem Software-Target selten. Vorschlag: bei Fehlschlag den Platz verstecken und seine
    Ziele leeren.

## Nur am echten Desktop prüfbar
- **Klicks:** dass sie in Lücken, neben den Tabs und auf Alpha-0-Tabs wirklich zum Fenster
  dahinter gehen; dass der Handcursor nur über sichtbaren Pixeln erscheint.
- **Rand und Balken:** Z-Reihenfolge zwischen Overlay-Rand und Balken an den inneren Rundungen des
  Randes (Radius 8 gegenüber 6). Dazu, wie der Overlay-Rand um den teils durchsichtigen Streifen
  neben den Tabs wirkt: Die obere Randlinie läuft über die volle Breite des Containers.
- **Ecken:** Unter Windows 11 die runden oberen Ecken des Fensters direkt unter der bündigen
  Unterkante des Balkens (kleine Kerben).
- **Bilder in Titeln:** Farbige Emoji in Titeln. Gezeichnet wird ohne
  `D2D1_DRAW_TEXT_OPTIONS_ENABLE_COLOR_FONT`, also einfarbig. Die Schriftersetzung für CJK macht
  DirectWrite selbst.
- **Mehrere Monitore:** Wechsel zwischen Monitoren mit 100 % und 150 %. Ein Balken wandert mit
  seinem Container und wird in der neuen DPI gezeichnet.
- Unverändert: R3-4, R3-7.

## Begründung der Note
Die Neugestaltung löst beide Anlässe:
- Der Alpha-Kanal der Farben zählt jetzt pixelgenau.
- Der Look folgt Statusleiste und Einstellungen: dieselbe Schrift und Glättung, die Palette der
  Einstellungen, runde Ecken und Icons.

Technisch ist sie sauber:
- Keine GDI- oder USER-Lecks über viele Zeichnungen, Größen und DPI-Wechsel.
- Neu gezeichnet wird nur bei Änderung, in unter einer Millisekunde.
- Keine Nachrichten an fremde Fenster beim Holen der Icons. Ein hängendes Programm kann den
  Plattform-Thread also nicht blockieren.
- Alte Konfigurationen gelten weiter.

Die fünf Befunde sind Niedrig:
- Optik: `active` (N1).
- Doku: der durchsichtige Streifen (N2).
- Testlücken, die meine Tests schließen (N3).
- Datei-Ein-/Ausgabe und Log-Rauschen (N4).
- Ein seltener Fehlerpfad (N5).

Rechnerisch **8.820 ≈ 8.8**. **BESTANDEN.**

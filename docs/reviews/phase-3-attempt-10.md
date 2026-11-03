# Review Phase 3 – Windows-Daemon (Versuch 10, Nachprüfung)
**Note: 8.8 / 10** — BESTANDEN (Schwelle 8.5)

## Zusammenfassung
Geprüft werden die Daemon-Teile von drei Commits, auf `dev` zusammengeführt (Stand `c863fe7`):
- **`086c54a`:** Minimiert der Nutzer ein Fenster, hebt das ein wartendes Zeigen beim
  Entmaximieren auf. Neu in `crates/daemon/src/win/platform.rs` sind `minimizing` und
  `unmaximize_restored`, gespiegelt in `manager/sim.rs`.
- **`cfe3a8b`:** die Befunde P3v9-N1 bis N5 an der Stackbar. Der Akzent erscheint nur am
  fokussierten Stapel, Icons kommen aus einem Hintergrund-Thread mit Zwischenspeicher, ein Balken
  wird bei einem Fehlschlag beim Zeichnen ausgeblendet, dazu Doku und Tests.
- **`f5be433`:** nur der Daemon-Teil, also `WS_EX_TRANSPARENT` in `win/info.rs`. Den Kern
  bewertet `phase-1-attempt-11.md`.

Kriterien, Gewichte und Format sind die der Versuche 5 bis 9. Am Produktcode habe ich nichts
geändert.

Ergebnis:
- **`086c54a` ist richtig, und der Spiegel entspricht dem Executor Zeile für Zeile.**
  - Wettlauf 1: Der Stil-Worker kommt vor dem wartenden Minimieren. Dann ändert sich nichts,
    denn `restore_to_normal` im Worker prüft zuerst `IsIconic`. Das Fenster wird mit
    „wiederherstellen auf maximiert“ minimiert. Stellt der Nutzer es wieder her, beendet
    `window_restored` über `unmaximize_restored` die Maximierung.
  - Wettlauf 2: Der Nutzer stellt das Fenster wieder her, bevor der Worker läuft. Auch dann
    beendet `window_restored` die Maximierung.
  - Im Modus `hide` lässt `SW_SHOWNA` das Minimieren stehen, und `minimizing` bleibt gesetzt,
    wie es soll.
  - Beim Stopp bleibt kein Fenster von Tessera versteckt oder minimiert zurück. Minimiert bleibt
    nur ein Fenster, das der Nutzer minimiert hat. Lief der Worker zu früh, kehrt es nach dem
    Stopp maximiert zurück. Das ist sein eigener Zustand.
  - Der fokussierte Test und beide Regressionstabellen sind grün.
- **Ein Restrisiko, nicht reproduziert (P3v10-N2, vermutet):** `release_window` löscht
  `minimizing` nicht, und `window_restored` wird nur für verwaltete Fenster gerufen. Der Weg
  „mit `minimize` minimiert, dann von der Anwendung in den Tray geschlossen und maximiert
  zurückgeholt“ ist sicher, denn der Kern behält das Fenster (eigener Test grün).
- **`cfe3a8b` behebt P3v9-N1 bis N5.**
  - Der Icon-Thread endet mit dem `IconLoader`, wenn der UI-Thread endet. Er hält den Stopp
    nicht auf, und auf ihn wird nicht gewartet.
  - Die Zwischenspeicher sind auf je 256 Einträge begrenzt.
  - Nach dem Schließen eines Fensters vergisst die Stackbar das Fenster, die Icons bleiben nach
    Programm, Klasse und Größe.
  - Neu, Niedrig (P3v10-N1): Der Akzent bleibt am Stapel, wenn ein schwebendes Fenster desselben
    Arbeitsbereichs den Fokus hat.
- **Simulation:**
  - Modus `hide`: 15 000 Fälle grün.
  - Modus `minimize`: Der erste Lauf scheiterte nach 653 Fällen an einem Fall, der schon vor
    `f5be433` und `086c54a` rot ist (P3v10-N3, Niedrig). Danach waren 10 000 weitere Fälle grün.
- `cargo test -p tessera-daemon --release` ist grün.

Rechnerisch **8.825 ≈ 8.8**.

## Bewertung nach Kriterien
| Kriterium | Gewicht | Teilnote | Begründung |
|---|---|---|---|
| Korrektheit & Robustheit | 35 % | 8.7 | `086c54a` deckt beide Reihenfolgen von Worker und Minimieren ab, ohne einen Wiedereintritt. Die Stackbar zeichnet bei einem Fehlschlag nichts Veraltetes mehr, und der Icon-Thread kann den Plattform-Thread nicht aufhalten. Abzüge: ein vorhandener Fall der Simulation, den diese Prüfung gefunden hat (N3), dazu N1 und das vermutete N2. |
| Feature-Vollständigkeit vs. komorebi | 20 % | 8.9 | Der Akzent zeigt jetzt, welcher Stapel den Fokus hat, die Akzentlinie zeigt das vordere Fenster der übrigen. Das geht über komorebis Stackbar hinaus. Abzug: Fokus auf einem schwebenden Fenster (N1). |
| Testqualität & Abdeckung | 15 % | 8.8 | Der fokussierte Test prüft beide Modi bis zum Wiederherstellen durch den Nutzer, die Sitzung steht in beiden Tabellen. Meine Stackbar-Tests aus Versuch 9 sind übernommen (GDI-Zählung, Ecken, Textalpha, Ellipse, Akzent), dazu ein Test des Icon-Threads und der Lecks. Die Simulation hat mit 10 000 Fällen einen neuen Fall gefunden, die Tests selbst sind also wirksam. Lücke: kein Test für `active` bei schwebendem Fokus. |
| Performance / geringe Last | 10 % | 9.1 | Exe-Icons werden im Hintergrund gelesen, eine Datei auf einem toten Netzlaufwerk hält Hooks und Hotkeys nicht mehr auf. Die Icons überleben einen Wechsel des Arbeitsbereichs. Die Schrift-Meldung kommt nur einmal. |
| Codequalität | 10 % | 8.9 | Kleine, kommentierte Zustandsmengen im Executor, gepflegt in `forget_window` und `window_restored`. Klare Trennung von `class_icon` (ohne Datei-I/O) und `executable_icon`. `unsafe` überall mit `SAFETY`. Klein: Das Leeren eines vollen Caches verwirft auch Einträge, die gerade laden, sie werden einmal neu angefragt. |
| Dokumentation | 10 % | 8.8 | CHANGELOG und `configuration.md` beschreiben den Akzent, den durchsichtigen Streifen, linksbündige Titel, den Weg zum alten Aussehen und das verzögerte Icon. Der Eintrag zu `086c54a` steht unter „Fixed“. Abzug: „Only the stack with the focus“ stimmt bei schwebendem Fokus nicht (N1). |

Rechnung: 0.35·8.7 + 0.20·8.9 + 0.15·8.8 + 0.10·9.1 + 0.10·8.9 + 0.10·8.8
= 3.045 + 1.780 + 1.320 + 0.910 + 0.890 + 0.880 = **8.825 ≈ 8.8**

## Status früherer Befunde
| Befund | Status | Beleg |
|---|---|---|
| P3v9-N1 `active` nicht genutzt | **behoben** | `tab_look` (`stackbar.rs`, rein, getestet): Nur der aktive Stapel bekommt `focused_background`, das vordere Fenster der übrigen Stapel eine Linie von 2 logischen Pixeln (`stackbar_paint.rs:289`, `:314-320`). `active` ist Teil von `Look`, ein Fokuswechsel zeichnet neu. Test `only_the_focused_stack_shows_the_accent`. Rest: N1. |
| P3v9-N2 CHANGELOG | **behoben** | `CHANGELOG.md:57-62` und `configuration.md:481-494`: durchsichtiger Streifen, linksbündig, Akzent, `gap = 0`/`corner_radius = 0`/`show_icons = false`. |
| P3v9-N3 Testlücken | **behoben** | Meine Tests sind übernommen (`stackbar_paint.rs`: GDI/USER über 1 500 Zeichnungen, wachsende DIB, Textalpha, beide Ecken und Radius 0, Ellipse, Schrift), dazu `executable_icons_do_not_leak`. Die GDI-Tests laufen über `gdi_test_lock` nacheinander (`win/mod.rs`). |
| P3v9-N4 Exe-Icons synchron, Log-Rauschen | **behoben** | `IconLoader` (`app_icon.rs:82-118`) liest auf dem Thread `stackbar-icons`. Das Ergebnis kommt über `UiCmd::StackbarIcon` (`ui.rs:283`, `:828-834`). Bis dahin wird der Tab ohne Icon gezeichnet. Cache nach Programm, Klasse und Größe (`stackbar.rs:216-241`). `reported_font` meldet eine fehlende Schrift einmal. |
| P3v9-N5 Veraltete Klickziele | **behoben** | Kann ein Platz nicht gezeichnet werden, wird er versteckt, seine Ziele werden geleert und `look = None` gesetzt (`stackbar.rs:354-363`). Die nächste `set`-Runde versucht es erneut und zeigt ihn mit `SWP_SHOWWINDOW`. |
| R3-4 Wettlauf Mover-Thread / neue Position | **unverändert offen** (dokumentiert) | — |
| R3-7 Kein Integrationstest des echten Executors | **offen** | — |

## Besonders geprüft

### `086c54a`: Minimieren durch den Nutzer bei wartendem Entmaximieren
- **Zustand:**
  - `minimizing` wird gesetzt, wenn der Executor `SW_MINIMIZE` für den Nutzer schickt
    (`platform.rs:709-712`).
  - Gelöscht wird es durch `SW_MAXIMIZE`, durch jedes Wiederherstellen des Executors (`restore`,
    `show` mit `deferred_restore` oder nach Minimieren-Verstecken), durch `window_restored`
    und durch `forget_window`.
  - `unmaximize_restored` wird gesetzt, wenn `unmaximize_now` wegen `minimizing` nicht
    wiederherstellen darf (`:440-447`). Gelöscht wird es in `window_restored` (`:877-883`) und
    in `forget_window`.
- **Reihenfolgen:**
  - Der Worker kommt vor dem Minimieren: `restore_to_normal` sieht kein `IsIconic` und tut
    nichts (`worker.rs:410-413`). Das Fenster wird minimiert und kommt beim Wiederherstellen
    maximiert. `window_restored` sieht `unmaximize_restored` und `IsZoomed` und beendet die
    Maximierung. Kurz ist das Fenster maximiert sichtbar, das ist hinnehmbar und so
    dokumentiert („at the latest when you restore it“).
  - Der Worker kommt nach dem Minimieren: Die Platzierung wird ohne Zeigen geändert, das Fenster
    kommt normal zurück. `window_restored` findet `IsZoomed` falsch und positioniert wie bisher.
  - Der Nutzer stellt vor dem Worker wieder her: wie im ersten Fall, über `window_restored`.
  - Modus `hide`: `show` mit `SW_SHOWNA` lässt `minimizing` stehen. Ein wartendes Minimieren
    läuft danach und minimiert das sichtbare Fenster, wie der Nutzer es wollte.
- **Stopp:** Tessera zeigt alle selbst versteckten Fenster. Ein vom Nutzer minimiertes Fenster
  bleibt minimiert; das prüft das Orakel der Simulation nach `Stop`. Ging die Änderung der
  Platzierung beim Beenden verloren, kommt das Fenster später maximiert zurück. Das ist sein
  Zustand vor Tessera.
- **Spiegel** (`sim.rs:1164-1240`, `:1277-1295`, `:1539-1580`): Er entspricht dem Executor in
  allen Punkten.
  - Gesetzt wird nur, wenn das Fenster sichtbar ist.
  - Gelöscht wird in den drei Wiederherstellen-Wegen, bei `Maximize`, in `forget_window` und in
    `window_restored`.
  - Der neue Zweig in `exec_unmaximize_now` und die Prüfung in `window_restored` stimmen mit dem
    Executor überein, mit `flags.minimized`/`maximized` statt `IsIconic`/`IsZoomed`.
  - `release_window` löscht die Mengen in beiden nicht.
- **Restrisiko:** P3v10-N2.

### `cfe3a8b`: Stackbar
- **Lebensdauer des Icon-Threads:**
  - Der Thread startet mit der ersten Anfrage. Er läuft `for (path, size) in rx` und endet,
    sobald der `IconLoader` fallen gelassen wird.
  - Der `IconLoader` liegt in `Stackbars` im Thread-Local `STACKBARS` des UI-Threads, wird also
    beim Ende des UI-Threads fallen gelassen.
  - Der Thread hält eine Kopie des `UiHandle`. Dessen `send` nutzt `PostMessageW`, blockiert also
    nicht. Nach dem Ende des UI-Threads schlagen `send` und `PostMessageW` still fehl.
  - Hängt der Thread in `PrivateExtractIconsW` auf einem toten Netzpfad, wartet niemand auf
    ihn. Das Prozessende beendet ihn.
  - Panikt der Thread, gibt `request` danach `false` zurück, und der Tab bleibt ohne Icon.
  - Es gibt keinen Zyklus.
- **Größe der Zwischenspeicher:** `class_icons` und `exe_icons` haben je höchstens 256 Einträge
  (`MAX_CACHED_ICONS`, `stackbar.rs:132`). Beim Überlauf werden sie geleert.
  - Ein Eintrag ist höchstens 64 × 64 × 4 B (Icon bei 400 %) groß, zusammen also unter 8 MB,
    praktisch weit weniger.
  - Geleert werden auch Einträge, die gerade laden. Sie werden beim nächsten `set` einmal neu
    angefragt; Doppelte sind durch die Zahl der Tabs begrenzt.
  - `windows` (Handle → Programm und Klasse) enthält nur Fenster mit Tab (`:317`).
- **Icons nach dem Schließen:** `windows` vergisst das Handle beim nächsten `set`, die Icons
  bleiben nach Programm, Klasse und Größe. Ein später wiederverwendetes Handle bekommt also
  Programm und Klasse neu.
- **Icon nach Programm und Klasse:** Ein Klassen-Icon gehört zur Klasse eines Moduls. Zwei
  Prozesse derselben Exe haben dasselbe. Schlägt `window_process_path` fehl, ist das Programm
  leer, und das Fenster bekommt höchstens ein Klassen-Icon.
- **Akzent:** `active` kommt aus dem Kern: `monitor_focused && ci == focused`
  (`core/src/wm/mod.rs:1624`). Das berücksichtigt `focused_floating` nicht (N1).
- **Fehlschlag beim Zeichnen:** Der Platz wird versteckt, mit leeren Zielen. Er kommt erst wieder,
  wenn das Zeichnen gelingt (`SWP_SHOWWINDOW`).

## Ausgeführte Prüfungen
- **Stand:** Worktree per `git reset --hard dev` auf `c863fe7`; Windows 11 (26200),
  `cargo +1.97.0`. Freier Platz auf F: vor den Builds 94 GB.
- **Diffs gelesen:**
  - `git show 086c54a cfe3a8b`;
  - `platform.rs` (`show`, `hide`, `unmaximize`, `unmaximize_now`, `restore`, `release_*`,
    `window_restored`);
  - `worker.rs` (`restore_to_normal`), `manager.rs` (`on_raw`, `release_hidden`,
    `release_unmanaged`), `sim.rs` (Executor-Spiegel);
  - `stackbar.rs`, `app_icon.rs`, `ui.rs`.
- **Lints:** `cargo +1.97.0 fmt --all -- --check` sauber;
  `cargo +1.97.0 clippy -p tessera-core -p tessera-daemon -p tessera-config --all-targets --locked -- -D warnings`
  sauber. `x86_64-pc-windows-gnu` ist nicht installiert, nicht geprüft.
- **Tests:** `cargo +1.97.0 test -p tessera-daemon --release`: Bibliothek 262 bestanden, 3
  ignoriert. Grün sind auch `picture_in_picture_example` und `review_p8a1` bis `review_p8a6`
  (11, 6, 10, 9, 7 + 1 ignoriert, 5).
- **Simulation** (Release):
  - Modus `hide`: `PROPTEST_CASES=10000` in 502 s grün, danach 2 × 2 500 in je etwa 200 s grün.
    Zusammen 15 000 Fälle.
  - Modus `minimize`: `PROPTEST_CASES=10000` rot nach 653 Fällen (P3v10-N3; Seed in
    `review-tests/open-random-desktop-sessions-minimize.txt`). Danach 4 × 2 500 in je etwa
    205 s, zusammen 10 000 Fälle, grün.
  - Die Datei `proptest-regressions/manager/sim.txt` habe ich danach zurückgesetzt.
- **Eingrenzung von N3:** Derselbe Fall ist rot mit dem Simulator von `e02083e` (vor
  `086c54a`) und zusätzlich mit `rules.rs`, `window.rs`, `wm/mod.rs` und `win/info.rs` von
  `abe3cf7` (vor `f5be433`). Er stammt also nicht aus den geprüften Commits.
- **Eigene Tests:** `review-tests/phase-3-attempt-10-sim.rs`. Für den Lauf per `include!` am
  Ende von `crates/daemon/src/manager/sim.rs` eingebunden und danach wieder entfernt.
  - grün:
    `p3v10_ok_a_window_closed_to_the_tray_after_the_minimize_command_ends_like_after_a_title_bar_minimize`
    (beide Modi; Minimieren über die Titelleiste und mit dem Befehl enden gleich: gekachelt,
    nicht maximiert);
  - rot: `p3v10_bug_seed_8a206090_believed_hidden_but_visible` (N3).

  Dazu der Kerntest zu N1 in `review-tests/phase-1-attempt-11.rs`.
- **Nichts gestartet:** Es lief kein Tessera-Programm, es entstand kein sichtbares Fenster.
  Gezeichnet wurde nur offscreen.
- **Aufräumen:** `sim.rs` und `sim.txt` zurückgesetzt, `cargo clean` am Ende.

## Gefundene Probleme

### Kritisch, Hoch, Mittel
Keine.

### Niedrig

**P3v10-N1 – Der Akzent bleibt am Stapel, wenn ein schwebendes Fenster den Fokus hat**
- Fundstelle: `crates/core/src/wm/mod.rs:1624`: `active: monitor_focused && ci == focused`.
  `Workspace::focused_window` (`model.rs:328-330`) bevorzugt `focused_floating`.
- **BESTÄTIGT** (`p1v11_bug_a_focused_floating_window_leaves_the_accent_on_the_stack`):
  - Ausgangslage: zwei Fenster gestapelt, ein drittes schwebt und hat den Fokus.
  - `stackbars()[0].active` ist `true`. Der Stapel zeigt den vollen Akzent, und der Rand des
    schwebenden Fensters zeigt ebenfalls den Fokus.
- Das widerspricht `docs/configuration.md:481-483` („Only the stack with the focus shows its
  visible tab in `focused_background`“).
- Gleiches gilt, wenn ein nicht verwaltetes Fenster oder der Desktop den Fokus hat.
- Fix: `active` nur setzen, wenn `focused_floating` leer ist und das Vordergrundfenster zum
  Stapel gehört. Ein Fokuswechsel zum schwebenden Fenster ändert dann die Stackbar-Menge und
  zeichnet einmal neu.

**P3v10-N2 (vermutet, nicht reproduziert) – `minimizing` kann ein Fenster überleben, das der Kern losgelassen hat**
- Fundstelle:
  - `crates/daemon/src/win/platform.rs:848-863`: `release_window` löscht `minimizing` und
    `unmaximize_restored` nicht.
  - `crates/daemon/src/manager.rs:1041-1044`: `window_restored` nur für verwaltete Fenster.
  - `platform.rs:440-447`: `unmaximize_now` verlässt sich auf `minimizing`.
- Möglicher Ablauf:
  1. Ein Fenster wird mit `minimize` minimiert.
  2. Der Kern hört auf, es zu verwalten, solange es minimiert ist, etwa durch Reload mit einer
     `ignore`-Regel oder eine Laufzeitregel.
  3. Der Nutzer stellt es wieder her. Das löst kein `window_restored` aus.
  4. Später wird das Fenster maximiert wieder verwaltet.
  5. Das `Unmaximize` des Kerns ändert dann nur die Platzierung, und das Fenster bleibt
     maximiert über dem Layout, bis zum nächsten Wiederherstellen.
- Der naheliegende Weg ist sicher: in den Tray geschlossen und zurückgeholt. Der Kern behält das
  Fenster, mein Test ist grün.
- Fix: `minimizing` in `release_window` löschen, wenn das Fenster nicht minimiert ist. Oder
  `window_restored` auch für Fenster rufen, die der Executor in `minimizing` führt.

**P3v10-N3 – Simulation `minimize`: „believed hidden but visible“ nach einem Zeigen der Anwendung (vorhanden vor den geprüften Commits)**
- Seed `cc 8a206090…` (`review-tests/open-random-desktop-sessions-minimize.txt`), Minimalfall:
  1. Ein Fenster (`App`) liegt auf Arbeitsbereich 0. `alt+2` wechselt den Arbeitsbereich, das
     Fenster wird per `SW_SHOWMINNOACTIVE` versteckt; die Anfrage wartet noch.
  2. `close-workspace` und `manage` folgen.
  3. Die Anwendung versteckt ihr Fenster.
  4. Ein zweites Fenster derselben Anwendung erscheint und wird mit ihm gestapelt.
  5. Das wartende Minimieren läuft und zeigt das Fenster minimiert.
  6. Die Anwendung zeigt und aktiviert es wieder.
  7. Der Kern hält es für versteckt und gibt den Fokus dem anderen Fenster. Der Executor setzt
     es aber über `window_restored` auf seine Kachel (0, 0, 1920 × 1040). Zwei Fenster des
     Stapels sind sichtbar.
- Vermutete Ursache:
  - `close-workspace` erzeugt `Show(0x118)`. Das Fenster ist von der Anwendung versteckt, also
    schickt der Executor nichts (`platform.rs:153-154`, `undo_hide_of` gibt `false`;
    `show` `:341-353`).
  - Der Kern wartet trotzdem auf ein Echo und hält das spätere `MinimizeEnd` der Anwendung für
    dieses Echo.
- Rot auch mit dem Simulator vor `086c54a` und dem Kern vor `f5be433` (siehe oben), also älter.
  Selten: einmal in etwa 10 650 Fällen.
- Folge: Ein Fenster des Stapels liegt sichtbar über dem vorderen, bis der Nutzer einen Tab
  wechselt.
- Fix: Wenn `show` nichts schickt, dem Kern melden, dass kein Echo kommt (wie
  `release_hidden`). Oder im Kern ein `MinimizeEnd` mit Aktivierung bei einem selbst versteckten
  Fenster als Zeigen durch die Anwendung werten.

## Nur am echten Desktop prüfbar
- **Akzent:** wie Akzentlinie, Overlay-Rand und Ecken an mehreren Stapeln zusammen wirken.
- **Icons:** ein verzögertes Icon bei einer Exe auf einem langsamen Netzlaufwerk.
- **Reihenfolge:** ob `SetWindowPlacement` mit `SW_SHOWMINNOACTIVE` an einem Fenster, dessen
  `SW_MINIMIZE` gerade läuft, ohne sichtbares Zwischenbild bleibt.
- Unverändert: R3-4, R3-7.

## Begründung der Note
- **`086c54a`** behebt einen echten Wettlauf, ohne einen neuen zu öffnen: beide Reihenfolgen
  von Worker und Minimieren und das Wiederherstellen durch den Nutzer sind abgedeckt. Der
  Simulator spiegelt den Executor genau.
- **`cfe3a8b`** schließt alle fünf Befunde aus Versuch 9:
  - Der Akzent zeigt den fokussierten Stapel.
  - Kein Datei-I/O mehr auf dem Plattform-Thread.
  - Die Caches sind begrenzt und überleben Workspace-Wechsel.
  - Keine veralteten Klickziele.
  - Meine Tests sind übernommen.
- **Abzüge:**
  - der schwebende Fokus beim Akzent (N1);
  - ein vermutetes Restrisiko in `minimizing` (N2);
  - ein älterer, seltener Fall der Simulation, den diese Prüfung mit 10 000 Fällen gefunden hat
    (N3).

Rechnerisch **8.825 ≈ 8.8**. **BESTANDEN.**

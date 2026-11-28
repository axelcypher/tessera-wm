# Review Phase 3 – Windows-Daemon (Versuch 15, Nachtrag, kurz: Fenster unter gedrückter Maustaste; mitgeprüft Phase 1)
**Note: 8.4 / 10** — NICHT BESTANDEN (Schwelle 8.5)

Kurzes Review des Commits `952e78a` auf `dev` (Anlass: Meldung des Auftraggebers, dass Tessera
ein Fenster sofort kachelt, wenn man einen Tab aus Chrome herauszieht oder zwischen Fenstern
verschiebt). Neu: Der Daemon meldet `Event::WindowHeld`, wenn ein nicht verwaltetes Fenster bei
gedrückter primärer Maustaste erscheint, aktiviert oder umbenannt wird
(`Platform::primary_button_down`, unter Windows `GetAsyncKeyState` mit `SM_SWAPBUTTON`). Der Core
verwaltet es nicht vor einem `Event::Recheck`. Der Daemon prüft alle 100 ms und schickt den
Recheck nach dem Loslassen, spätestens nach 30 s. Der Befehl `manage` übernimmt das Fenster sofort.
Geändert sind `crates/core/src/{event.rs, wm/mod.rs, wm/events.rs}`,
`crates/daemon/src/{manager.rs, platform.rs, win/platform.rs}`, Tests, `docs/configuration.md`
und `CHANGELOG.md`. Kriterien und Gewichte wie in Versuch 13/14.

Am Produktcode habe ich nichts geändert. Meine Tests liegen in
`review-tests/phase-3-attempt-15.rs` (eine Makro-Gruppe). Zum Ausführen habe ich sie temporär per
`include!` an `crates/daemon/src/manager/tests.rs` angehängt. Danach habe ich die Datei aus einer
Sicherungskopie zurückgesetzt, ebenso zwei Mutationen in `wm/events.rs` (siehe unten);
`git status` zeigt nur die neue Testdatei und diesen Bericht.

## Bewertung nach Kriterien
| Kriterium | Gewicht | Teilnote | Begründung |
|---|---|---|---|
| Korrektheit & Robustheit | 35 % | 8.0 | Der Zustand `held` ist sauber geführt: Er wird beim Recheck, bei der Zerstörung, in `forget` und nach Ablauf entfernt. Wiederverwendete Handles, ein verlorener Recheck, ein hängender Tastenwert und das Zusammenspiel mit `slow-start` über den gemeinsamen Timer stimmen. Fällt `GetAsyncKeyState` aus, gilt das alte Verhalten. Abzug: Wo man das Fenster fallen lässt, zählt nicht mehr. Es landet auf dem fokussierten Monitor an der Standardstelle, und je nach Timing entscheidet doch der Ablageort (P3v15-N1, Mittel). |
| Feature-Vollständigkeit | 20 % | 8.2 | Der Hauptfall ist abgedeckt: Tab herausziehen, an ein anderes Fenster andocken, wieder herausziehen, loslassen. Dazu kommen die 30-s-Grenze und `manage`. Es fehlen der Ablageort (N1) und der Fall, dass das ganze Fenster an seinem einzigen Tab gezogen wird; dort schließt das Layout die Lücke noch während des Ziehens (P3v15-N2). |
| Testqualität & Abdeckung | 15 % | 8.5 | Vier Core- und drei Daemon-Tests decken die Zustandsführung gut ab. Zwei Mutationen (Neustart der slow-start-Verzögerung entfernt, Aufräumen in `on_destroyed` entfernt) lassen je einen Test scheitern. Es fehlt der Move-Loop (`MoveSizeStart`/`MoveSizeEnd` des gehaltenen Fensters) und damit N1, ebenso ein Test für `manage` während des Haltens (P3v15-N5). |
| Performance / geringe Last | 10 % | 9.3 | `primary_button_down` wird erst nach den billigen Prüfungen aufgerufen (nicht verwaltet, passende Ereignisart). Gepollt wird nur, solange ein Fenster gehalten wird, alle 100 ms, mit zwei billigen Systemaufrufen. Kein Blur, kein Hook, kein zusätzlicher Thread. |
| Codequalität | 10 % | 9.1 | Klein und gut kommentiert. Der `SAFETY`-Kommentar ist vorhanden, kein `unwrap`/`expect` im Produktcode. Die Logik liegt im Core, testbar, die Plattform liefert nur den Tastenzustand. |
| Dokumentation | 10 % | 8.4 | `configuration.md`, CHANGELOG und Doc-Kommentare sind klar. Abzug: Firefox, VS Code und Windows Terminal stehen als Beispiele drin, obwohl sie das neue Fenster nach meinem Kenntnisstand erst beim Loslassen erzeugen (P3v15-N3). Für den echten Ablauf unter Windows fehlt ein Punkt in der Checkliste (P3v15-N4). |

Rechnung: 0.35·8.0 + 0.20·8.2 + 0.15·8.5 + 0.10·9.3 + 0.10·9.1 + 0.10·8.4
= 2.800 + 1.640 + 1.275 + 0.930 + 0.910 + 0.840 = **8.395 ≈ 8.4**

Nicht bestanden ist der Nachtrag wegen N1. Das eigentliche Ziel erreicht er: Während des Ziehens
springt das Layout nicht mehr. Im selben Ablauf verschlechtert er aber etwas. Wer einen Tab auf
den zweiten Monitor zieht und loslässt, sieht das Fenster jetzt auf den fokussierten Monitor
zurückspringen. Vorher hat der Ablageort entschieden (eigener Vergleichstest). Der Auftraggeber
arbeitet mit mehreren Monitoren, und je nach Timing fällt das Ergebnis verschieden aus. Die
Behebung ist überschaubar (siehe N1).

## Status früherer Befunde
Die Änderung berührt keinen offenen Befund. P3v12-N1 (niedrig) und R3-7 bleiben offen. P3v14-N1
bis N3 sind laut README behoben, aber nicht nachgeprüft; dieser Nachtrag ändert daran nichts.

## Geprüft
1. **Zustandsführung im Core:** `WindowHeld` trägt ein Fenster nur ein, wenn es weder verwaltet
   noch schon eingetragen ist, und fordert dann einen Recheck nach 100 ms an
   (`events.rs:45-51`). `try_manage` ist die einzige Stelle, an der verwaltet wird. Die Sperre
   steht dort vor den Regeln und vor `slow-start` (`mod.rs:1343-1352`), also greift sie für
   `on_shown`, `on_focused`, `on_restored`, `on_title_changed` und den Neustart gleichermaßen.
   `forced` (`manage`) umgeht sie. Aufgeräumt wird beim Recheck (`events.rs:27`), in
   `on_destroyed` (`:375`), in `forget` (`mod.rs:1189`) und nach Ablauf in `try_manage`.
   Ein abgelaufener Eintrag ohne weiteren Versuch verschwindet spätestens mit dem nächsten
   Timer des Daemons. `on_hidden` räumt für nicht verwaltete Fenster `slow_start` auf, `held`
   nicht; das ist unschädlich, weil der Timer weiterläuft.
2. **Gemeinsamer Timer `TimerKey::Recheck`:** Solange ein Fenster gehalten wird, fordert der
   Core keinen anderen Recheck an (die Sperre steht vor `slow-start`). Wird ein Fenster mit
   laufender slow-start-Verzögerung gehalten, ersetzt der 100-ms-Timer den der Verzögerung; der
   Recheck nach dem Loslassen startet die Verzögerung neu (`events.rs:31-40`). Erscheint ein
   slow-start-Fenster schon unter gedrückter Taste, beginnt die Verzögerung erst nach dem
   Loslassen (eigener Test). Beides ist richtig. Die Frist `deadline_ms` der Verzögerung wird dabei
   nicht verlängert. Nach langem Halten verwaltet deshalb schon die nächste Aktivierung das
   Fenster; das ist vertretbar.
3. **Wiederverwendung von Handles:** `RawKind::Destroyed` wird auch für nicht verwaltete Fenster
   weitergegeben, und `on_destroyed` löscht den Eintrag. Geht die Meldung verloren, findet der
   Timer das Fenster nicht mehr (`is_window`) und meldet die Zerstörung selbst. Bekommt ein neues
   Fenster den Handle, wird es normal verwaltet.
4. **Fälschlich zurückgehaltene Fenster:** Jeder Klick auf ein nicht verwaltetes Fenster
   (Taskleiste, Desktop, Werkzeugfenster) trägt es kurz ein. Nach dem Loslassen bewertet
   `try_manage` es neu. Das ist dieselbe Prüfung, die `on_focused` ohnehin macht
   (sichtbar, nicht minimiert), die Meldung in `note_kept_ignored` ist entprellt. Ein normal
   geöffnetes Fenster wird höchstens bis zum Loslassen (plus 100 ms) zurückgehalten, etwa ein
   Explorer-Fenster nach einem schnellen Doppelklick. Nie verwaltet wird keines: Nach dem
   Recheck ist der Eintrag weg, und ein späteres Zeigen verwaltet das Fenster normal (eigener
   Test). Fenster im Satz `unmanaged` bleiben unverwaltet.
5. **Fokus und Vordergrund während des Haltens:** `on_focused` merkt sich das gehaltene Fenster
   als Vordergrundfenster (Leiste, `manage`). Der Baumfokus und die Fokus-Historie bleiben
   unverändert, und Tessera stiehlt keinen Fokus. Nach dem Recheck setzt `place_new` den Fokus im
   Baum, weil das Fenster das Vordergrundfenster ist. Wie beim slow-start-Pfad ruft der Recheck
   `note_focus` nicht auf; das bleibt folgenlos, bis der nächste Fokuswechsel kommt.
6. **Echter Chrome-Ablauf** (nach meiner Kenntnis von Chromium unter Windows: neues Fenster
   anzeigen, aktivieren, System-Move-Loop über `WM_SYSCOMMAND/SC_MOVE`; beim Andocken verbergen,
   nach dem Ziehen zerstören):
   - *Tab herausziehen:* `Shown`, `Uncloaked`, `Foreground` und `NameChanged` unter gedrückter
     Taste halten das Fenster an. `MoveSizeStart`/`MoveSizeEnd` eines nicht verwalteten Fensters
     rufen nur `moved_by_user` auf. Abgedeckt.
   - *Über anderem Fenster andocken:* Das verborgene Fenster wird nach dem Loslassen bewertet
     (unsichtbar, also ignoriert) und später zerstört. Abgedeckt (Test des Commits).
   - *Wieder herausziehen:* Der Eintrag besteht weiter, solange die Taste gedrückt ist (der Timer
     prüft `is_window`, nicht die Sichtbarkeit). Abgedeckt.
   - *Als eigenes Fenster fallen lassen:* Es wird verwaltet, aber nach den Regeln für neue
     Fenster, nicht am Ablageort; je nach Timing doch am Ablageort (N1).
   - *Das ganze Fenster ziehen, wenn nur ein Tab da ist:* Das Fenster ist verwaltet, also greift
     die Änderung nicht. Der Ablauf ist der eines normalen Ziehens. Dockt man an ein anderes
     Fenster an, verbirgt Chrome das gezogene Fenster. Der Core vergisst es, und das Layout
     schließt die Lücke, während die Taste noch gedrückt ist. Zieht man es wieder heraus, wird es
     gehalten (eigener Test, N2).
   - Firefox (und nach meinem Kenntnisstand VS Code und Windows Terminal) erzeugen das Fenster
     erst beim Loslassen; dort ändert sich nichts, das Fenster wird wie bisher sofort verwaltet.
     Der Auftraggeber sollte das am Rechner bestätigen (N3, N4).
7. **Windows-Code:** `GetAsyncKeyState` liest die physischen Tasten, deshalb ist die Abfrage von
   `SM_SWAPBUTTON` richtig. Das Vorzeichen (`< 0`, höchstes Bit) stimmt. Auf einem anderen
   Desktop (UAC, Sperrbildschirm) liefert die Funktion 0, dann gilt das alte Verhalten. Bleibt der
   Wert hängen, greift die 30-s-Grenze.
8. **Prüfungen:** `cargo fmt --all -- --check` ist sauber.
   `cargo clippy -p tessera-core -p tessera-daemon --all-targets --no-deps -- -D warnings` ist
   sauber, ebenso mit `--target x86_64-pc-windows-gnu` (nur die bekannte `windres`-Warnung des
   Build-Skripts). `cargo test -p tessera-core -p tessera-daemon`: Core-Lib 452 (1 ignoriert),
   Daemon-Lib 274 (2 ignoriert) und alle Integrationstests grün.
9. **Mutationen** (zurückgesetzt): Ohne den Neustart der slow-start-Verzögerung scheitert
   `held_slow_start_window_keeps_its_delay`. Ohne `held.remove` in `on_destroyed` scheitert
   `held_window_that_is_destroyed_is_forgotten`.
10. **Eigene Tests** (`review-tests/phase-3-attempt-15.rs`), alle grün (sie halten das heutige
    Verhalten fest):
    `p3v15_bug_torn_tab_dropped_on_the_second_monitor_lands_on_the_focused_one`,
    `p3v15_bug_placement_depends_on_whether_the_move_end_comes_before_the_poll`,
    `p3v15_info_without_the_hold_the_drop_decides`,
    `p3v15_info_single_tab_window_attached_and_detached_during_the_drag`,
    `p3v15_ok_manage_command_takes_a_held_window`, `p3v15_ok_click_on_an_ignored_window_while_held`,
    `p3v15_ok_slow_start_delay_runs_after_the_release`, `p3v15_ok_hidden_at_release_and_shown_later`.

## Befunde
### Kritisch / Hoch
Keine.

### Mittel
- **P3v15-N1 – Der Ablageort des herausgezogenen Tabs zählt nicht, je nach Timing doch**
  (`crates/core/src/wm/events.rs:26-43` → `try_manage` → `place_new`,
  `crates/core/src/wm/mod.rs:1475-1478`; `crates/daemon/src/manager.rs:1341-1348`). Nach dem
  Loslassen verwaltet der Recheck das Fenster wie ein neues. Es landet auf dem fokussierten
  Monitor (`new_window_monitor = "focused"` ist Standard). Der Fokus liegt dabei noch beim
  Quellfenster, weil `on_focused` für das gehaltene Fenster nichts im Baum ändert. Eingefügt wird
  es an der Standardstelle (`new_window_position`). Wer einen Tab auf den zweiten Monitor zieht
  und loslässt, sieht das Fenster auf den ersten zurückspringen. Vor dem Commit endete derselbe
  Ablauf als Ziehen eines verwalteten Fensters, und der Ablageort hat entschieden (Test
  `p3v15_info_without_the_hold_the_drop_decides`). Dazu kommt das Timing:
  `GetAsyncKeyState` sieht das Loslassen sofort. `MoveSizeEnd` meldet Windows erst, wenn die
  Anwendung das Loslassen verarbeitet hat, und Chrome ist beim Ablegen beschäftigt. Kommt der
  Recheck zuerst, wird das Fenster verwaltet und auf den ersten Monitor gelegt. Das späte
  `MoveSizeEnd` gilt dann als Ende eines Ziehens (`tiled_drag_end`) und legt es wieder auf den
  zweiten Monitor. Das Layout springt also beim Ablegen zweimal, und das Ergebnis hängt vom
  Zufall ab (Test `p3v15_bug_placement_depends_on_whether_the_move_end_comes_before_the_poll`).
  Vorschlag: Der Daemon merkt sich ein `MoveSizeStart` des gehaltenen, nicht verwalteten Fensters
  und schickt den Recheck erst nach dessen `MoveSizeEnd` (die Taste bleibt zusätzlich Bedingung,
  die 30-s-Grenze bleibt). Der Core legt ein so freigegebenes Fenster dorthin, wo es abgelegt
  wurde: auf den Monitor unter dem Cursor (`monitor_at(cursor)`, ersatzweise den des Rechtecks)
  und, wenn möglich, an die Stelle wie bei `tiled_drag_end`. Dafür könnte `Event::Recheck` einen
  Cursor mitbringen, oder ein eigenes Ereignis wie `WindowReleased { window, cursor }`. Die
  beiden `bug`-Tests lassen sich dann umdrehen.

### Niedrig
- **P3v15-N2 – Das ganze Fenster an seinem einzigen Tab ziehen: Das Layout springt beim
  Andocken weiter** (`crates/core/src/wm/events.rs:359-371`, `on_hidden`: „window hid itself“).
  Chrome verbirgt das gezogene Fenster, sobald es über der Tab-Leiste eines anderen Fensters
  andockt. Der Core vergisst es sofort, und die übrigen Fenster rücken zusammen, während die
  Taste noch gedrückt ist. Zieht man es wieder heraus, wird es gehalten (das ist gut). Das
  entspricht dem Verhalten vor dem Commit, ist aber der zweite Teil der Meldung („ein Tab von
  einem Fenster in ein anderes ziehen“). Commit und Doku erwähnen ihn nicht. Vorschlag: Wird ein
  verwaltetes Fenster während des Ziehens (`dragging == Some(w)`) von seiner Anwendung verborgen,
  das Vergessen bis zum Loslassen aufschieben. Alternativ die Grenze in der Doku nennen.
- **P3v15-N3 – Die Beispiele in der Doku gehen zu weit** (`docs/configuration.md:888-892`).
  Genannt werden „Chrome, Edge, Firefox, VS Code or Windows Terminal“. Firefox erzeugt das neue
  Fenster erst beim Loslassen, VS Code (eigene Editorfenster) und Windows Terminal nach meinem
  Kenntnisstand ebenso. Dort greift die Änderung nicht; das schadet nicht, weil das Fenster ohnehin
  erst nach dem Ziehen erscheint. Vorschlag: „Chromium-based browsers such as Chrome or Edge, and
  other applications that open the new window while you drag“. Den Ablageort (N1) bzw. die
  Einfügestelle nennen, sobald er festgelegt ist.
- **P3v15-N4 – Kein Punkt in der Test-Checkliste** (`HANDOFF.md:118`). Der Ablauf hängt an
  Verhalten, das sich nur unter Windows prüfen lässt: Reihenfolge und Zeitpunkt der WinEvents
  von Chrome, `GetAsyncKeyState` während des Move-Loops, vertauschte Tasten, Touchpad und Touch.
  Vorschlag: ein Punkt mit Tab herausziehen, andocken, wieder herausziehen, auf dem zweiten
  Monitor fallen lassen, Einzeltab-Fenster ziehen, Edge, mit vertauschten Tasten.
- **P3v15-N5 – Die Tests bilden den Move-Loop nicht ab**
  (`crates/daemon/src/manager/tests.rs:724-803`). Kein Test des Commits schickt
  `MoveSizeStart`/`MoveSizeEnd` für das gehaltene Fenster, keiner nutzt zwei Monitore, und die
  in der Doku zugesagte sofortige Übernahme durch `manage` ist nicht getestet. Deshalb fiel N1
  nicht auf. Meine Tests in `review-tests/phase-3-attempt-15.rs` decken das ab und sind zur
  Übernahme gedacht (die beiden `bug`-Tests nach der Behebung umgedreht).

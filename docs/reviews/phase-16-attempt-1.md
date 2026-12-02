# Review Phase 16 – Always on top in Fensterregeln (Versuch 1)
**Note: 8.9 / 10** — BESTANDEN (Schwelle 8.5)

## Zusammenfassung
Geprüft wird Commit `b7c2392` („feat(rules): always_on_top keeps a window above the others, or
not“) auf dem Branch `claude/project-thread-hhets7`, Basis `origin/dev` = `c935706`. Die Änderung
umfasst 22 Dateien mit +728/−33 Zeilen. Neu ist der Schlüssel `always_on_top` (bool, optional) in
`[[rules]]` und `[[rules.windows]]`.

Wunsch des Auftraggebers: „Ich will in rules festlegen können, ob ein Fenster immer toplevel
bleibt oder nicht.“ Gemeint ist: per Regel erzwingen (`true`), aktiv wegnehmen (`false`), ohne
Angabe bleibt alles wie bisher, und die Einstellungsanwendung kennt den Schlüssel.

Was gut ist:
- **Die Zustandsführung im Kern ist schlank und stimmig.** `topmost_state` merkt sich pro Fenster
  den ursprünglichen und den zuletzt gesetzten Zustand (`TopmostChange`, `wm/mod.rs:188-201`).
  `apply_topmost` (`wm/mod.rs:1904-1946`) setzt nur bei Abweichung, korrigiert eine App, die
  zurückstellt, begrenzt das auf 4 Anfragen in 10 s und gibt den Zustand zurück, wenn keine Regel
  ihn mehr verlangt. Die Rückgabe greift auch bei `release`, beim Beenden (`shutdown_effects`) und
  für Fenster, die die App versteckt hat. Zerstörte Fenster verlieren ihren Eintrag
  (`events.rs:359`), ein wiederverwendetes Handle beginnt neu (eigener Test
  `p16_reused_handle_starts_afresh`).
- **Kern und Recovery-Liste des Daemons stimmen überein.** `Tracked::set_topmost`
  (`recovery.rs:149-163`) leitet den Rückgabewert aus der ersten Anfrage ab. Das ist gültig, weil
  der Kern nur abweichende Zustände anfragt. Eine Anfrage zurück auf diesen Wert entfernt den
  Eintrag. Damit decken sich „Kern hat etwas zurückzugeben“ und „Liste hat einen Eintrag“, auch
  im Sonderfall `a_fresh_change_gives_back_the_state_of_that_moment`. Beenden (`restore_desktop`
  ohne Doppelungen), `emergency_restore`, Start nach Absturz (Identitätsprüfung, danach setzt der
  Kern neu) und `prune_tracked` sind abgedeckt. Neue Felder in der Datei sind abwärtskompatibel
  (`serde(default)`, leer nicht geschrieben).
- **Der Windows-Aufruf ist passend gewählt.** `SetWindowPos(HWND_TOPMOST|HWND_NOTOPMOST)` mit
  `SWP_NOMOVE | SWP_NOSIZE | SWP_NOACTIVATE | SWP_ASYNCWINDOWPOS` blockiert nicht, aktiviert nicht
  und lässt bewusst `SWP_NOOWNERZORDER` weg, damit besitzte Fenster folgen. Erhöhte Fenster
  verwaltet Tessera ohne eigene Erhöhung ohnehin nicht (`commands.rs:1260`, `window.rs:80`). Der
  Doku-Satz dazu ist also richtig, auch wenn er praktisch nie greift.
- **Wechselwirkungen sind sauber.** Pause schiebt das Setzen auf, nach dem Fortsetzen wird
  angewandt. Sticky- und Scratchpad-Fenster sowie Fenster auf versteckten Workspaces bekommen den
  Zustand. `implies_management` hebt ein Community-`ignore` auf. Die Schichtung folgt „letzte
  Regel gewinnt“, Varianten überschreiben die Regel (eigene Tests bzw. vorhandene).
- **Die Einstellungsanwendung ist vollständig angebunden.** Dreiwertiges Feld „Always on top“
  unter „More options“ (generisches `Option<bool>`-Feld wie `titlebar`), Zählung in
  `more_options_set`, Variantentitel „always on top“/„not on top“, `no_effect` bei Ignore,
  `combine`-Gruppen und `FIELDS`. Texte stehen in `strings.rs` und in der Einstellungsliste.
- **Alles ist grün:** fmt, clippy, 1 764 Tests, Property-Tests des Kerns und der
  Daemon-Simulation (Zahlen unter *Ausgeführte Prüfungen*). Meine eigene Property-Variante mit
  unabhängigem Orakel ist ebenfalls grün; sie deckt `false`, App-Änderungen, Neuladen, `manage`
  und `unmanage`, App-Hide/Show und wiederverwendete Handles ab.

Was offen bleibt (alle Niedrig):
- **P16-N1:** Asynchrones `SetWindowPos` und veraltete Berichte. Berichte, die vor der Ausführung
  gelesen werden, zählen als „App stellt zurück“ und verbrauchen die Korrekturen. Nach einem
  Absturz kann der Neustart den alten Zustand lesen und die Regel bis zum nächsten Bericht nicht
  anwenden.
- **P16-N2:** Variante `always_on_top = false` für ein **verwaltetes besitztes** Fenster
  (Dialog), dessen Besitzer `true` hat. Unter Windows ist das unerfüllbar; beide Fenster werden
  im Takt der Begrenzung endlos umgeschaltet. Es gibt keine Warnung und keinen Doku-Satz.
- **P16-N3:** Doku-Ungenauigkeiten. Im ersten Zeitraum gibt es drei Korrekturen, nicht vier.
  Eine eigene `ignore`-Regel gibt das Fenster beim Neuladen nicht frei, gibt den Zustand aber
  trotzdem zurück.
- **P16-N4:** Testlücken. Das Property-Orakel prüft nur `true` an schwebenden Fenstern, ohne
  App-Änderungen und ohne veraltete Berichte. Die Simulation prüft nur nach dem Stopp.

## Bewertung nach Kriterien
| Kriterium | Gewicht | Teilnote | Begründung |
|---|---|---|---|
| Korrektheit & Robustheit | 35 % | 8.8 | Zustandsführung, Begrenzung und Rückgabe (Freigeben, Neuladen, Beenden, App-Hide, Zerstören, Handle-Wiederverwendung) stimmen. Kern und Recovery-Liste laufen nicht auseinander, auch nicht in meinem Zufallstest (20 000 Fälle) mit `false`, App-Änderungen und Neuladen. Keine Invariante verletzt in 12 × 20 000 Kern- und 2 × 2 000 Simulationsfällen. Abzug: P16-N1 (Wettlauf mit dem asynchronen Aufruf, v. a. beim Start nach Absturz) und P16-N2 (besitzte Fenster). |
| Erfüllung des Auftrags | 20 % | 9.3 | Erzwingen, Wegnehmen auch gegen die App, „ohne Angabe wie bisher“, Varianten und Einstellungsanwendung: alles umgesetzt und belegt. Die Beschränkung auf verwaltete Fenster ist begründet, konsistent mit `titlebar` und dokumentiert (Popups und Tool-Fenster brauchen `action = "manage"`). |
| Testqualität & Abdeckung | 15 % | 8.4 | 10 Kern-Szenarien, 2 Daemon-Tests (Absturz mit Neustart, wiederverwendetes Handle), Recovery-Unit-Test, Settings-Zählung, Simulation mit `float.exe` und Prüfung nach Stopp und Absturz. Das Orakel ist unabhängig (Zustand des simulierten OS gegen Konfiguration), aber schmal (P16-N4). Das Harness wendet `SetTopmost` sofort an; Asynchronität und besitzte Fenster sind nicht modelliert. |
| Konfiguration & Doku | 10 % | 8.7 | Schema, Regeltabelle, Variantenliste, eigener Abschnitt mit Beispielen und Grenzen, Community-Abschnitt, CHANGELOG (inkl. Downgrade-Hinweis), README, HANDOFF-Checkliste. Ungenau: Zahl der Korrekturen und Freigabe durch `ignore` (P16-N3); besitzte Fenster fehlen (P16-N2). |
| Einstellungsanwendung/Bedienung | 10 % | 9.0 | Dreiwertiges Feld an sinnvoller Stelle (vorne in „More options“), Hilfetext in der Tonalität der übrigen, Variantentitel, Zählung, `no_effect` bei Ignore, `combine`. Kein eigener Render- oder Interaktionstest des Felds (generisch, wie `titlebar`). |
| Codequalität | 10 % | 9.0 | Klein, gut kommentiert, folgt den Mustern von `titlebar_state` und `captionless`. Clippy sauber, `SAFETY`-Kommentar vorhanden. Kleinigkeiten: `burst` kodiert „schon geloggt“ als MAX+1; `manager.rs:971` berechnet die Identität vorab, obwohl `set_topmost` eine Closure annimmt. |

Gewichtet: 0.35·8.8 + 0.20·9.3 + 0.15·8.4 + 0.10·8.7 + 0.10·9.0 + 0.10·9.0 = 3.080 + 1.860 + 1.260 + 0.870 + 0.900 + 0.900 = **8.87 ≈ 8.9**

## Prüfung der Vorgaben
| Vorgabe | Ergebnis | Beleg |
|---|---|---|
| `always_on_top = true` erzwingt den Zustand | **stimmt** (verwaltete Fenster, gekachelt wie schwebend, auch versteckt) | `wm/mod.rs:1904-1946`; `always_on_top_rules_set_the_state_and_give_it_back_on_release`, eigene `p16_sticky_and_scratchpad_windows` |
| `false` nimmt den Zustand weg, auch wenn die App ihn selbst setzt | **stimmt**, Korrektur beim nächsten Bericht, begrenzt | `always_on_top_false_takes_it_away_until_tessera_stops`, `an_application_that_changes_it_back_is_corrected`, `always_on_top_corrections_are_limited`; Grenzen: P16-N1 |
| Ohne Angabe bleibt alles wie bisher | **stimmt**: kein Effekt für Fenster ohne Regel, auch nicht beim Beenden | `windows_in_the_requested_state_are_left_alone`; Orakel `assert_always_on_top` (`wm/tests.rs:2078`) und mein Orakel („`b.exe` nie verändert“) |
| Rückgabe beim Freigeben, Neuladen, Beenden | **stimmt** | `wm/mod.rs:1239-1246`, `693-700`; `when_the_rules_change_the_window_gets_its_own_state_back`, eigene `p16_reload_that_ignores_the_window_gives_its_state_back` |
| Absturz und Neustart, sauberes Beenden, `emergency_restore` | **stimmt** (Identitätsprüfung beim Start, Liste beim Beenden geleert) | `manager.rs:396-402`, `686-694`, `2110-2112`; `always_on_top_set_by_a_crashed_instance_is_given_back`, `always_on_top_of_a_reused_handle_is_left_alone`, Simulation `check_restored` |
| Fenstervarianten | **stimmt** | `rules.rs:781`, `validate.rs:403,434`; `always_on_top_in_window_variants_and_on_hidden_workspaces`; Grenze P16-N2 |
| Community-Regeln (`implies_management`) | **stimmt** für `true` und `false` | `rules.rs:809`; Test in `rules.rs:2698-2699` |
| Einstellungsanwendung kennt den Schlüssel | **stimmt** | `settings/src/app_rules.rs:220-237`, `ui/rules_page.rs:1461,1504,1584`, `strings.rs:178-181,456,489` |
| Schema und Doku | **stimmt** (P16-N3 klein) | `schema/tessera.schema.json`, `docs/configuration.md:911-944`, `docs/settings.md:505` |

## Status der Befunde aus früheren Versuchen
Keine; dies ist der erste Versuch der Phase.

## Ausgeführte Prüfungen
- **Basis:** Arbeitsbaum auf `b7c2392`; Linux, kein Windows-Rechner.
- **Lints:**
  - `cargo fmt --all -- --check` → sauber;
  - `cargo clippy -p tessera-core -p tessera-config -p tessera-daemon --all-targets --no-deps -- -D warnings` → Exit 0;
  - die Windows-Prüfung (`--target x86_64-pc-windows-gnu`) laut Auftrag bereits gelaufen, von mir nicht wiederholt.
- **Tests:** `cargo test -p tessera-core -p tessera-config -p tessera-daemon -p tessera-settings` → 46 Testbinaries, **1 764 bestanden, 0 fehlgeschlagen, 11 ignoriert**. Darunter `tessera-core` 458, `tessera-daemon` 274, `tessera-settings` 461, `tessera-config` 298.
- **Property-Tests:**
  - `PROPTEST_CASES=20000 cargo test --release -p tessera-core random_sessions` → 12 Tests grün (`random_sessions_*`, `rv3_*`, `rv4_*`, `rv4_*_delays_*`, `p1v13_ok_*`), 23.6 s Laufzeit;
  - `PROPTEST_CASES=2000 cargo test --release -p tessera-daemon --lib random_desktop_sessions` → `_hide` und `_minimize` grün, 11.1 s.
  - Größere Läufe waren in dieser Umgebung nicht freigegeben.
- **Eigene Tests:** `review-tests/phase-16-attempt-1.rs`, für den Lauf vorübergehend per `include!` am Ende von `crates/core/src/wm/tests.rs` eingebunden, danach mit `git checkout` zurückgesetzt. 10 Tests:
  - 6 bestehen: Neuladen mit eigener `ignore`-Regel, Pause, Sticky und Scratchpad, App-Hide mit Regelwegfall und erneutem Zeigen, wiederverwendetes Handle sowie der Zufallstest `p16_random_always_on_top_sessions` (Debug 256 Fälle; Release `PROPTEST_CASES=20000`, 3.4 s, grün).
  - 3 `p16_bug_*` schlagen erwartungsgemäß fehl: P16-N1, P16-N2 (47 Anfragen in einer Minute) und P16-N3.
  - Eine erste Fassung erwartete, dass eine eigene `ignore`-Regel das Fenster beim Neuladen freigibt. Das tut nur ein Wechsel der Community-Schicht (`set_community_layer`). Der Test prüft jetzt die Rückgabe (P16-N3).
- **Code gelesen:** Diff vollständig; dazu `wm/mod.rs` (`forget`, `release`, `reconcile`, `apply_decorations`, `update_settings`, `set_community_layer`), `wm/events.rs` (`update_info`, `on_shown`, `on_hidden`, `on_destroyed`, `on_title_changed`), `wm/commands.rs` (Pause), `daemon/manager.rs` (Start, `restore_desktop`, `emergency_restore`, `prune_tracked`, Effekt-Verteilung), `win/border.rs` und `win/stackbar.rs` (Platzierung per `hWndInsertAfter`), `win/info.rs`, `config/validate.rs`, Einstellungs-Code.
- **Aufräumen:** Produktcode unverändert. `git status` zeigt nur die zwei neuen Dateien des Reviews.

## Stärken
- **Muster wiederverwendet:** Gleiche Lebensdauerregeln wie beim entfernten Titel. Der Eintrag
  bleibt, solange das Fenster lebt und etwas zurückzugeben ist. Damit sind App-Hide/Show und
  erneutes Verwalten ohne Sonderpfad richtig.
- **Optimistische Buchführung:** `m.info.flags.topmost = want` verhindert Wiederholungen vor dem
  nächsten Bericht; der nächste Bericht zeigt, ob es gewirkt hat.
- **Recovery ohne Doppelbuchführung:** Der Rückgabewert folgt aus der ersten Anfrage. Kern und
  Daemon brauchen keinen gemeinsamen Zustand außer dem Effektstrom.
- **Klare Doku:** Beispiele für beide Richtungen und die Grenzen (nur verwaltete Fenster,
  Korrektur bei Berichten, Begrenzung, Z-Reihenfolge beim Wegnehmen, erhöhte Programme).

## Gefundene Probleme

### Kritisch
Keine.

### Hoch
Keine.

### Mittel
Keine.

### Niedrig

**P16-N1 – Veraltete Berichte nach dem asynchronen `SetWindowPos` gelten als „App stellt zurück“**
- Fundstelle:
  - `crates/daemon/src/win/platform.rs:106-117`: `SWP_ASYNCWINDOWPOS` stellt die Anfrage in die Warteschlange des Fenster-Threads;
  - `crates/core/src/wm/mod.rs:1904-1946`: jeder Bericht mit abweichendem Zustand zählt als Korrektur;
  - `crates/daemon/src/manager.rs:396-402`: Rückgabe beim Start, danach das Einlesen der Fenster.
- **BESTÄTIGT im Modell** (`p16_bug_stale_reports_use_up_the_corrections`):
  - Ein neues Fenster meldet beim Start mehrere Ereignisse (Titel, Ort, Fokus). Werden sie gelesen, bevor sein Thread die Anfrage ausgeführt hat, zeigen sie den alten Zustand.
  - Jede dieser Meldungen erzeugt eine weitere Anfrage. Nach drei solchen ist die Begrenzung erreicht, und es wird „the application keeps changing …“ geloggt.
  - Stellt die App danach innerhalb der 10 s **wirklich** zurück, korrigiert Tessera nicht.
- Nach einem Absturz (nicht als Test, analytisch):
  - Der Start stellt die Rückgabe asynchron in die Warteschlange und liest gleich danach `WS_EX_TOPMOST`.
  - Ist die Rückgabe noch nicht ausgeführt, sieht der Kern den gewünschten Zustand und tut nichts. Kurz darauf wird die Rückgabe ausgeführt, und das Fenster steht gegen die Regel, bis es etwas meldet.
  - Bei einem schwebenden Bild-im-Bild-Fenster, das selten den Fokus bekommt, kann das lange dauern.
- Einordnung: Wirkung begrenzt und selbstheilend; Absturzfall selten.
- Fix (eine Möglichkeit):
  - Nach einer eigenen Anfrage eine kurze Schutzfrist pro Fenster, wie `unmaximizing`: In der Frist zählt ein abweichender Bericht nicht als Korrektur. Oder `Effect::Recheck` nach der Anfrage.
  - Beim Start nach Absturz die Rückgabe synchron (`SetWindowPos` ohne `SWP_ASYNCWINDOWPOS`, mit Zeitlimit über den Style-Worker) oder einen Recheck der zurückgegebenen Fenster einplanen.

**P16-N2 – `always_on_top = false` für ein verwaltetes besitztes Fenster eines Besitzers mit `true` pendelt endlos**
- Fundstelle:
  - `crates/core/src/wm/mod.rs:1904-1946` beachtet `flags.owned` nicht;
  - `docs/configuration.md:933` („Its dialogs follow it“);
  - `crates/config/src/validate.rs` warnt nicht.
- **BESTÄTIGT im Modell** (`p16_bug_owned_dialog_variant_never_settles`; die Besitzer-Regeln von Windows sind im Test nachgebildet):
  - Ein besitztes Fenster liegt immer über seinem Besitzer. `HWND_NOTOPMOST` auf dem Dialog nimmt den Zustand auch dem Besitzer; `HWND_TOPMOST` auf dem Besitzer hebt den Dialog mit.
  - Mit Hauptfenster `true` und Variante `false` (plus `action = "manage"`, damit der Dialog verwaltet wird) wechseln beide Fenster bei jedem Bericht: **47 Anfragen in einer Minute**, gebremst nur durch die Begrenzung.
- Einordnung: Nur mit einer in sich widersprüchlichen Konfiguration und ausdrücklichem `manage` für Dialoge. Nicht verwaltete Dialoge folgen dem Besitzer wie dokumentiert.
- Fix: Für besitzte Fenster `false` nicht anfragen, solange `flags.topmost` vom Besitzer kommt (einfach: bei `owned` nur `true` anwenden), oder ein Doku-Satz plus Warnung von `tesserac check` für Varianten mit `false` unter einer Regel mit `true`.

**P16-N3 – Doku-Ungenauigkeiten**
- `docs/configuration.md:937`:
  - Die Doku sagt „corrected then, at most four times within ten seconds“.
  - Die erste Anfrage zählt mit (`wm/mod.rs:1917-1935`); im ersten Zeitraum folgen nur **drei** Korrekturen. **BESTÄTIGT** (`p16_bug_docs_four_corrections_within_the_period`: 3 statt 4).
  - Der Kern-Test `always_on_top_corrections_are_limited` hält das richtig fest; nur die Doku weicht ab.
- `docs/configuration.md:939`:
  - Die Doku nennt „a rule that ignores it now“ als Freigabe.
  - Beim Neuladen eigener Regeln gibt Tessera das Fenster aber nicht frei (`update_settings`, `wm/mod.rs:586-590`); das tut nur ein Wechsel der Community-Schicht.
  - Im Ergebnis stimmt es trotzdem, weil keine Regel den Schlüssel mehr setzt (eigener Test `p16_reload_that_ignores_the_window_gives_its_state_back`).
- Fehlt:
  - Ändert der Nutzer in der App den Zustand, während er schon dem Regelwunsch entspricht, sieht Tessera das nicht. Beim Beenden gibt es den Zustand von vorher zurück; z. B. wird ein Fenster mit `false`, das in der App inzwischen ausgeschaltet wurde, beim Stopp wieder topmost.
  - Das ist nicht vermeidbar, sollte aber in einem Satz stehen.
- Fix: „at most four times (including the first request)“ oder die Zählung ändern; den Freigabe-Satz präzisieren; einen Satz zur Rückgabe ergänzen.

**P16-N4 – Testlücken**
- `crates/core/src/wm/tests.rs:1892,2078`: Das Property-Orakel deckt nur `true` an einem schwebenden Fenster (`app8`, Geometrie) ab. Nicht abgedeckt: `false`, gekachelte Fenster, Apps, die den Zustand selbst ändern, und die Begrenzung. Das Harness wendet `SetTopmost` sofort an (`tests.rs:425-430`), veraltete Berichte gibt es dort nicht.
- `crates/daemon/src/manager/sim.rs:1710,2173-2177`: Die Simulation prüft nur nach Stopp und Absturz, dass nichts topmost bleibt, nicht dass `float.exe` während der Sitzung topmost ist. Eine Regel mit `false` fehlt.
- Einstellungsanwendung: nur `more_options_set`; kein Rendertest des Felds und kein Test des Variantentitels.
- Fix: Meinen Zufallstest `p16_random_always_on_top_sessions` übernehmen (unabhängiges Orakel für `true`/`false`, App-Änderungen, Neuladen, `manage`/`unmanage`, App-Hide/Show, Handle-Wiederverwendung). In der Simulation ein Fenster mit `false`, das sich selbst topmost setzt, und eine Laufzeitprüfung für `float.exe` ergänzen. Einen Rendertest für das Feld mit gesetztem Wert und für `variant_title` anlegen.

## Hinweis zu PR #13 (Schätzung der Stapelreihenfolge)
Der offene PR #13 (`origin/claude/project-thread-ea3dc9`) bildet in `windows_in_front` einen Rang
aus `(info.flags.topmost, Fokus-Aktualität, …)`. Das passt grundsätzlich: Diese Änderung schreibt
`m.info.flags.topmost` sofort auf den angefragten Wert, die Schätzung sieht also den gewünschten
Zustand. Beim Zusammenführen ist Folgendes zu beachten:
- Beide Änderungen greifen in `apply_decorations` ein, ein Merge-Konflikt ist zu erwarten.
- `apply_topmost` läuft hier am Ende von `apply_decorations`. Wenn die Schätzung im selben Durchlauf vorher berechnet wird, sieht sie für ein gerade geändertes Fenster noch den alten Zustand (erst der nächste Abgleich korrigiert). Besser `apply_topmost` vor die Rahmen-/Transparenzlogik ziehen.
- Wegnehmen (`HWND_NOTOPMOST`) legt das Fenster oben in die normale Schicht. Der Rang nach Fokus-Aktualität bildet das nicht ab; für die Schätzung eine Randungenauigkeit.

## Nur unter echtem Windows prüfbar
- Ob ein schwebendes Fenster mit `true` über einem fokussierten Fenster bleibt und seine Dialoge folgen (HANDOFF-Checkliste).
- Ob der Overlay-Rahmen um ein Fenster mit `true` sichtbar ist. Der Rahmen ist nicht topmost und wird per `hWndInsertAfter` direkt unter das Zielfenster gelegt (`win/border.rs:272-283`), ebenso die Stackbars (`win/stackbar.rs:372`). Windows gleicht den Topmost-Zustand eines so eingefügten Fensters an seine Nachbarn an. Ob der Rahmen danach beim Wechsel auf ein normales Fenster wieder aus der Topmost-Schicht fällt, ist ungeprüft.
- Wie schnell `SWP_ASYNCWINDOWPOS` bei startenden Anwendungen ausgeführt wird (P16-N1) und ob nach `taskkill /f` mit Neustart der Zustand stimmt.
- Verhalten von Apps mit eigener „Immer im Vordergrund“-Option (Timer, die den Zustand regelmäßig neu setzen) gegen `false`.
- Die Einstellungsseite: Bedienung des dreiwertigen Felds in der echten Oberfläche.

## Was für 8.5 fehlt
Nichts; die Phase ist bestanden. Offen bleiben die niedrigen Befunde P16-N1 bis P16-N4.

## Priorisierte Fix-Liste
1. **P16-N3:** Doku: Zahl der Korrekturen, Freigabe-Satz, Rückgabe-Hinweis.
2. **P16-N1:** Schutzfrist bzw. Recheck nach eigener Anfrage; Rückgabe beim Start nach Absturz absichern.
3. **P16-N4:** Meinen Zufallstest übernehmen; Simulation mit `false` und Laufzeitprüfung; Rendertest des Felds.
4. **P16-N2:** Besitzte Fenster bei `false` auslassen oder warnen und dokumentieren.

## Begründung der Note
Die Funktion erfüllt den Wunsch vollständig: erzwingen, wegnehmen auch gegen die App, ohne Angabe
unverändert, mit Varianten und in der Einstellungsanwendung. Die Zustandsführung folgt bewährten
Mustern des Projekts, Kern und Recovery-Liste laufen nachweislich nicht auseinander, und der
Windows-Aufruf ist nicht blockierend gewählt. Alle Prüfungen sind grün, auch mein Zufallstest mit
unabhängigem Orakel über `true`, `false`, App-Änderungen und Neuladen.

Gegen eine höhere Note stehen der Wettlauf mit dem asynchronen Aufruf (P16-N1), das Pendeln bei
besitzten Fenstern (P16-N2), kleine Doku-Ungenauigkeiten (P16-N3) und das schmale Property-Orakel
(P16-N4). Rechnerisch ergibt sich **8.87 ≈ 8.9**; die Phase ist bestanden.

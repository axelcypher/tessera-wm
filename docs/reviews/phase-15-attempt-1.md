# Review Phase 15 – App-Regeln: Fenstervarianten und App-Seite (Versuch 1)
**Note: 8.75 / 10** — BESTANDEN (Schwelle 8.5)

## Zusammenfassung
Geprüft werden zwei Commits auf `dev`: `28ebf37` (Fenstervarianten `[[rules.windows]]`,
`windows_match`) und `a8333d7` (app-zentrierte Seite *App rules* in der Einstellungsanwendung).
Maßstab sind die Abschnitte 3 und 4 des abgestimmten Entwurfs (`app-rules-design.md`) und die
ursprünglichen Beschwerden des Auftraggebers: zu technisch, etwa 20 gleichrangige Zeilen pro Regel,
nicht anwendbare Optionen sichtbar, fünf Regeln für `chrome.exe`.

Was gut ist:
- **Der Kern ist schlank und lässt alles Bestehende unverändert.** `Rule::expand` macht aus einem
  Eintrag flache Regeln. Schichtung, Abdeckung, Laufzeitregeln und Logs funktionieren dadurch
  unverändert weiter. Der Vorrang innerhalb eines Eintrags steckt an einer Stelle
  (`applied_actions`), und `decision` und `forced` nutzen beide diese Stelle. Damit gelten die
  Vorgaben aus Abschnitt 4: Die Variante ersetzt auch `ignore`, `manage` erzwingt nicht mehr, wenn
  eine Variante eine andere Aktion setzt, und zwischen verschiedenen Einträgen gewinnt weiterhin
  `ignore`.
- **`windows_match = "first"`, Platzierungsübernahme, Fehlerpfade `rules[i].windows[j]` und das
  Budget sind richtig umgesetzt.** Ein nicht vertrauenswürdiger Eintrag wird ganz kompiliert, bevor
  er angehängt wird. Wird er übersprungen, bleibt nichts von ihm zurück.
- **Die Seite trifft die Beschwerden.** Zuerst kommt die Wahl des Verhaltens, darunter „Where they
  go“, der Rest liegt unter „More options“. Was nicht greifen kann, ist ausgeblendet. Ein Schlüssel,
  der gesetzt ist, aber nichts bewirkt, erscheint mit „Remove“. Varianten werden beim App
  bearbeitet, und die Regeln eines Apps sind gruppiert.
- **„Combine into one app“ prüft jede Kombination von Varianten gegen ein Modell der Engine.** Mein
  Property-Test vergleicht zusätzlich mit der echten Engine (`RuleSet`) statt mit dem Modell:
  20 000 Fälle mit zufälligen Aktionen, Platzierungen, `sticky`/`scratchpad`/`geometry` und einem
  fremden Eintrag dazwischen ergaben keinen Unterschied. Eine Lücke gibt es nur bei
  `windows_match`, das das Modell nicht kennt (P15-M1, P15-N1).
- Unsafe-Code: Jeder Block hat einen `SAFETY`-Kommentar. Snapshot- und Prozess-Handle werden genau
  einmal geschlossen. Die Icons liest ein Hintergrund-Thread. Das Rendern ändert nichts, ein Test
  prüft das.

## Bewertung

| Kriterium | Gewicht | Note | Begründung |
|---|---:|---:|---|
| Korrektheit & Robustheit | 35 % | 8.5 | Kern ohne Befund (eigene Tests, 20 000 Fälle). Combine übernimmt `windows_match` ungeprüft: einmal mit stiller Verhaltensänderung, einmal mit einer Datei, die nicht mehr lädt. |
| Feature-Vollständigkeit | 20 % | 9.0 | Entwurf §3/§4 vollständig. Neue Varianten werden inline geschrieben statt als `[[rules.windows]]` (P15-N2). |
| Testqualität & Abdeckung | 15 % | 8.5 | Gute, gezielte Tests in Kern, Validierung, Patcher und UI (Undo, Rendern). Combine wird nur gegen das eigene Modell getestet, nicht gegen `RuleSet`: Genau dort lag die Lücke. |
| Performance / geringe Last | 10 % | 9.0 | `applied_actions` ist quadratisch in der Zahl der Treffer, die klein bleibt. `combine` läuft in jedem Frame der Gruppenansicht, bis zu 1 024 Masken (P15-N4). |
| Codequalität | 10 % | 9.0 | Klar gegliedert, gut kommentiert, keine `unwrap`. Die Engine-Semantik ist in `app_rules.rs` doppelt nachgebaut (Risiko des Auseinanderlaufens). |
| Dokumentation | 10 % | 9.0 | Abschnitt „Window variants“, `settings.md` und CHANGELOG (Configuration und Changed) sind gut. Dass `manage` durch eine Variante endet, fehlt (P15-N5). |

**Rechnung:** 0.35·8.5 + 0.20·9.0 + 0.15·8.5 + 0.10·9.0 + 0.10·9.0 + 0.10·9.0
= 2.975 + 1.8 + 1.275 + 0.9 + 0.9 + 0.9 = **8.75**

## Status früherer Befunde
Keine (neue Phase).

## Geprüft
- Diffs `git show 28ebf37`, `git show a8333d7`. Gelesen: `rules.rs` (expand, push_with,
  evaluate_from, applied_actions, decision), `validate.rs`, `wm/mod.rs`, `app_rules.rs`,
  `rules_page.rs` (Combine, Sperre, Undo), `platform/windows.rs`, `app_icons.rs`, die
  Doku-Abschnitte.
- `cargo +1.97.0 clippy --workspace --all-targets -- -D warnings`: sauber.
- `cargo +1.97.0 test -p tessera-core -p tessera-config -p tessera-settings`: alles grün.
- `TESSERA_BLESS=1 cargo +1.97.0 test -p tessera-config`: Schema unverändert.
- **Eigene Tests:** `review-tests/phase-15-attempt-1.rs`, als Integrationstest einer Hilfs-Crate
  außerhalb des Workspace ausgeführt (Aufbau im Dateikopf; kein Produktcode berührt). 6 Tests:
  4 bestätigen (Laufzeitregel nach Varianten: inkrementell = vollständig; `first` wirkt nicht auf
  den nächsten Eintrag; Chrome mit fünf Regeln wird äquivalent zusammengefasst; Zufallstest
  Combine gegen `RuleSet`, 20 000 Fälle im Release-Build), 2 schlagen absichtlich fehl
  (`p15_bug_*`, P15-M1 und P15-N1).
- Inline-Varianten beurteilt: Sie sind gültiges TOML und laden, bestehende
  `[[rules.windows]]`-Blöcke werden an Ort und Stelle gepatcht (Test in `patch.rs`). Als
  Übergangslösung annehmbar, siehe P15-N2.

## Neue Befunde

### P15-M1 (Mittel) – Combine übernimmt `windows_match` eines Standard-Eintrags
`crates/settings/src/app_rules.rs:628`: Die Schlüssel der Einträge ohne `class`/`title` kommen
ungefiltert in den kombinierten Eintrag. Hat einer `windows_match = "first"` (ohne Varianten
wirkungslos, nur eine Warnung), gilt das danach für die neuen Varianten. Ein Fenster, auf das zwei
Varianten passen, bekommt dann nur noch die erste: im Test `float` vorher, keine Aktion nachher.
`combined_outcome` kennt `windows_match` nicht, deshalb erlaubt `combine` das, obwohl der Entwurf
eine Ablehnung verlangt, sobald sich das Verhalten ändert. Abhilfe: `windows_match` der Einträge
verwerfen oder ablehnen. Test: `p15_bug_combine_copies_windows_match_of_a_default`.

### P15-N1 (Niedrig) – Combine lässt `windows_match` in einer Variante stehen
`crates/settings/src/app_rules.rs:654-656`: Aus einem Eintrag mit `title`/`class` werden nur `exe`
und `path` entfernt. Ein `windows_match` bleibt in der Variante stehen, und `WindowVariant` lehnt
den Schlüssel ab (`deny_unknown_fields`). Die Datei lädt dann nicht mehr. Das Speichern sperrt die
Validierung, Undo stellt den Stand wieder her, darum nur Niedrig. Test:
`p15_bug_combine_keeps_windows_match_in_a_variant`.

### P15-N2 (Niedrig) – Neue Varianten stehen als eine lange Inline-Zeile in der Datei
`crates/settings/src/patch.rs:643`: Neue Werte innerhalb eines `[[rules]]`-Elements werden immer
inline geschrieben. Combine erzeugt damit bei Chrome mit mehreren Varianten eine sehr lange Zeile
`windows = [{ … }, { … }]`. Dokumentiert ist dagegen die Blockform. Funktional ist das korrekt, für
eine Datei, die auch von Hand gepflegt wird, aber unschön. Empfehlung: Neue Varianten als
`[[rules.windows]]` schreiben.

### P15-N3 (Niedrig) – `tesserac check` prüft Varianten ohne die Schlüssel ihres Apps
`crates/config/src/validate.rs:291` (`own_keys`): Die Prüfungen sehen nur die eigenen Schlüssel
einer Variante. Fehlen Warnungen, die die flache Regel bekäme, zum Beispiel App
`scratchpad = true` mit einer Variante `slot = 0` oder `workspace`, oder App `action = "ignore"`
mit einer Variante, die nur `border` setzt.

### P15-N4 (Niedrig) – `combine` läuft bei jedem Frame
`crates/settings/src/ui/rules_page.rs:402`: Solange ein App mit mehreren Regeln ausgewählt ist,
rechnet jeder Frame alle bis zu 2¹⁰ Kombinationen samt Tabellenkopien. egui zeichnet nur bei
Eingaben neu, daher ist die Last gering. Ein Cache pro Dokumentversion wäre trotzdem billig.

### P15-N5 (Niedrig) – Doku: Ende von `manage` durch eine Variante fehlt
`docs/configuration.md:718`: Der Abschnitt nennt, dass eine Variante auch `ignore` ersetzt. Dass
ein `manage` des Apps nicht mehr erzwingt, sobald eine Variante eine andere Aktion setzt
(Entwurf §4), steht dort nicht.

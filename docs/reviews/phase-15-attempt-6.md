# Review Phase 15 – App-Regeln (Nachtrag: App-Gruppen) (Versuch 6)
**Note: 9.10 / 10** — BESTANDEN (Schwelle 8.5)

## Zusammenfassung
Geprüft werden zwei Commits:

- `d08fff5`: `Rule.apps: Vec<AppMatch>` (Zeichenkette oder Bedingungstabelle), jede App als
  eigene Alternative, Gruppen-Regeln vor den Einzel-Regeln kompiliert, `applied_actions` (die
  Aktion einer späteren Einzel-Regel ersetzt die der Gruppe), `GroupWithConditions`/`EmptyApp`,
  `validate.rs` `app_group`, Schema, Doku „App groups“, CHANGELOG.
- `732a38f`: Gruppen auf der Seite *App rules* (`app_rules.rs`: Gruppierung, `make_group`,
  `combine`; `ui/rules_page.rs`: Gruppenseite, Apps, Menüs; `ui/app_icons.rs`: Icons der Apps;
  `rules.rs`; docs/settings.md).

Die Vorgabe des Auftraggebers ist richtig umgesetzt: Die eigene Regel einer App gewinnt in jedem
Schlüssel über ihre Gruppe, egal wo sie in der Datei steht. Das gilt auch für `action`, `ignore`
und `manage` samt `forced`. Geprüft wurden alle 5 × 5 Kombinationen der Aktionen in beiden
Reihenfolgen. Gruppen untereinander folgen der Dateireihenfolge, und ein `ignore` einer Gruppe
gewinnt. `windows_match = "first"` verhält sich mit zwei sich überlappenden Apps wie die Regel
mit einer App. Die Community-Schicht hebt ein app-weites `ignore` auf, ein enges nicht. Ursprünge
und Logpfade nennen den Index in der Datei (`rules[1]`, `rules[1].windows[0]`), obwohl die Gruppe
zuerst kompiliert wird. Die Grenze von 64 ist exakt: 64 Apps gehen, 65 nicht, 32 Apps mit einer
Variante gehen, 33 nicht.

„Make a group“ wurde gegen die echte Engine zufällig verglichen. 4 000 Regeldateien ergaben
696 erzeugte Gruppen und 4 950 Ablehnungen. Für 28 Fenster, mit und ohne Community-Schicht, gab es
keinen einzigen Unterschied. Die Ablehnung ist also nicht zu locker. Gefunden wurden zwei niedrige
Befunde: „Make a group“ prüft die Grenze von 64 nicht (P15v6-N1), und ein falscher Schlüssel in
einer App-Tabelle ergibt eine unklare Fehlermeldung (P15v6-N2).

## Bewertung

| Kriterium | Gewicht | Note | Begründung |
|---|---:|---:|---|
| Korrektheit & Robustheit | 35 % | 9.0 | Der Vorrang ist in allen geprüften Fällen richtig: eigene Regel vor und nach der Gruppe, Gruppen untereinander, Varianten der Gruppe, „first“, Community-Schicht, Ursprünge, Grenze, Fehler mit Index. „Make a group“ zeigt im Zufallsvergleich (696 Gruppen) keinen Unterschied. Abzug für P15v6-N1: Eine angebotene Gruppe kann ungültig sein. |
| Feature-Vollständigkeit | 20 % | 9.5 | Alles aus dem Entwurf ist da: `apps` in TOML (Zeichenkette und Tabelle), Vorrang der eigenen Regel, `check`, die Gruppenliste mit gestapelten Icons, die Suche über die Apps, „New group“, „Add to group…“, „Remove from group“, „Also in group … — its own rule wins“, „Make a group“ mit Begründung und Rückgängig in einem Schritt. |
| Testqualität & Abdeckung | 15 % | 9.0 | Gezielte Tests für Engine, `check`, `app_rules` und die Seite. Die Seitentests prüfen, dass das Zeichnen nichts ändert, dazu Undo, Menüs und den Wechsel Tabelle ↔ Zeichenkette. Im Repo fehlen ein Zufallsvergleich für „Make a group“ und ein Test zur Grenze bei Gruppen. |
| Performance / geringe Last | 10 % | 9.0 | Die Gruppen kosten zur Laufzeit nichts extra (dieselben flachen Regeln, ein `bool`). `make_group_offer` rechnet `make_group` in jedem Frame ohne Cache (`conditions_of` in der inneren Schleife), anders als `combine_cached`. Bei üblichen Dateigrößen ist das unkritisch. |
| Codequalität | 10 % | 9.0 | Klar: `AppMatch::conditions`, das `group`-Flag, das Kompilieren in zwei Durchläufen mit dem Index aus der Datei, kleine Helfer in `app_rules`. `#[allow(clippy::large_enum_variant)]` ist begründet. `Rule::covers` liefert für Gruppen still `false` (wie schon für `any`, nur in Tests genutzt). |
| Dokumentation | 10 % | 9.0 | „App groups“, die Tabellenzeile, CHANGELOG (mit Downgrade-Hinweis) und docs/settings.md sind korrekt. Das Schema passt zum Code. Dass sich jede App für jede Variante noch einmal zählt (33 Apps + 1 Variante > 64), steht nur indirekt da. |

**Rechnung:** 0.35·9.0 + 0.20·9.5 + 0.15·9.0 + 0.10·9.0 + 0.10·9.0 + 0.10·9.0
= 3.15 + 1.9 + 1.35 + 0.9 + 0.9 + 0.9 = **9.10**

## Status früherer Befunde

| Befund | Status | Nachweis |
|---|---|---|
| P15v5-N1 (Niedrig) Test über `update_at` und den egui-Context | **behoben** | `crates/settings/src/ui/app_icons.rs:339-371` ruft `update_at` mit einem egui-Context auf. |
| P15-N3 (teilweise) `geometry`/`sticky` des Apps zählt für die Variante nicht | **unverändert offen** (Niedrig) | Nicht Gegenstand dieser Commits. |
| Neue Varianten als Inline-Liste statt `[[rules.windows]]` | **unverändert offen** (Niedrig) | Nicht Gegenstand dieser Commits. |
| `Cavea.exe`/`steamwebhelper.exe` ohne Icon | **unverändert offen** (Niedrig, Umgebung) | Die Icons der Apps in Gruppen nutzen dieselben Quellen (`requests`, `member_icon_key`). |

## Geprüft
- `git show d08fff5 732a38f`, außerdem `evaluate_from`, `applied_actions`, `decision`,
  `RuleLayer::compile`/`push_with`, `Rule::expand`, `community::overrides` (arbeitet je flacher
  Regel, also auch mit Gruppen) und `wm::note_kept_ignored`/`try_manage` (Logpfade über
  `origin`). Laufzeit-Regeln (`float-rule` usw.) sind immer Einzel-Regeln.
- `cargo +1.97.0 clippy -p tessera-core -p tessera-config -p tessera-settings --all-targets -- -D warnings`:
  sauber.
- `cargo +1.97.0 test -p tessera-core -p tessera-config -p tessera-settings`: alles grün.
- Schema: `TESSERA_BLESS=1` habe ich nicht laufen lassen. Es hätte die fremde, nicht committete
  Änderung an `schema/tessera.schema.json` überschrieben. Der normale Schema-Test vergleicht die
  Datei mit dem erzeugten Schema und läuft grün. Der fremde Diff (5 Zeilen, Bar-Widget) berührt
  `apps`/`AppMatch`/`AppConditions` nicht, die committeten Hunks entsprechen also dem Generator.
- Alle Läufe kompilierten gegen den Arbeitsbaum. Die Dateien im Umfang (`crates/core`,
  `validate.rs`, `app_rules.rs`, `rules.rs`, `ui/rules_page.rs`, `ui/app_icons.rs`, `strings.rs`)
  sind dort unverändert gegenüber `732a38f`. Die fremden Änderungen haben keine Prüfung zum
  Scheitern gebracht.
- **Eigene Tests:** `review-tests/phase-15-attempt-6.rs`. Er läuft als Hilfs-Crate außerhalb des
  Workspace, mit dessen `Cargo.lock` und `target`; Produktcode wurde nicht berührt. 13 Tests:
  11 bestätigen das Verhalten (Vorrang in beiden Reihenfolgen, Gruppen untereinander, Varianten,
  „first“, Community und Ursprünge, Grenze, Fehler, Laufzeit-Regel, Round-Trip der Apps,
  Mitgliedschaft und Suche, Zufallsvergleich „Make a group“). 2 schlagen absichtlich fehl
  (`p15v6_bug_*`, P15v6-N1/N2).
- Danach lief F: voll (`os error 112`, 0 Byte frei; Clippy über die Review-Tests brach damit ab).
  Die letzte kosmetische Änderung an der Testdatei war schon nicht mehr zu speichern; sie ist
  nicht erneut gelaufen. Diese Änderung hat die Fehlermeldungs-Prüfung aus dem Round-Trip-Test in
  `p15v6_bug_unknown_key_in_an_app_is_not_named` verschoben. Inhaltlich war sie vorher geprüft
  (Ausgabe siehe P15v6-N2).

## Neue Befunde

### P15v6-N1 (Niedrig) – „Make a group“ prüft die Grenze von 64 nicht
`crates/settings/src/app_rules.rs:604-658` (`make_group`), ebenso „Add to group…“
(`crates/settings/src/ui/rules_page.rs:587`, `add_to_group`). In der Gruppe zählt jede App für
jede Variante noch einmal. Fünf Einzel-Regeln mit denselben 13 Varianten kompilieren einzeln
(je 14 flache Regeln). „Make a group“ bietet sie an und macht daraus 5 × 14 = 70 > 64:
`TooManyAlternatives`. Das Verhalten ändert sich nicht still, denn die Datei hat dann einen
Fehler und Speichern ist gesperrt, bis man rückgängig macht. Der Knopf verspricht aber „only when
that behaves the same“. Abhilfe: In `make_group` das Ergebnis mit `Rule::expand` prüfen und mit
Begründung ablehnen; bei „Add to group…“ den Eintrag sperren oder einen Hinweis zeigen. Test:
`p15v6_bug_make_group_ignores_the_cap`.

### P15v6-N2 (Niedrig) – Ein falscher Schlüssel in einer App-Tabelle wird nicht genannt
`crates/core/src/rules.rs:384` (`#[serde(untagged)] enum AppMatch`). Für
`apps = [{ exe = "a.exe", action = "tile" }]` (oder einen Tippfehler wie `clas`) zeigt der
Parse-Fehler zwar die Zeile. Er sagt aber nur „data did not match any variant of untagged enum
AppMatch“ und nennt den Schlüssel nicht, anders als bei einem unbekannten Schlüssel einer Regel.
Ein `action` in der App-Tabelle statt in der Gruppe ist ein naheliegender Fehler. Abhilfe: eigene
`Deserialize`-Implementierung (Zeichenkette, sonst `AppConditions` mit dessen Fehler) oder ein
`try_from`-Zwischentyp. Test: `p15v6_bug_unknown_key_in_an_app_is_not_named`.

### Beobachtung (kein Befund)
Eine Laufzeit-Regel (`float-rule a.exe`) steht hinter allen konfigurierten Regeln. Damit schlägt
sie das `ignore` einer Gruppe, das `ignore` einer Einzel-Regel aber nicht. Das folgt aus „the rules
of app groups apply before all other rules“ (`p15v6_ok_runtime_rule_after_a_group`).

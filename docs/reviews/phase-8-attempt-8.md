# Review Phase 8 – Community-Regeln (Versuch 8, Nachprüfung)
**Note: 8.9 / 10** — BESTANDEN (Schwelle 8.5)

## Zusammenfassung
Geprüft wird der Phase-8-Teil von `dbc1382`, auf `dev` zusammengeführt (Stand `03af3c6`):
`action = "float"` legt jetzt nur fest, *wie* ein Fenster verwaltet wird, nicht *ob*. Erzwingen
können nur noch `manage`, `tile` und der Befehl `manage`; `manage` mit `geometry` oder
`sticky = true` verwaltet ein sonst abgelehntes Fenster schwebend. Anlass war die Meldung des
Nutzers: Chromes Download-Blase landete durch eine `exe`-weite Float-Regel mit Geometrie in der
linken oberen Ecke. Kriterien, Gewichte und Format sind die von Versuch 7. Am Produktcode habe ich
nichts geändert.

Ergebnis:
- **Die neue Bedeutung ist richtig und entspricht komorebi.** In komorebis `window_is_eligible`
  (`komorebi/src/window.rs`, Stand `master`) wird `floating_applications` nur für die
  Diagnose ausgewertet (`debug.matches_floating_applications`). Die Verwaltung erzwingt allein
  `managed_override` aus `manage_rules`. Die Community-Datei ist gegen diese Semantik geschrieben.
- **Wirkung auf die Community-Regeln** (echte `applications.json`, heute geladen: 18 Einträge mit
  23 `floating`-Kennungen, 15 mit 16 `manage`-Kennungen):
  - Bisher zog jede `floating`-Kennung alle passenden Fenster in die Verwaltung, auch Menüs,
    Tooltips und Popups. Das betraf vor allem die Sammelregeln „alles außer dem Hauptfenster“:
    Visual Studio (`devenv.exe`, Titel ohne „ - Microsoft Visual Studio“), Blender, GIMP, IDA,
    QGIS, Unreal Editor (Titel ohne „- Unreal Editor“). Dazu kamen die `exe`-weiten Einträge
    Barrier, BsgLauncher, Clumsy, Line, MicMute, IME Pad, MOTU M-Series und Prime95. Diese Popups
    bleiben jetzt unverwaltet, wie in komorebi. Das ist der eigentliche Gewinn der Änderung.
  - Nicht mehr greifen `floating`-Kennungen, deren Zielfenster Tesseras Heuristik ablehnt. Nach
    dem Namen kommen Steam `BootstrapUpdateUIClass` (Update-Fenster beim Start) und das IME Pad
    in Frage. Ob das so ist, hängt von den Fensterstilen ab und ist nur unter Windows prüfbar.
    Für komorebi gilt dasselbe, also ist es richtig.
  - `manage`-Kennungen wirken unverändert.
- **Die Abdeckungslogik passt zur neuen Bedeutung.** `wants_management` zählt `float` weiter als
  „will verwaltet werden“. Eine Float-Regel hebt also ein abgedecktes Community-`ignore` auf, und
  dann entscheidet die Heuristik: Ein Hauptfenster schwebt, ein Popup bleibt unverwaltet
  (eigener Test). Das ist dieselbe Wirkung wie bei einer Regel mit nur `workspace`, die schon
  vorher galt.
- **Nachgemessen (offen aus Versuch 7):** Auf der echten Datei hebt `title contains " - "` +
  `class != "Chrome_WidgetWin_1"` 11 von 143 `ignore`s auf (`review_p8a6` mit `REVIEW_ASC`).
- **Neu, Niedrig:**
  - P8v8-N1: Eine eigene Float-Regel, auch eine mit nur `geometry` oder `sticky = true`, für ein
    Fenster, das die Community mit `manage` erzwingt, ersetzt deren Aktion. Lehnt die Heuristik
    das Fenster ab, ist es danach gar nicht mehr verwaltet. In komorebi und vor `dbc1382`
    schwebte es.
  - P8v8-N2: Das Bild-im-Bild-Beispiel der Doku wirkt mit den Standard-Einstellungen bei keinem
    Browser.

Rechnerisch **8.87 ≈ 8.9**.

## Bewertung nach Kriterien
| Kriterium | Gewicht | Teilnote | Begründung |
|---|---|---|---|
| Korrektheit & Robustheit | 35 % | 8.8 | `floating` der Community wirkt jetzt wie in komorebi, die Popups von Visual Studio, Blender, Unreal und Co. bleiben unverwaltet. Property-Test der Schichten mit 20 000 Fällen grün, alle `review_p8a*` grün. Abzug: P8v8-N1 (eigenes `float` hebt ein Community-`manage` auf). |
| Feature-Vollständigkeit | 20 % | 9.0 | `manage` + `geometry`/`sticky` deckt den Fall „ein Popup schwebend verwalten“ ab, den `float` vorher nebenbei erledigte. Die Migration (`floating_applications` → `float`, `manage_rules` → `manage`) passt jetzt auch in der Bedeutung. |
| Testqualität & Abdeckung | 15 % | 8.8 | `tests_float.rs` prüft den Fall des Nutzers mit vier Popup-Arten und `manage` + Geometrie. Abzug: Kein Test verbindet die neue Bedeutung mit den Schichten (Community-`manage` + eigenes `float`); P8v8-N1 fällt deshalb nicht auf. Die Zählung auf der echten Datei läuft weiter nur auf Abruf. |
| Performance / geringe Last | 10 % | 9.0 | Ein `match` mehr in `classify`. |
| Codequalität | 10 % | 8.9 | Die Änderung in `classify` ist klein und kommentiert. Unschön: `floating` nimmt `geometry`/`sticky` aus dem gesamten Ergebnis, `forced` nur die letzte Aktion. Daraus folgt die Reihenfolgeabhängigkeit in P8v8-N1. |
| Dokumentation | 10 % | 8.8 | Aktionstabelle, eigener Absatz mit dem Chrome-Beispiel, Schema und CHANGELOG („Behaviour of existing configurations“) sind klar. Abzüge: Der Abschnitt „Precedence“ (`configuration.md:753-755`) sagt nicht, dass ein eigenes `float` über einem Community-`manage` die Verwaltung abschaltet (P8v8-N1). Das Bild-im-Bild-Beispiel greift nicht (P8v8-N2). |

Rechnung: 0.35·8.8 + 0.20·9.0 + 0.15·8.8 + 0.10·9.0 + 0.10·8.9 + 0.10·8.8
= 3.080 + 1.800 + 1.320 + 0.900 + 0.890 + 0.880 = **8.87 ≈ 8.9**

## Status der Befunde aus Versuch 7
Versuch 7 hatte keine Befunde. Die offene Zählung auf der echten Datei ist nachgemessen:
11 von 143 (`title contains " - "` + `class != "Chrome_WidgetWin_1"`). Weitere Werte desselben
Laufs: `class != "Chrome_WidgetWin_1"` allein 0 von 143, `class = "SunAwtDialog"` +
`title != ""` 9 von 143 (die JetBrains-IDEs).

## Ausgeführte Prüfungen
- **Stand:** Worktree per `git reset --hard dev` auf `03af3c6`; Windows 11, `cargo +1.97.0`.
- **Diffs gelesen:** `git show dbc1382` (`rules.rs`, `docs/configuration.md`, CHANGELOG, Schema);
  dazu `RuleSet::evaluate_from`/`decision` (`rules.rs:1340-1470`), `Rule::effective_action`
  (`:367`), `implies_management`/`wants_management` (`:335-362`), die Migration
  (`config/src/migrate/komorebi.rs:827-845`, `migrate/applications.rs:31-32`).
- **komorebi:** `komorebi/src/window.rs` (`window_is_eligible`) und die aktuelle
  `applications.json` heruntergeladen und gelesen (nur als Daten, nichts ausgeführt).
- `cargo +1.97.0 fmt --all -- --check` sauber;
  `cargo +1.97.0 clippy -p tessera-core -p tessera-daemon -p tessera-config --all-targets --locked -- -D warnings`
  sauber.
- `cargo +1.97.0 test -p tessera-config` grün (Schema aktuell).
- `PROPTEST_CASES=20000` `layered_rules_with_coverage_follow_the_oracle` grün (2 s).
- `cargo +1.97.0 test -p tessera-daemon --release`: `review_p8a1` bis `review_p8a6` grün
  (11, 6, 10, 9, 7 + 1 ignoriert, 5); `review_p8a6` zusätzlich mit `REVIEW_ASC` auf der echten Datei.
- **Eigene Tests:** `review-tests/phase-8-attempt-8.rs`, für den Lauf per `include!` am Ende von
  `mod tests` in `crates/core/src/rules.rs` eingebunden und danach wieder entfernt:
  - grün: `p8v8_ok_the_float_rule_of_the_report_leaves_popups_alone` (Hauptfenster schwebt;
    Blase, Benachrichtigung und geschichtetes Fenster bleiben unverwaltet; der Befehl `manage`
    nimmt die Blase weiter), `p8v8_ok_a_float_rule_lifting_a_community_ignore`;
  - rot: `p8v8_bug_a_float_rule_of_yours_unmanages_a_window_the_community_manages` (P8v8-N1),
    `p8v8_bug_manage_and_a_later_float_rule_leave_the_window_unmanaged` (P1v10-N1, siehe
    `phase-1-attempt-10.md`).

## Gefundene Probleme

### Kritisch
Keine.

### Hoch
Keine.

### Mittel
Keine.

### Niedrig

**P8v8-N1 – Eine eigene Float-Regel schaltet die Verwaltung eines Fensters ab, das die Community mit `manage` erzwingt**
- Fundstelle: `crates/core/src/rules.rs:1659-1667` (`classify`: `forced` nur für die
  Ergebnis-Aktion `manage`/`tile`); `:1419-1438` (`decision`: eine Aktion der eigenen Regeln
  ersetzt die der Community); `:367` (`effective_action`: `geometry` oder `sticky = true` ergibt
  `float`).
- **BESTÄTIGT** (`p8v8_bug_a_float_rule_of_yours_unmanages_a_window_the_community_manages`):
  - Community: `exe = "x.exe"`, `manage`; das Fenster ist ein Tool-Fenster, also ein Fenster,
    das die Heuristik ablehnt. Allein: gekachelt.
  - Dazu eine eigene Regel `exe = "x.exe"` mit `action = "float"`, mit nur `geometry` oder mit
    nur `sticky = true`: In allen drei Fällen ergibt sich `Ignore("tool window")`.
- komorebi verwaltet ein Fenster aus `manage_rules` und `floating_applications` schwebend. Vor
  `dbc1382` tat Tessera das auch. Die Community erzwingt `manage` gerade für Fenster, die
  komorebis Prüfung ablehnt, etwa Everything, GOG Galaxy, Tabby, WeChat und Konsolenfenster.
  Wer eines davon schweben lassen oder platzieren will (`geometry`, `sticky`), verliert es jetzt
  ganz, wenn auch Tesseras Heuristik es ablehnt, z. B. ein geschichtetes Fenster.
- Das widerspricht dem Grundsatz der Änderung („`float` decides *how* …, not *whether*“). Das
  CHANGELOG nennt den Fall nicht.
- Folge: Das Fenster wird nicht verwaltet, geht aber nicht verloren. Ausweg:
  `action = "manage"` mit `geometry`.
- Fix (eine der Möglichkeiten): `forced` aus allen passenden Regeln bestimmen. Eine Regel mit
  `manage`/`tile`, auch eine der Community, erzwingt die Verwaltung. `float` aus einer späteren
  oder höheren Regel legt nur die Art fest, außer eine spätere Regel sagt ausdrücklich `ignore`.
  Dasselbe behebt P1v10-N1.

**P8v8-N2 – Das Bild-im-Bild-Beispiel greift mit den Standard-Einstellungen bei keinem Browser**
- Fundstelle: `docs/configuration.md:1400-1405` (Regel `title contains "Picture-in-Picture"`,
  jetzt mit `action = "manage"` und dem Kommentar „also if the browser makes it a popup or tool
  window“).
- Firefox und Zen: Die Community ignoriert das Fenster über `exe` + Titel und zusätzlich über
  die Klasse `MozillaDialogClass`. Eine Regel nur nach dem Titel deckt das Klassen-`ignore` nicht
  ab, das Fenster bleibt ignoriert. Das ist bekannt (`phase-8-attempt-3.md`) und an anderer
  Stelle dokumentiert (`configuration.md:853-857`), am Beispiel aber nicht.
- Chromium-Browser nennen das Fenster „Picture in picture“, ohne Bindestriche. Die
  Community-Datei nutzt diesen Titel für FreeTube. `contains = "Picture-in-Picture"` passt dann
  nicht.
- Das betrifft schon die frühere Fassung. `dbc1382` hat das Beispiel aber umgestellt und mit
  einem Kommentar versehen, der Wirkung verspricht.
- Fix: Beispiel mit `exe = "firefox.exe"` und `class = "MozillaDialogClass"` zum Titel (deckt
  beide `ignore`s ab), und einen Titel für Chromium (`"Picture in picture"`) ergänzen.

## Nur unter Windows bzw. mit echten Fenstern prüfbar
- Welche `floating`-Kennungen der Community ein Fenster treffen, das Tesseras Heuristik ablehnt
  (Steam `BootstrapUpdateUIClass`, IME Pad, MicMute).
- Ob die Fenster der Community-`manage`-Einträge geschichtet, Tool-Fenster oder ohne Titel sind,
  also wie oft P8v8-N1 tatsächlich trifft.

## Begründung der Note
Die Bedeutungsänderung ist richtig: Sie behebt den Fehler des Nutzers und bringt die
Community-`floating`-Einträge auf komorebis Bedeutung. Deren Sammelregeln zogen bisher Menüs und
Tooltips ganzer Anwendungen in die Verwaltung. Die Abdeckungslogik bleibt stimmig, und die offene
Zählung auf der echten Datei ist bestätigt. Abzüge gibt es für einen Randfall der Schichten, in
dem ein eigenes `float` ein Community-`manage` aufhebt (P8v8-N1), und für das Doku-Beispiel, das
nicht greift (P8v8-N2).

Rechnerisch **8.87 ≈ 8.9**. **BESTANDEN.**

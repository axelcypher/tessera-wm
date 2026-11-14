# Review Phase 6 – Einstellungsanwendung (Nachtrag: Neugestaltung – monochrom, Kacheln und Unterseiten, eigene Titelleiste, neutraler Import) (Versuch 15)
**Note: 8.7 / 10** — **BESTANDEN** (Schwelle 8.5)

## Gegenstand und geprüfter Stand

Neugestaltung der Einstellungsanwendung auf dem Branch `settings-redesign`, Stand `98685b4`
(Worktree `tessera-wm-redesign`). Geprüft wurde nur, was der Branch gegenüber `dev` hinzufügt
(`git diff d32a4e6..98685b4`, `dev` ist eingemergt): `crates/settings` (Theme, `ui/kit.rs`,
`ui/pages.rs`, `ui/chrome.rs`, `ui/search.rs`, alle Seitenmodule, `ui/import.rs`, `strings.rs`,
`platform/titlebar.rs`, `platform/windows.rs`), `crates/config/src/migrate` (`detect.rs`,
`neutral.rs`, `Wording::Neutral`), `docs/settings.md` und `CHANGELOG.md` (Unreleased). Grundlage
der Bewertung sind die Entscheidungen des Auftraggebers im Plan vom 14.11.2026. Am Produktcode habe
ich nichts geändert. Meine Tests liegen in `review-tests/phase-6-attempt-15.rs`. Sie liefen
vorübergehend als `ui/review_p6a15.rs`; Modul und Eintrag in `ui/mod.rs` sind wieder entfernt.

| Prüfung | Ergebnis |
|---|---|
| `cargo +1.97.0 fmt --all -- --check` | sauber |
| `cargo +1.97.0 clippy -p tessera-settings -p tessera-config --all-targets -- -D warnings` | sauber |
| `cargo +1.97.0 test -p tessera-settings -p tessera-config` | grün (settings 431, 2 ignoriert; config 290 und Integrationstests grün; Titelleisten-Tests mit unsichtbarem Fenster grün) |
| meine 7 Review-Tests | 3 grün, 4 rot (P6v15-M1, P6v15-N1, P6v15-N2) |

### Zusammenfassung

- **Die Entscheidungen des Auftraggebers sind umgesetzt.** Bereiche als Tabs in der Titelleiste,
  Seiten-Tabs mit Unterstrich, Suche oben rechts mit Aufklappliste und Pfad
  („Windows › Layout & gaps › Gaps“), Undo/Redo/„N unsaved“/Discard/Save und ⋯-Menü in der
  zweiten Zeile. Jede Seite hat Kopf mit Chip „N changed“, Schnellwahl-Kacheln wo vorgesehen
  (Layout, Bar, Wallpaper, Lighting, Updates, App-Verhalten), Kacheln mit Zusammenfassung und
  Schalter, Unterseiten mit Breadcrumb und Karten, „More options“. Alt+← und die Maus-Zurück-Taste
  gehen zurück.
- **Datenintegrität:** Das Zeichnen jeder Seite und jeder statischen Unterseite ändert das
  Dokument nicht, leer und mit gesetzten Werten (getestet über alle 15 Seiten). Bar-, Wallpaper-
  und RGB-Schnellwahl schreiben nur, was sich ändert, als ein Undo-Schritt (`join_since`). Fast
  jeder Schlüssel des Schemas landet über `Page::locate` dort, wo er gezeigt wird: Mein Test geht
  alle Suchtreffer und alle Schlüssel einer gefüllten Datei durch. Ausnahmen: `layout.default`
  (M1) und die Schnellwahl-Schlüssel von Bar und Wallpaper, die nicht markiert werden (N1). Was
  die alten Seiten bearbeiten konnten, ist erreichbar.
- **Titelleiste (Win32):** Sauber gebaut. `WM_NCCALCSIZE` nimmt nur die Caption weg und rückt
  maximiert um Rahmen + Padded Border ein. `WM_NCHITTEST` lässt Windows zuerst die Seiten- und
  Unterkanten beantworten und liefert oben `HTTOP`/`HTTOPLEFT`/`HTTOPRIGHT` (nicht maximiert),
  `HTMAXBUTTON`, `HTCAPTION` und `HTCLIENT`. DPI wird bei jedem Aufruf über `GetDpiForWindow`
  gelesen. Die Lebensdauer des geteilten `Arc<Shared>` ist korrekt: Die Referenz wird genau
  einmal freigegeben (`installed`-Flag), jeder Aufruf hält eine eigene Referenz,
  `WM_NCDESTROY` räumt auf, und ein Panic wird abgefangen. Während eine Sperre gehalten wird,
  ruft der Code keine Windows-Funktion auf, und Kommandos werden gepostet statt gesendet. Schlägt
  das Subclassing fehl, bleibt die Windows-Titelleiste. Jeder `unsafe`-Block hat `// SAFETY:`.
- **Neutraler Import:** Es gibt einen Eintrag **Import settings…** im ⋯-Menü. Die Dateiart wird
  am Inhalt erkannt, Pfade werden nicht gezeigt. Bericht, Probleme und Kopfkommentar sind neutral
  formuliert, die Schema-Hilfen über `neutral_help`. In keinem gezeichneten Text einer Seite oder
  Unterseite steht einer der drei Namen (getestet), ebenso in keinem Literal des UI-Codes (Test
  des Branches).
- **Kontrast `#8b8b8b` statt `#8a8a8a`:** Das ist die richtige Lesart. Der Auftraggeber hat
  `#8a8a8a` *wegen* 4.5:1 gewählt; auf der Hover-Fläche `#242424` hat es nur 4.497:1, was nach
  WCAG unter 4.5:1 liegt. Eine Stufe heller hält die Absicht ein (4.56:1), ist optisch nicht zu
  unterscheiden und in `theme.rs` und `docs/settings.md` begründet.
- **Schwächen:** `layout.default` wird auf die (meist leere) Unterseite „More options“ geleitet
  (M1). Schnellwahl-Schlüssel von Bar/Wallpaper bekommen bei einem Sprung keine Markierung (N1).
  Die Updates-Schnellwahl ist zwei Undo-Schritte (N2). Den Maximieren-Knopf kann man mit der
  Tastatur nicht auslösen (N3).

## Bewertung nach Kriterien

| Kriterium | Gewicht | Teilnote | Begründung |
|---|---|---|---|
| Korrektheit & Robustheit (Datenintegrität) | 35 % | 8.5 | Das Zeichnen schreibt nirgends. Die Schnellwahlen schreiben die richtigen Schlüssel. Der Win32-Code ist speicher- und reentranzsicher. **Abzug:** M1 (Sprung auf leere Unterseite, falscher Chip/Marker auf „More options“), N2 (zwei Undo-Schritte), N1. |
| Feature-Vollständigkeit | 20 % | 9.0 | Alle Punkte des Plans sind umgesetzt, auf jeder Seite: Navigation, B + C, Titelleiste mit Snap-Layouts, neutraler Import, Kontrast. Kleiner Rest: N3. |
| Testqualität & Abdeckung | 15 % | 8.5 | Sehr gute Titelleisten-Tests (reine Hit-Tests bei 100/150/200 %, unsichtbares Fenster mit `WM_NCCALCSIZE`/`WM_NCHITTEST`/Knopfzuständen/Freigabe), Render-Tests, Namens-Tests über Literale und Zeichnung. **Lücke:** kein globaler Test „jeder Schlüssel landet, wo `locate` hinzeigt“ (hätte M1 gefunden), kein Undo-Test der Updates-Schnellwahl. |
| Performance / geringe Last | 10 % | 8.8 | `IsZoomed` und die Layout-Übergabe kosten pro Frame fast nichts. `kit::problems` je Kachel ruft für jedes Problem `locate` auf, und `locate_in` parst dabei die Schlüssel-Strings jedes Mal neu. Bei vielen Problemen wird das pro Frame spürbar, praktisch aber vernachlässigbar. |
| Codequalität | 10 % | 8.7 | Klar geschnitten: `kit` als Baukasten, `SubDef` plus `locate` als eine Quelle für Suche, Problemliste und Chips, gut dokumentiertes `unsafe`. **Abzug:** Die Schlüssellisten stehen doppelt (`GENERAL_GROUPS`/`GENERAL_SUBPAGES`, `DAEMON_GROUPS`/`DAEMON_SUBPAGES`, `LAYOUT_SHOWN`/`LAYOUT_SUBPAGES`). Genau aus dieser Doppelung entsteht M1. |
| Dokumentation | 10 % | 8.8 | `docs/settings.md` beschreibt Fenster, Titelleiste, Seiten, Farben und Import vollständig. Der CHANGELOG ist sachlich und nennt beide Änderungen. Kleinigkeit in N4. |

**Rechnung:** 0.35·8.5 + 0.20·9.0 + 0.15·8.5 + 0.10·8.8 + 0.10·8.7 + 0.10·8.8
= 2.975 + 1.800 + 1.275 + 0.880 + 0.870 + 0.880 = **8.68 ≈ 8.7**

## Status früherer Befunde

- **P6v14-N1 bis N3** (Namensvorschlag, Hinzufügen als ein Undo-Schritt, doppelter
  `choice`-Helfer): Der Umbau von `ui/bar.rs` hat die Behebungen erhalten. `free_name` zählt
  platzierte Widgets (`name_taken`/`placed_widgets`), `add_widget` fasst die Schritte mit
  `join_since` zusammen, und `choice` gibt es nur noch in `widget_editor.rs`. Die übernommenen
  Regressionstests sind grün. Damit nachgeprüft.
- **P6v13-N1** (Tastenfelder eines Modus aus den Maschinen-Defaults): nicht Gegenstand, bleibt offen.

## Geprüft (kurz)

- Der gesamte Diff von `titlebar.rs` und `chrome.rs`: Hit-Test-Reihenfolge, Ecken, maximierter
  Fall, Umrechnung Punkte → physische Pixel mit `pixels_per_point` (einschließlich Zoom),
  Freigabe beim Drop auf fremdem Thread und bei gescheitertem `RemoveWindowSubclass`,
  `mem::forget` in `on_exit`.
- `pages.rs`/`kit.rs`: `locate`, `changed`, `problems`, `switch_tile`, `quick_choice`.
- Die Setter der Schnellwahlen: `set_placement`, `set_wallpaper_cover`, `apply_choice` (RGB),
  `updates::choose`, `choose_behaviour`.
- `import.rs`: Erkennung im Hintergrund, Meldungen ohne Pfade, nichts wird vor Save geschrieben.
- `migrate/neutral.rs`, `strings::neutral_help`.
- Die Kontrastrechnung `#8a8a8a`/`#8b8b8b` auf `#242424`.

## Neue Befunde

### P6v15-M1 (mittel) – `layout.default` wird auf „More options“ geleitet, wo es nicht steht
`LAYOUT_SUBPAGES` (`crates/settings/src/ui/pages.rs:490-501`) gibt „More options“ den ganzen
Abschnitt `layout`. Keine Unterseite nennt `layout.default`, deshalb liefert `Page::locate`
(`pages.rs:296-307`) dafür `Some("more")`. Die Unterseite lässt `default` aber aus
(`LAYOUT_SHOWN`, `pages.rs:504`). Gezeigt wird der Schlüssel auf der Seite selbst (Schnellwahl
und Zeile, `pages.rs:522-533`). Folgen:
- Die Suche nach „Default layout“ und ein Sprung aus der Problemliste öffnen eine meist leere
  Unterseite „More options“. Der Suchtreffer nennt auch diesen Pfad.
- Ein Problem an `layout.default` zählt auf der Kachel „More options“ und in deren Kopf.
- Nach einer Schnellwahl in einer Datei ohne `[layout]` meldet `doc.changes()` den Pfad `layout`.
  Dann trägt die Unterseite „More options“ den Chip „1 changed“, obwohl dort nichts geändert ist.

Tests `the_default_layout_is_located_on_the_page`, `every_search_target_is_shown_where_locate_points`
und `problem_jumps_to_concrete_settings_land_on_them` sind rot. Behebung: Die Schlüssel der Seite
selbst von `locate` ausnehmen, wie es `bar::locate` mit `MAIN_KEYS` tut. Dazu den globalen
Reichweiten-Test in die Suite übernehmen.

### P6v15-N1 (niedrig) – Schnellwahl-Schlüssel von Bar und Wallpaper werden nicht markiert
Beim Sprung zu `bar.enabled`, `bar.position`, `wallpaper.enabled` oder `wallpaper.span` öffnet
sich die richtige Seite. Die Schnellwahl nimmt die Markierung aber nicht auf
(`crates/settings/src/ui/bar.rs:181`, `crates/settings/src/ui/fx.rs:505`; `kit::quick_choice`
kennt keinen Pfad). Die alten Zeilen wurden markiert. Lighting zeigt `enabled`/`source` zusätzlich
als Zeilen und ist deshalb nicht betroffen, die App-Regeln rufen `take_highlight` auf
(`rules_page.rs:1254`). Behebung: `take_highlight` für die Schlüssel der Schnellwahl auf deren
Antwort, wie in `rules_page.rs`.

### P6v15-N2 (niedrig) – Updates-Schnellwahl ist zwei Undo-Schritte
`updates::choose` (`crates/settings/src/ui/updates.rs:112-124`) verspricht „one undo step“. Es
setzt `enabled` und `channel` aber ohne `undo_mark`/`join_since`. Von *Off* nach *Prereleases*
nimmt ein Strg+Z nur den Kanal zurück, die Aktualisierung bleibt eingeschaltet (Test
`update_choice_is_one_undo_step` rot). Behebung: wie `bar::set_placement` mit `join_since`.

### P6v15-N3 (niedrig) – Maximieren-Knopf per Tastatur wirkungslos
`window_button` gibt dem Maximieren-Knopf `Sense::click()`. Er ist per Tab fokussierbar und
meldet sich AccessKit als „Maximize“. `chrome.rs:130-131` wertet `max.clicked()` aber nicht aus,
deshalb tun Enter, Leertaste und eine Bedienungshilfe nichts. Maus-Klicks gehen über die
Nicht-Client-Nachrichten und funktionieren. Behebung: Bei `max.clicked()` `TitleBar::toggle_maximize`
aufrufen; die Methode gibt es schon, sie wird bisher nur in Tests benutzt.

### P6v15-N4 (niedrig) – Kleinigkeiten
- `docs/settings.md:242-243`: „The client chose `#8a8a8a` …“. Das ist eine Notiz aus dem
  Auftrag, kein Text für Nutzer. Besser wäre ein schlichter Satz zum Kontrast.
- Doppelte Schlüssellisten (`pages.rs:358-409`, `718-749`): Gruppen und `SubDef`s sollten aus
  einer Quelle kommen (siehe M1).

## Nicht geprüft

Keine Programme gestartet, keine Bedienung des Desktops (Vorgabe). Diese Punkte muss der
Auftraggeber am Bildschirm prüfen:
- das echte Ziehen, Doppelklicken und Einrasten,
- das Snap-Layout-Flyout von Windows 11,
- das Aussehen der oberen Rahmenkante unter Windows 10,
- das Verhalten beim Maximieren mit automatisch ausgeblendeter Taskleiste,
- das Wechseln zwischen Monitoren mit verschiedener Skalierung.

Das Aussehen habe ich nur über die Headless-Zeichnung geprüft.

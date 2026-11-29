# Phase 9 – Wallpaper-Widgets (Nachtrag: Homelab-Statuskacheln), Versuch 13
**Note: 8.4 / 10** — NICHT BESTANDEN (Schwelle 8.5)

## Zusammenfassung

Nachtrags-Review zu Commit `fe984f1` („feat(fx): homelab status tiles as free wallpaper
widgets“, `git diff c935706..fe984f1`). Neu sind sieben Arten von `[[wallpaper.widgets]]`:
`kubernetes`, `glances`, `crontab-ui`, `backup-ui`, `gatus`, `argocd` und `komodo`. Dazu gehören
die neue Crate `tessera-homelab` (Abfragen über WinHTTP, Auswertung, Layout), die Verweise auf
Secrets in `tessera-config` (`credman:`/`env:`), das Rastern mit Direct2D und das Öffnen per
Klick in `tessera-fx` sowie Editor und Vorschau in der Einstellungs-App. Kriterien und Gewichte
wie in Versuch 11/12. Reviewer: unabhängiger Review-Agent, Reasoning high. Produktcode habe ich
nicht geändert. Meine Tests liegen in `review-tests/phase-9-attempt-13.rs`.

**Ergebnis:** Eine sorgfältige, gut geschichtete Umsetzung. Die Fachlogik (Parser, Ansicht,
Layout, Quelle) ist ohne Netz und ohne Fenster testbar, und jede Kachel ist ein eigenes, frei
platzierbares Widget. Die Sicherheitsvorgaben sind fast vollständig erfüllt:

- Secrets stehen nur als `credman:`/`env:`-Verweis in der Konfiguration. Ein Klartext wird
  nicht behalten und nicht zitiert, und `HttpRequest` zeigt im `Debug` nur die Header-Namen.
- WinHTTP folgt keinen Weiterleitungen (`WINHTTP_DISABLE_REDIRECTS`) und hat keine
  Zertifikatsausnahmen.
- Adressen mit `user:pw@` werden für `url` und `link` abgelehnt.
- Für `ShellExecuteW` gehen nur geprüfte http(s)-Links durch.
- Die Klick-Erkennung kommt ohne Hook und ohne Code in Explorer aus.

Schwellen (85/95), Farbregel und „im Plan x/y“ von backup-ui, Pause und Fortsetzen,
Deduplizierung über Monitore und Rastern nur bei Änderung sind korrekt. Raw Input läuft nur,
solange eine Kachel mit Link gezeichnet wird.

Durchgefallen ist der Versuch knapp, wegen zweier mittlerer Befunde in ausdrücklichen
Schwerpunkten und mehrerer Ungenauigkeiten in der Doku:

- `source_error` enthält entgegen der Doku die ganze Adresse (N1).
- Eine fehlgeschlagene Cron-Aufgabe verschwindet von der Kachel, sobald drei andere früher
  laufen (N2).
- Dazu kommen kleinere Lücken: eine Kachel, die ewig „lädt“ (N3), ein unsichtbarer Klickbereich
  (N11) und das unvollständige Löschen des Header-Speichers (N9).

## Bewertung nach Kriterien

| Kriterium | Gewicht | Teilnote | Begründung |
|---|---|---|---|
| Korrektheit & Robustheit | 35 % | 8.1 | Positiv: Alle sieben Parser lesen die beschriebenen bzw. veröffentlichten Antworten, nachgeprüft mit eigenen Antworten je System. Schwellen `>=` 85/95, die Farbregel von backup-ui (rot bei `overdue`, gelb bei `warning`/`nodata`), `failed`/`missed` rot. Pause ohne Abruf, Abruf sofort nach dem Fortsetzen, eine Abfrage pro System über alle Monitore, Rastern nur bei geändertem `TileRequest`. Die Sicherheit ist fast vollständig (siehe oben). Abzug: `source_error` zeigt die Adresse (N1). Eine fehlgeschlagene Aufgabe kann unsichtbar sein (N2). Eine vom Check akzeptierte Adresse ergibt eine Kachel, die ewig „lädt“ (N3). Gerundete Prozentwerte und ihre Farbe widersprechen sich an den Schwellen (N4). Ein Klick auf ein Fenster, das beim Klick verschwindet, kann den Link öffnen (N8). Der Header-Speicher wird nur teilweise gelöscht (N9). Eine Kachel mit `opacity = 0` bleibt klickbar (N11). |
| Feature-Vollständigkeit | 20 % | 8.8 | Vorhanden: sieben Kacheln als einzelne Widgets mit Anker und Größe, Klick öffnet die App, 15 s, 85/95, deutsche und englische Beschriftung, Editor mit Vorschau mit Beispielwerten, Hilfe zu `cmdkey`, Schema. Abzug: „rot bei failed/missed“ greift nur bei den drei nächsten Aufgaben (N2). Die letzte Sicherung zeigt eine Uhrzeit, die backup-ui so nie geliefert hat (N5). |
| Testqualität & Abdeckung | 15 % | 8.5 | Breite Tests: Parser, Ansicht, Layout und Platzierung, Quelle (Pause, Plan, Fehler), Basic/Bearer/Komodo-Header ohne Secret im `Debug`, Ablehnung von `user:pw@`, Validierung, Service (Start, Pause, Stopp, `source_error`), Einstellungs-App und Rastern mit Direct2D (Windows). Lücken: Kein Test prüft, dass `source_error` ohne Adresse ist (N1). Kein Test hat eine fehlgeschlagene Aufgabe hinter den nächsten drei (N2). Kein Test prüft, ob `is_web_address` und `Target::of` übereinstimmen (N3). Die Klicklogik von `ClickWatch` (Down/Up, erneutes Öffnen, Desktop-Prüfung) steckt zwischen Win32-Aufrufen und ist nicht testbar. |
| Performance / geringe Last | 10 % | 9.0 | Kein Abruf, solange alles pausiert ist. Ein Abruf pro System, Antworten bis 4 MiB, Rastern nur bei Änderung (über die Minute höchstens einmal neu gelayoutet). Ein Standbild zeichnet einen Frame pro Änderung. Raw Input wird beim letzten sichtbaren Link abgemeldet. Kleiner Abzug: Bei mehreren Monitoren läuft Raw Input mit der Abfragerate der Maus weiter, wenn das Vollbildspiel auf einem anderen Monitor als die Kachel läuft (N10). Eine durchsichtige Kachel hält ihn ebenfalls an (N11). |
| Codequalität | 10 % | 8.8 | Klare Trennung: Crate ohne UI, `Fetch`/`Secrets` als Traits, reine Funktionen für Treffer und Klick. Kein `unwrap`/`expect` außerhalb von Tests, jeder `unsafe`-Block hat `SAFETY`. Abzug: ein verwaister Doc-Kommentar (`validate.rs:1417`). Die sieben Kachelarten werden an mehreren Stellen einzeln aufgezählt statt über `is_tile()` (`widgets.rs:521-528`, `widget_editor.rs:378-384`, `:742-748`). Das Löschen des Header-Speichers (N9) leistet weniger, als der Kommentar sagt. |
| Dokumentation | 10 % | 7.6 | `wallpapers.md` ist ausführlich und anschaulich (Anfragen je System, Rechte, Zertifikate, Klicks, Last), die Beispiele nutzen `example.internal`, CHANGELOG und HANDOFF sind gepflegt. Mehrere Aussagen stimmen aber nicht: `source_error` „without addresses“ (N1). „A tile without a usable `url` is not drawn“ (N3). „at most 16“ Widgets, „default: the kind“ und „a timeout of 10 seconds“ (N7). |

**Rechnung:**
0.35 × 8.1 + 0.20 × 8.8 + 0.15 × 8.5 + 0.10 × 9.0 + 0.10 × 8.8 + 0.10 × 7.6
= 2.835 + 1.760 + 1.275 + 0.900 + 0.880 + 0.760 = **8.410 ≈ 8.4**

## Status früherer Befunde

| ID | Status | Beleg |
|---|---|---|
| P9v12-N1 (Niedrig) | nicht betroffen | Der Commit ändert `crates/lyrics` nicht; der Befund bleibt offen wie in Versuch 12. |

## Geprüft

- `cargo fmt --all -- --check`: sauber.
- `cargo clippy -p tessera-homelab -p tessera-config -p tessera-fx --all-targets --no-deps -- -D warnings`
  sauber, ebenso `tessera-settings` mit `--lib`. Dasselbe für alle vier Crates mit
  `--all-targets --target x86_64-pc-windows-gnu`: sauber, nur die bekannten windres-Hinweise.
- `cargo test -p tessera-config -p tessera-homelab`: grün (303 Tests in config, dazu die übrigen
  Test-Targets). `cargo test -p tessera-fx --lib`: 235 grün, 1 bekannter Fehlschlag
  (`deciding_never_waits_for_media_files`, UNC-Pfad unter Linux).
  `cargo test -p tessera-settings --lib`: 463 grün.
- Windows: `cargo test --no-run --target x86_64-pc-windows-gnu` scheitert am fehlenden
  `x86_64-w64-mingw32-dlltool`. `cargo check --tests --target x86_64-pc-windows-gnu -p tessera-fx
  -p tessera-homelab` ist sauber. Die Windows-Tests (`tiles_are_rasterized`, Klick) konnte ich
  nicht ausführen.
- Eigene Tests `review-tests/phase-9-attempt-13.rs`, vorübergehend per `#[path]` in
  `crates/fx/src/lib.rs` eingebunden und danach zurückgesetzt (`git status`: nur die Testdatei
  und dieser Bericht): 10 grün. Zwei prüfen das Soll (die Parser aller sieben Systeme mit den
  Antworten des Homelab-Teams; die Schwellen und die Farbregel von backup-ui). Acht belegen
  N1–N7 und N11.
- Durchgesehen und in Ordnung:
  - Sicherheit:
    - Kein Folgen von Weiterleitungen und keine Cookies (`win.rs:180-183`), keine Option gegen
      die Zertifikatsprüfung.
    - Prüfung der Adressen: `Target::of` lehnt `@` ab, ebenso `has_userinfo` in
      `validate.rs`/`tile_link`.
    - Secrets: `SecretRef` deserialisiert nie zum Klartext. Die Fehlertexte von `Secrets::read`
      nennen nur den Namen des Verweises. In den Logs stehen nur Adressen ohne Zugangsdaten.
    - Ein Zeilenumbruch in Header-Werten wird entfernt (`win.rs:96`).
    - `ShellExecuteW` erhält nur `tile_link()`. Die Einstellungs-App speichert bei Fehlern nicht,
      ein versehentlich eingetippter Klartext landet also nicht in der Datei.
  - Quelle:
    - Ein Abruf pro Abfrage zur Zeit; die nächste Fälligkeit zählt ab dem Ende des Abrufs.
    - Pausiert ist sie, wenn alle Flächen mit Kachel pausiert sind (`homelab.rs:34-47`). Nach dem
      Fortsetzen holt sie fällige Abrufe sofort nach.
    - Späte Ergebnisse entfernter Abfragen werden verworfen.
  - Render-Thread:
    - `tiles_seen = (serial, minute)`; neu gelayoutet wird nur bei nicht pausierter Fläche.
    - Neu gerastert wird nur bei geändertem `TileRequest` (`render.rs:1022-1037`).
    - Treffer werden nur von nicht pausierten Flächen und nur bei Änderung veröffentlicht
      (`render.rs:2282-2294`). Ein Geräteverlust und entfernte Flächen leeren sie, und Raw Input
      wird abgemeldet.
  - Klick:
    - Klick innerhalb von 0.6 s und ±4 px.
    - Desktop-Prüfung über `WindowFromPoint`/`GA_ROOT` (`Progman`/`WorkerW`).
    - Symbolprüfung über UI Automation auf einem eigenen STA-Thread.
    - Kein zweites Öffnen innerhalb von 1.5 s.
    - Vertauschte Maustasten über `SM_SWAPBUTTON`.
  - Layout: Platzierung mit Anker innerhalb des Monitors, auch für eine Fläche, die über mehrere
    Monitore reicht (Ursprung −1920).

## Neue Befunde

| ID | Schweregrad | Datei:Zeile | Befund |
|---|---|---|---|
| P9v13-N1 | Mittel | `crates/fx/src/widgets.rs:404`, `crates/homelab/src/win.rs:193` (ebenso `:196`, `:211`, `:222`, `:229`), `docs/wallpapers.md:1415` | `source_error` ist `TileError::detail`, und das übernimmt den Text des Transports unverändert. WinHTTP-Fehler beim Senden und Empfangen, also fast alle (keine Antwort, Name unbekannt, Zeitüberschreitung, Zertifikat), beginnen mit der ganzen Adresse samt Pfad und Query (`failure(&request.url, &e)`). Die Doku verspricht für `tesserac fx status` „the reason in words, without addresses or secrets“. Interne Hostnamen und ein eventuell in der Query stehender Schlüssel landen so im Status. Beleg: `source_error_carries_the_address_of_the_request`. Vorschlag: In der Telemetrie `reason()` (in Englisch) oder ein Detail ohne Adresse melden, die Adresse nur im Log führen und das mit einem Test festhalten. |
| P9v13-N2 | Mittel | `crates/homelab/src/data.rs:490-491`, `crates/homelab/src/fetch.rs:405`, `crates/homelab/src/view.rs:314-327` | Die crontab-ui-Kachel sortiert nach der nächsten Laufzeit und zeigt nur die nächsten drei Aufgaben. Eine fehlgeschlagene Aufgabe, die später läuft als drei andere, hinterlässt keine Spur, weder als rote Zeile noch als Hinweis. Typischer Fall: ein nächtlicher Lauf ist fehlgeschlagen, tagsüber laufen stündliche Aufgaben. Die Kachel ist dann fast den ganzen Tag grün, obwohl der Auftraggeber „failed und missed sind rot“ verlangt. Beleg: `a_failed_job_after_the_next_three_is_not_shown`. Vorschlag: Aufgaben mit Problem bevorzugt zeigen oder ihre Zahl im freien Hinweis oben rechts nennen („1 fehlgeschlagen“, rot). |
| P9v13-N3 | Niedrig | `crates/fx/src/homelab.rs:66-74`, `crates/homelab/src/fetch.rs:47`, `crates/config/src/widget.rs:949`, `docs/configuration.md:1562` | `is_web_address`, die Prüfung der Konfiguration, akzeptiert Adressen, die `Target::of` ablehnt, etwa `https://h:99999` oder `https://h:abc`. Die Quelle bekommt dann keine Abfrage, `TileRequest::of` zeichnet die Kachel aber trotzdem: sie zeigt für immer „loading“, ohne `source_error`. Laut Doku wird eine solche Kachel nicht gezeichnet. Beleg: `an_address_the_transport_refuses_shows_loading_for_ever`. Vorschlag: In der Prüfung `Target::of` verwenden (Fehler) und eine Kachel ohne Abfrage nicht zeichnen oder einen Fehler zeigen. |
| P9v13-N4 | Niedrig | `crates/homelab/src/view.rs:227`, `:273`, `:280` | Der angezeigte Wert ist gerundet, die Farbe richtet sich nach dem genauen Wert. 84.6 % erscheint als „85 %“ in Weiß, 94.5 % als „95 %“ in Gelb, obwohl ab 85 % gelb und ab 95 % rot verlangt ist. Beleg: `rounded_percent_and_tone_disagree_at_the_thresholds`. Vorschlag: Die Farbe vom gerundeten Wert ableiten. |
| P9v13-N5 | Niedrig | `crates/homelab/src/data.rs:578`, `crates/homelab/src/view.rs:349` | backup-ui liefert `lastSuccess` als gerundeten relativen Text („vor 1 Stunde“, „vor 2 Tagen“). Daraus wird `generatedAt − Dauer`, angezeigt als Uhrzeit auf die Minute („Do 15:37“). Die Minuten stammen aus `generatedAt` und nicht von der Sicherung; bei „vor 2 Tagen“ kann die Zeit um Stunden falsch sein. Beleg: `a_relative_last_success_becomes_a_clock_time`. Vorschlag: Den Text von backup-ui zeigen (er wird alle 15 s neu geholt) oder höchstens auf die Einheit des Textes runden. |
| P9v13-N6 | Niedrig | `crates/settings/src/ui/widget_editor/tile_editor.rs:185-190`, `:270`, `:278` | Leert man in der Einstellungs-App das Feld „Token“, „Password“, „API key“ oder „API secret“, wird `token = ""` geschrieben. Die Prüfung meldet das als „looks like a secret written into the configuration“ und sperrt das Speichern, bis man die Zeile zurücksetzt. Beleg: `an_emptied_secret_reads_as_a_plaintext_secret`. Ähnlich beim Feld „Opens“: Ein geleertes Feld schreibt `link = ""` (öffnet nichts), zeigt aber den Platzhalter „empty: opens the address“. Vorschlag: Ein leeres Feld entfernt den Schlüssel, der Platzhalter beschreibt den Zustand „nicht gesetzt“. |
| P9v13-N7 | Niedrig | `docs/configuration.md:1508`, `docs/wallpapers.md:1306`, `docs/wallpapers.md:1406`, `crates/config/src/validate.rs:1417` | Doku und Code weichen ab. (a) `MAX_WIDGETS` ist jetzt 32 (`widget.rs:26`), die Referenz sagt „at most 16“. Auch CHANGELOG nennt die Änderung nicht, obwohl 0.5.0 mit mehr als 16 Widgets die Datei verwirft. Beleg: `the_reference_names_the_old_widget_limit`. (b) Laut „the title of the tile (default: the kind)“ ist der Standardtitel die Art. Tatsächlich ist es „Crontab“, „Backups“, „Gatus“, „Argo CD“ oder „Komodo“, bei `kubernetes`/`glances` der erste Teil des Hostnamens. Die Zeile `name` in `configuration.md` erwähnt die Kachel gar nicht. (c) „Requests have a timeout of 10 seconds“: Die 10 s gelten je Phase (Auflösen, Verbinden, Senden, Empfangen, `win.rs:145`). `kubernetes` und `glances` stellen drei Anfragen nacheinander, eine Kachel kann also deutlich länger warten. (d) Ein verwaister Doc-Kommentar („Whether an address carries …“) hängt über `status_tile`. |
| P9v13-N8 | Niedrig | `crates/fx/src/win/click.rs:152`, `:160` | Die Desktop-Prüfung läuft nur beim Loslassen, das Drücken merkt sich nur Ort und Zeit. Verschwindet das Fenster unter dem Zeiger durch den Klick selbst, kann der Link aufgehen: Schließen-Knopf eines Fensters über der Kachel, Eintrag eines Kontextmenüs, ein Flyout, das sich beim Klick schließt. Ob das passiert, hängt davon ab, ob das Fenster schon weg ist, wenn der UI-Thread `WindowFromPoint` aufruft. Unter Linux kann ich das nicht nachstellen. Vorschlag: Auch beim Drücken prüfen, dass der Desktop unter dem Zeiger liegt, und nur öffnen, wenn beide Prüfungen zutreffen. |
| P9v13-N9 | Niedrig | `crates/homelab/src/win.rs:92-101`, `crates/homelab/src/fetch.rs:305-318`, `:364` | `HeaderBlock` löscht nur seinen UTF-16-Puffer, und auch den nur teilweise. Er wächst per `extend` aus `Vec::new()`, die alten Puffer gehen dabei ungelöscht an den Allokator zurück. Ungelöscht bleiben außerdem das gelesene Secret (`String`), die Header-Werte (`format!("Bearer …")`, `X-Api-Key`), ihre Kopie pro Anfrage (`headers.to_vec()`) und die gefilterte Kopie in `HeaderBlock::of`. Laut Vorgabe wird der Header-Speicher gelöscht; tatsächlich liegt das Secret nach jeder Anfrage mehrfach in freigegebenem Speicher. Vorschlag: Kapazität vorab reservieren und die UTF-8-Kopien als zeroisierende Puffer führen (etwa `zeroize`) oder die Zusage im Kommentar auf den UTF-16-Block beschränken. |
| P9v13-N10 | Niedrig | `crates/fx/src/win/click.rs:5-6` | Laut Kommentar wird ein Vollbildspiel nicht beobachtet, weil nur Treffer von nicht pausierten Flächen zählen. Das gilt nur, wenn das Spiel auf dem Monitor der Kachel läuft. Mit Kachel auf Monitor 2 und Spiel auf Monitor 1 bleibt Raw Input mit `RIDEV_INPUTSINK` aktiv, und jede Mausbewegung im Spiel erreicht den UI-Thread (bei 1000 Hz Abfragerate 1000 `WM_INPUT` pro Sekunde, je ein `GetRawInputData` und ein `GetSystemMetrics`). Vorschlag: Den Kommentar und `wallpapers.md` genau fassen, eventuell bei einer Vollbildanwendung im Vordergrund auf irgendeinem Monitor nicht beobachten. |
| P9v13-N11 | Niedrig | `crates/fx/src/homelab.rs:83-87` | Laut Doc-Kommentar zählt eine ganz durchsichtige Kachel nicht als sichtbar. `TileRequest::visible` prüft aber nur die Größe. Eine Kachel mit `opacity = 0` wird gerastert (alle Pixel durchsichtig), als Klickziel veröffentlicht und hält Raw Input aktiv. Ein unsichtbarer Bereich des Desktops öffnet dann einen Link. Beleg: `a_fully_transparent_tile_still_counts_as_visible`. Vorschlag: `opacity <= 0` als unsichtbar behandeln. |

## Was für 8.5 fehlt

- **P9v13-N1** beheben: `source_error` ohne Adresse und ohne Query, mit Test.
- **P9v13-N2** beheben: Eine fehlgeschlagene oder ausgebliebene Aufgabe muss auf der Kachel rot
  sichtbar sein, auch wenn sie nicht zu den nächsten drei gehört; mit Test.
- **P9v13-N7** (a)–(c) und die Aussage zu N3 in der Doku richtigstellen, am besten N3 im Code
  beheben (Prüfung mit `Target::of`).
- Wünschenswert, für 8.5 nicht zwingend: N4, N6, N8, N9, N11.

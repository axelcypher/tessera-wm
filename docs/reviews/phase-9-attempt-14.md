# Phase 9 – Wallpaper-Widgets (Nachtrag: Homelab-Statuskacheln), Versuch 14
**Note: 8.9 / 10** — BESTANDEN (Schwelle 8.5)

- **Phase:** 9 (Nachtrag Homelab-Statuskacheln), Versuch 14
- **Geprüfter Commit:** `f3220b4` („fix(homelab): findings of review phase 9 attempt 13“), geprüft als
  `git diff fe984f1 f3220b4`; Feature-Commit `fe984f1`, soweit für das Urteil nötig
- **Reviewer:** unabhängiger Review-Agent, Reasoning high
- **Eigene Tests:** `review-tests/phase-9-attempt-14.rs` (Produktcode nicht geändert)

## Zusammenfassung

Der Commit behebt alle Befunde von Versuch 13. Beide mittleren Befunde sind sauber erledigt und
mit Tests abgesichert:

- **N1:** `source_error` nennt jetzt nur den festen Pfad der Anfrage und den Grund.
  - Der WinHTTP-Transport nennt in seinen Fehlern den Schritt statt der Adresse.
  - `without_address` entfernt zusätzlich Adresse, Host und Query, falls ein Transport sie doch
    nennt.
  - Die volle Adresse steht nur im Debug-Log.
- **N2:** Fehlgeschlagene und ausgebliebene Cron-Aufgaben haben Vorrang vor den übrigen.
  - crontab-ui wird mit `limit=50` abgefragt. Das ist laut Antwort des Homelab-Teams das Maximum
    der API (Standard 5, sonst 400).
  - Eine Aufgabe mit Problem erscheint also rot, auch wenn sie erst spät wieder läuft.

Die niedrigen Befunde sind ebenfalls behoben:

- **Adressprüfung (N3):** Konfiguration und Transport nutzen jetzt dieselbe Zerlegung
  (`WebTarget`).
- **Anzeige:** Die Farbe folgt dem gerundeten Wert (N4). `lastSuccess` bleibt relativer Text (N5).
- **Einstellungs-App (N6):** Ein geleertes Feld entfernt den Schlüssel, dazu kommt „Open nothing“.
- **Doku (N7, N10):** ist richtiggestellt.
- **Klick (N8):** Der Desktop wird beim Drücken und beim Loslassen geprüft.
- **Secrets (N9):** Header-Werte und Secrets werden nach Gebrauch gelöscht, auch der Puffer von
  `CredReadW`.
- **Transparenz (N11):** Eine Kachel mit `opacity = 0` wird nicht gezeichnet und nimmt keine
  Klicks an.

Neu sind nur niedrige Befunde:

- eine durch einen eingeschobenen Absatz zerrissene Tabelle in `wallpapers.md` (N1),
- eine durchsichtige Kachel, die weiter abgefragt und als `drawing` gemeldet wird (N2),
- eine veraltete Schema-Beschreibung (N3),
- zwei Kleinigkeiten (N4, N5).

## Bewertung nach Kriterien

| Kriterium | Gewicht | Teilnote | Begründung |
|---|---|---|---|
| Korrektheit & Robustheit | 35 % | 9.0 | Positiv: `source_error` ist frei von Host, Port und Query, nachgeprüft auch mit Query in `url`. Prüfung und Transport akzeptieren dieselben Adressen (15 Grenzfälle, darunter Port 65535/65536, leerer Port, IPv6 mit und ohne Klammern, Leerzeichen, `user:pw@`). Eine unbrauchbare Adresse wird nicht abgefragt und nicht gezeichnet; der Status meldet `unavailable` mit Grund. Cron-Auswahl: Probleme zuerst, nach Zeit, danach die nächsten Läufe. Ton und Prozentanzeige stimmen für jeden Wert von 0 bis 100 (Schritt 0,01) überein. Secrets: `HttpRequest`, `Headers` und `SecretText` löschen beim Drop mit `write_volatile`. `HeaderBlock` reserviert vorab, die Werte werden ohne Zwischenkopie aufgebaut. Der Puffer von `CredReadW` wird vor `CredFree` gelöscht. Alle `unsafe`-Blöcke haben `SAFETY`. Klick: Prüfung beim Drücken und Loslassen. Abzug: Eine Kachel mit `opacity = 0` wird weiter alle 15 s abgefragt, liest also auch ihre Zugangsdaten, und gilt im Status als `drawing` (N2). `without_address` ersetzt den Host nur als Teilzeichenkette und achtet dabei auf Groß- und Kleinschreibung (N5, nur als Rückfall relevant). |
| Feature-Vollständigkeit | 20 % | 9.1 | Alle Vorgaben erfüllt: `failed`/`missed` rot, auch hinter den nächsten drei. backup-ui zeigt `lastSuccess` als deutschen Text bzw. englisch in derselben Zeitspanne, ohne erfundene Uhrzeit. Die Einstellungs-App hat „Open nothing“ und entfernt geleerte Felder. Die Hilfe nennt Castellan als Quelle der Zugänge `tessera/…`. |
| Testqualität & Abdeckung | 15 % | 8.9 | Zu jedem Befund gibt es einen Test, im Produkt (`fetch.rs`, `data.rs`, `view.rs`, `homelab.rs`, `widgets.rs`, `validate.rs`, `configuration_doc.rs`, `tile_editor.rs` mit echter egui-Eingabe) und in den übernommenen Review-Tests (`review_p9a13.rs`). Lücken: Die Klicklogik (Drücken/Loslassen) sitzt weiter zwischen Win32-Aufrufen und ist ungetestet. Das Löschen der Secrets ist nicht prüfbar, aber nachvollziehbar. Kein Test vergleicht Prüfung und Transport systematisch; das holt mein Test `check_and_transport_accept_the_same_addresses` nach. |
| Performance / geringe Last | 10 % | 9.0 | Mausbewegungen ohne Tastenwechsel kosten nur noch ein `GetRawInputData` (früher Rückkehr bei `usButtonFlags == 0`). Eine unbrauchbare Adresse startet keine Quelle. Kleiner Abzug: Eine ganz durchsichtige Kachel hält die Abfrage am Laufen (N2). |
| Codequalität | 10 % | 8.9 | Eine gemeinsame Adresszerlegung statt zweier; `Target` ist nur noch ein Re-Export. `wipe` und die RAII-Hüllen sind klar und knapp. Die Auswahl der Aufgaben besteht aus zwei stabilen Sortierungen und ist gut kommentiert. Abzug: Die veraltete Doc-Beschreibung von `CrontabUi` steht so auch im generierten Schema (N3). Der Kommentar von `ago_en` verspricht „in the unit it was given in“ (N4). |
| Dokumentation | 10 % | 8.4 | Behoben: 32 Widgets (mit Test), Standardtitel, Zeitlimit je Schritt, adressfreie Fehler mit Beispiel, Klickregeln, Vollbild auf anderem Monitor, Castellan, CHANGELOG. Abzug: Der neue Absatz zu backup-ui steht mitten in der Tabelle „What each tile asks“. Die Zeilen `gatus`, `argocd` und `komodo` sind dadurch keine Tabellenzeilen mehr (N1). Dazu die veraltete Schema-Beschreibung (N3). |

**Rechnung:**
0.35 × 9.0 + 0.20 × 9.1 + 0.15 × 8.9 + 0.10 × 9.0 + 0.10 × 8.9 + 0.10 × 8.4
= 3.150 + 1.820 + 1.335 + 0.900 + 0.890 + 0.840 = **8.935 ≈ 8.9**

## Status früherer Befunde

| ID | Status | Beleg |
|---|---|---|
| P9v13-N1 (Mittel) | behoben | `win.rs:200-246`: Die Fehler nennen den Schritt, nicht die Adresse. `fetch.rs:384-389` stellt den Pfad voran und loggt die Adresse nur mit `debug`. `without_address` (`fetch.rs:399`) dient als Rückfall. Tests: `errors_name_the_path_never_the_address`, `tiles_report_their_source`, `source_error_names_the_path_never_the_address` und mein Test `source_error_has_no_host_port_or_query` (auch mit Query in `url`). Doku: `wallpapers.md:1435-1440`. |
| P9v13-N2 (Mittel) | behoben | `data.rs:495-501`: Probleme zuerst, dann die nächsten Aufgaben, angezeigt nach Zeit. `fetch.rs:351` fragt `?limit=50` ab, das Maximum von crontab-ui laut Antwortformat des Homelab-Teams. Tests in `data.rs` und `review_p9a13.rs`. Mein Test `several_failures_fill_the_three_places` prüft mehr als drei Fehler. Rest: die Schema-Beschreibung (P9v14-N3). |
| P9v13-N3 (Niedrig) | behoben | `WebTarget` (`widget.rs:951`) ist die gemeinsame Zerlegung. Die Prüfung meldet „is not a usable address“ (`validate.rs:1434`, `:1444`). `TileRequest::of` gibt ohne Abfrage `None`, und die Telemetrie meldet „the tile has no usable url“ (Status `unavailable`). Doku `wallpapers.md:1400-1402`. |
| P9v13-N4 (Niedrig) | behoben | `view.rs:121` rundet vor dem Vergleich wie `percent`. Mein Test `tone_follows_the_shown_percent_everywhere` prüft das auf dem ganzen Bereich. |
| P9v13-N5 (Niedrig) | behoben | `data.rs:584-595` erfindet keine Uhrzeit mehr. Deutsch zeigt den Text von backup-ui, Englisch `ago_en`. Tests: `the_last_backup_is_named_as_backup_ui_names_it`, `a_relative_last_success_stays_relative`. |
| P9v13-N6 (Niedrig) | behoben | `edit_optional` (`tile_editor.rs:196`) entfernt den Schlüssel bei leerem Feld. „Open nothing“ schreibt `link = ""`. Test `emptied_fields_remove_their_key` mit Tastatureingabe. `settings.md` ist gepflegt. |
| P9v13-N7 (Niedrig) | behoben | (a) `configuration.md:1508` nennt 32, mit Doku-Test, und der CHANGELOG nennt die Rückwärtsgrenze. (b) Die Standardtitel stehen in `configuration.md:1532` und `wallpapers.md:1344`. (c) Zeitlimit je Schritt: `wallpapers.md:1423-1426`. (d) Der verwaiste Kommentar ist durch `NOT_USABLE` ersetzt. |
| P9v13-N8 (Niedrig) | behoben | `click.rs:162-164`: Ein Klick beginnt nur, wenn beim Drücken eine Kachel mit Link und der Desktop unter dem Zeiger liegen. Beim Loslassen wird erneut geprüft. Doku `click.rs:12-15` und `wallpapers.md:1410-1414`. Unter Linux nicht ausführbar. |
| P9v13-N9 (Niedrig) | behoben | `wipe` (`fetch.rs:109`), `Drop` für `HttpRequest`, `SecretText` und `Headers`. Die Werte werden mit exakter Kapazität gebaut, ebenso `concat` und `base64`. `HeaderBlock` reserviert vorab. `decode_credential` löscht die UTF-16-Einheiten, `read_credential` den Blob von `CredReadW`. Kleine Restmenge, nicht bewertet: `String::from_utf16` kann bei Nicht-ASCII-Secrets neu allokieren, und WinHTTP kopiert die Header intern. |
| P9v13-N10 (Niedrig) | behoben | Der Kommentar in `click.rs:3-9` und die Doku `wallpapers.md:1431-1434` sind genau gefasst. Zusätzlich die frühe Rückkehr für reine Bewegungen (`click.rs:104-107`). |
| P9v13-N11 (Niedrig) | behoben | `homelab.rs:70`: `opacity <= 0` ergibt keine Anfrage zum Zeichnen. Ohne Zeichnen gibt es keinen Treffer und kein Raw Input. Test in `homelab.rs` und `review_p9a13.rs`. Rest: Abfrage und Status, siehe P9v14-N2. |
| P9v12-N1 (Niedrig) | nicht betroffen | `crates/lyrics` ist unverändert; der Befund bleibt wie in Versuch 12 offen. |

## Geprüft

- `cargo fmt --all -- --check`: sauber.
- `cargo clippy --no-deps -p tessera-config -p tessera-homelab -p tessera-fx --lib --tests -- -D warnings`:
  sauber.
- `cargo clippy --no-deps --target x86_64-pc-windows-gnu -p tessera-config -p tessera-homelab -p tessera-fx
  -p tessera-settings --all-targets -- -D warnings`: sauber, nur die bekannten windres-Hinweise.
- `cargo test -p tessera-config -p tessera-homelab`: grün (config 303 Tests, dazu die
  Integrationstests; homelab grün).
- `cargo test -p tessera-fx --lib`: 244 grün, 1 bekannter Fehlschlag
  (`deciding_never_waits_for_media_files`).
- `cargo test -p tessera-settings --lib`: 464 grün, 1 ignoriert.
- Eigene Tests: `review-tests/phase-9-attempt-14.rs`, vorübergehend per `#[path]` in
  `crates/fx/src/lib.rs` eingehängt und danach zurückgesetzt. 8 grün, Clippy sauber.
  - Fünf prüfen das Soll: Prüfung und Transport stimmen überein; `source_error` ist ohne Adresse;
    mehr als drei Fehler; Ton und Anzeige auf dem ganzen Bereich; `lastSuccess` in beiden
    Sprachen.
  - Drei belegen P9v14-N1 bis N3.
- Das Antwortformat von crontab-ui (`limit` 1–50, Standard 5, sonst 400) habe ich mit der Antwort
  des Homelab-Teams im Austauschordner abgeglichen. `limit=50` ist zulässig und das Maximum.

## Neue Befunde

| ID | Schweregrad | Datei:Zeile | Befund |
|---|---|---|---|
| P9v14-N1 | Niedrig | `docs/wallpapers.md:1380-1383` | Der neue Absatz zu backup-ui („backup-ui names the last success …“) steht mitten in der Tabelle „What each tile asks“, nach der Zeile `backup-ui`. Markdown beendet die Tabelle an der Leerzeile. Die Zeilen `gatus`, `argocd` und `komodo` erscheinen dann als Fließtext mit senkrechten Strichen. Beleg: `the_table_of_requests_is_cut_in_two`. Vorschlag: Den Absatz hinter die Tabelle setzen (vor „For `kubernetes` …“). |
| P9v14-N2 | Niedrig | `crates/fx/src/homelab.rs:39` und `:70`, `crates/homelab/src/fetch.rs:47`, `crates/fx/src/widgets.rs:574`, `docs/wallpapers.md:1414` | Eine Kachel mit `opacity = 0` „counts as hidden“: Sie wird nicht gezeichnet und nimmt keine Klicks an. `TileQuery::of` und `homelab_run` beachten die Deckkraft aber nicht. Das System wird weiter alle `refresh` Sekunden abgefragt, mit Lesen der Zugangsdaten. `tesserac fx status` meldet die Kachel nach der ersten Antwort als `drawing`. Beleg: `a_transparent_tile_is_asked_and_reported_drawing`. Vorschlag: Eine durchsichtige Kachel in `homelab_run` überspringen und im Status als `idle` oder mit einem Hinweis melden, oder die Doku präzisieren („still asked“). |
| P9v14-N3 | Niedrig | `crates/config/src/widget.rs:79-80`, `schema/tessera.schema.json:4811` | Die Doc-Beschreibung von `CrontabUi` sagt weiter „the next three jobs, red when one failed or was missed“. Sie landet so im generierten Schema und damit in den Editor-Hinweisen. Seit N2 werden Aufgaben mit Problem zuerst gezeigt. Beleg: `the_schema_names_the_old_choice_of_jobs`. Vorschlag: Text anpassen („three jobs: failed or missed ones first, then the next“) und das Schema mit `TESSERA_BLESS=1 cargo test -p tessera-config` neu erzeugen. |
| P9v14-N4 | Niedrig | `crates/homelab/src/view.rs:264-281` | Laut Kommentar zeigt `ago_en` die Zeit „in the unit it was given in“. Tatsächlich wählt es die größte Einheit, die die Dauer teilt: „vor 7 Tagen“ wird „1 week ago“, „vor 30 Tagen“ „1 month ago“, „gestern“ „1 day ago“. Die Zeitspanne stimmt, `wallpapers.md` („with the same rounding“) ist also richtig, nur der Kommentar nicht. Beleg (Teil von `last_success_in_both_languages`). Vorschlag: Kommentar anpassen oder die Einheit aus dem Text übernehmen. |
| P9v14-N5 | Niedrig | `crates/homelab/src/fetch.rs:399-407` | `without_address` ersetzt den Host als Teilzeichenkette und achtet dabei auf Groß- und Kleinschreibung. Nennt ein Transport den Host anders geschrieben (`GATUS.example.internal`), bleibt er stehen. Ein sehr kurzer Host (etwa `nas`) verändert dagegen Wörter des Grundes. Heute ohne Wirkung, weil WinHTTP-Fehler nur den Schritt nennen; die Funktion ist der Rückfall. Vorschlag: ohne Beachtung der Groß- und Kleinschreibung und nur an Wortgrenzen ersetzen, oder den Rückfall auf „Detail verwerfen, wenn er den Host enthält“ reduzieren. |

## Was für 8.5 fehlt

Keine Punkte offen. Empfohlen, für 8.5 nicht nötig: P9v14-N1 (Tabelle) und P9v14-N3 (Schema)
mit wenig Aufwand beheben, P9v14-N2 im Code oder in der Doku klären.

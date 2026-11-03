# Review Phase 4 – Statusleiste tessera-bar (Versuch 8, Nachprüfung: Widget `taskbar`)
**Note: 8.9 / 10** — BESTANDEN (Schwelle 8.5)

## Zusammenfassung
Kurze Nachprüfung des Commits `2ef07fe` („fix(bar): never block the taskbar on hung programs,
keep store apps grouped“) auf `dev`, der die drei Befunde aus Versuch 7 beheben soll. Kriterien
und Gewichte wie in Versuch 7. Am Produktcode habe ich nichts geändert. Eigene Tests habe ich
nicht angelegt: die Änderungen liegen ausschließlich in der Plattformschicht
(`platform/tasks.rs`), die sich ohne echte Fenster nicht prüfen lässt; geprüft wurde per
Code-Lesung und Vergleich mit dem Daemon.

Alle drei Befunde sind behoben, ohne dass etwas Erkennbares kaputtging. Ein neuer Randfall bei
der Zuordnung von Store-Apps bleibt (N1, Niedrig).

## Bewertung nach Kriterien
| Kriterium | Gewicht | Teilnote | Begründung |
|---|---|---|---|
| Korrektheit & Robustheit | 35 % | 8.9 | Klicks blockieren die Leiste nicht mehr (`ShowWindowAsync`), minimierte Store-Apps behalten Programm und Icon, verschobene Fenster wechseln die Leiste am Ende des Ziehens. Rest-Randfall: Zuordnung geht verloren, solange ein Rahmen gecloakt ist, und fehlt beim Start mit bereits minimierter App (N1). |
| Feature-Vollständigkeit (Wunsch) | 20 % | 9.0 | Unverändert vollständig. |
| Testqualität & Abdeckung | 15 % | 8.8 | Die Reviewer-Tests laufen als `crates/bar/tests/review_p4v7.rs` (7 grün), inhaltlich unverändert bis auf Importe und die Umbenennung des N2-Tests mit zutreffender Begründung. Die Plattformschicht bleibt naturgemäß ungetestet. |
| Performance / geringe Last | 10 % | 8.9 | `EVENT_SYSTEM_MOVESIZEEND` tritt nur am Ende eines interaktiven Ziehens auf; `hosted` ist klein, das `retain` mit linearer Suche über die Liste ist bei Dutzenden Fenstern vernachlässigbar. |
| Codequalität | 10 % | 9.0 | Klare Fallunterscheidung `(program, framed)`, Kommentare mit Befund-ID, `// SAFETY:` vorhanden, kein `unwrap`/`expect`. |
| Dokumentation | 10 % | 8.9 | `docs/bar.md` (`### taskbar`) und Moduldoku nennen jetzt Verschieben, asynchrones Wiederherstellen/Minimieren und Gruppierung minimierter Store-Apps; der Anspruch „a hung program cannot block the bar“ stimmt jetzt. „also while they are minimized“ gilt nicht für den Fall aus N1. |

Rechnung: 0.35·8.9 + 0.20·9.0 + 0.15·8.8 + 0.10·8.9 + 0.10·9.0 + 0.10·8.9
= 3.115 + 1.800 + 1.320 + 0.890 + 0.900 + 0.890 = **8.915 ≈ 8.9**

## Status der Befunde aus Versuch 7
| ID | Schweregrad | Status | Beleg |
|---|---|---|---|
| P4v7-N1 – synchrones `ShowWindow` auf fremden Fenstern | Mittel | **behoben** | `crates/bar/src/platform/tasks.rs:415` (`ShowWindowAsync(h, SW_RESTORE)`), `:429` (`ShowWindowAsync(h, SW_MINIMIZE)`); kein `ShowWindow` mehr im Import. Reihenfolge: das Wiederherstellen wird eingereiht, danach `SetForegroundWindow` (wartet nicht). Das minimierte Fenster wird zuerst aktiviert und vom eigenen Thread wiederhergestellt; da es dann bereits Vordergrund ist, darf `SW_RESTORE` aktivieren. Gleiches Muster wie im Daemon (`crates/daemon/src/win/platform.rs:99-105`, `:583`/`:593`). |
| P4v7-N2 – minimierte Store-Apps verlieren ihr Programm | Niedrig | **behoben** (mit Rest, siehe P4v8-N1) | `crates/bar/src/platform/tasks.rs:182-199`: gefundenes Programm eines Rahmens wird in `hosted` gemerkt (`:191`), ohne `CoreWindow` übernommen (`:196`); aufgeräumt wird je Aufzählung auf die gelisteten Fenster (`:211`). Verhalten für Nicht-Rahmen und unbekannte Prozesse unverändert gegenüber Versuch 7. |
| P4v7-N3 – verschobene Fenster wechseln die Leiste verspätet | Niedrig | **behoben** | `crates/bar/src/platform/tasks.rs:111-112`: Hook für `EVENT_SYSTEM_MOVESIZEEND`; der Callback lässt das Ereignis für Top-Level-Fenster durch (`:237-262`). Verschieben per Tastatur (Win+Umschalt+Pfeil) löst dieses Ereignis nicht aus und wird weiter erst beim nächsten Ereignis (meist Fokus) erfasst; kein Befund. |

V3-N6 (Migration) und `--stats` unter Windows unverändert offen.

## Prüfungen
- `cargo +1.97.0 fmt --all -- --check`: sauber.
- `cargo +1.97.0 clippy -p tessera-bar --all-targets -- -D warnings`: sauber.
- `cargo +1.97.0 test -p tessera-bar`: 157 + 2 + 12 + 2 + 7 bestanden, 0 fehlgeschlagen.
- `x86_64-pc-windows-gnu` ist nicht installiert, nicht geprüft.

## Neue Befunde
### Kritisch / Hoch / Mittel
Keine.

### Niedrig
- **P4v8-N1 – Gemerktes Programm geht bei gecloakten Rahmen verloren**
  (`crates/bar/src/platform/tasks.rs:211`, `:289`; Doku `docs/bar.md:505`). `hosted` behält nur
  Fenster, die in der aktuellen Liste stehen. Ein unverwalteter Rahmen, der vorübergehend
  gecloakt ist (z. B. auf einem anderen virtuellen Desktop), fällt aus der Liste, sein Eintrag
  wird gelöscht; ist die App beim Zurückkehren minimiert, fehlt das `CoreWindow` und sie bekommt
  wieder einen eigenen Knopf mit Ersatz-Glyph. Ebenso beim Start der Leiste mit bereits
  minimierter App (war in Versuch 7 schon genannt). Die Doku („also while they are minimized“)
  sagt das nicht. Vorschlag: Einträge nur entfernen, wenn `IsWindow` falsch ist, und die Doku um
  den Startfall ergänzen.

## Begründung der Note
Der mittlere Befund ist sauber und im Stil des Daemons behoben, die beiden niedrigen ebenfalls.
Übrig bleibt ein seltener Randfall der Store-App-Zuordnung. Rechnerisch **8.915 ≈ 8.9**.
**BESTANDEN.**

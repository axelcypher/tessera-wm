# Review Phase 2 – Konfiguration, IPC, Common, CLI (Versuch 7, Nachprüfung: P2v6-N1)
**Note: 9.0 / 10** — BESTANDEN (Schwelle 8.5)

## Zusammenfassung
Kurze Nachprüfung des Phase-2-Teils von `6120011` („start message without a run of spaces“), Stand
`28e2418`. Kriterien und Gewichte sind die von Versuch 6. Am Produktcode habe ich nichts geändert.

- **P2v6-N1 ist behoben.** Die Meldung eines gescheiterten `tesserac start` im IPC-Namespace baut
  jetzt `start_failed_in_namespace` (`crates/cli/src/main.rs:651-656`). Das String-Literal ist mit
  `\` fortgesetzt; die Fortsetzung entfernt die führenden Leerzeichen der nächsten Zeile, der Text
  lautet „… may be running already (only one runs per user), see the log …“.
- **Der Test prüft jetzt den Text statt der Quelle:**
  `the_start_message_in_a_namespace_has_no_run_of_spaces` (`main.rs:1281-1289`) prüft, dass kein
  doppeltes Leerzeichen vorkommt und dass der Hinweis enthalten ist. Der Reviewer-Test aus Versuch
  6, der die Quelle las, ist damit überflüssig.
- Ohne Namespace ist die Meldung unverändert (`main.rs:645`).

Keine neuen Befunde. Rechnerisch **9.005 ≈ 9.0**.

## Bewertung nach Kriterien
| Kriterium | Gewicht | Teilnote | Begründung |
|---|---|---|---|
| Korrektheit & Robustheit | 35 % | 9.0 | Der Text stimmt; Verhalten sonst unverändert. Unverändert offen wie in Versuch 6: V4-N2 (fail-open) und die nicht integrationsgetesteten Windows-Pfade der Policy. |
| Feature-Vollständigkeit | 20 % | 9.1 | Unverändert. |
| Testqualität & Abdeckung | 15 % | 9.1 | Die Lücke aus Versuch 6 („Text des gescheiterten `start` ungetestet“) ist geschlossen; der Test prüft die erzeugte Meldung. |
| Performance / geringe Last | 10 % | 8.6 | Unverändert. |
| Codequalität | 10 % | 9.0 | Die Meldung ist eine kleine, reine Funktion mit Doc-Kommentar. Clippy und Formatierung sind sauber. |
| Dokumentation | 10 % | 9.1 | Unverändert (`docs/ipc.md:53-60` beschreibt den Fall). |

Rechnung: 0.35·9.0 + 0.20·9.1 + 0.15·9.1 + 0.10·8.6 + 0.10·9.0 + 0.10·9.1
= 3.150 + 1.820 + 1.365 + 0.860 + 0.900 + 0.910 = **9.005 ≈ 9.0**

## Status der Befunde aus Versuch 6
| ID | Status | Beleg |
|---|---|---|
| P2v6-N1 (Niedrig) | **behoben** | `crates/cli/src/main.rs:643`, `:651-656`; Test `:1281-1289`. |
| V4-N2 (fail-open, HKLM-Vertrauensanker) | **unverändert offen** | nicht Gegenstand. |

## Ausgeführte Prüfungen
- `git show 6120011 -- crates/cli/src/main.rs` gelesen.
- `cargo +1.97.0 clippy -p tessera-cli -p tessera-config --all-targets --locked -- -D warnings` sauber; `cargo fmt --all -- --check` sauber.
- `cargo +1.97.0 test -p tessera-cli`: Unit-Tests 25, `cli.rs` 19, `review_p2v2` 5, `review_p2v3` 4, alle grün (die CLI-Tests laufen im eigenen IPC-Namespace).

## Gefundene Probleme
Keine neuen Befunde (Kritisch, Hoch, Mittel, Niedrig: keine).

## Begründung der Note
Der kosmetische Befund ist an der Ursache behoben, und ein Test prüft jetzt den erzeugten Text.
Sonst ist nichts geändert.

Rechnerisch **9.005 ≈ 9.0**. **BESTANDEN.**

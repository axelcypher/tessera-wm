# Review Phase 17 – Stream-Deck-Plugin (Nachprüfung: P17v3-H1, N1 bis N5, Versuch 4)
**Note: 8.90 / 10** — BESTANDEN (Schwelle 8.5)

Reviewer: unabhängiger Review-Agent (Reasoning high). Geprüft wird der Stand `8f655f4` auf
`claude/project-thread-y9hykk`. Bewertet werden `git diff 8ef0c3c 8f655f4` (19 Dateien, davon
die Behebung in `crates/streamdeck` und die Doku) und der Gesamtstand der Crate
`crates/streamdeck` danach. Basis des ganzen Nachtrags ist `origin/dev` = `2d37690`.

## Zusammenfassung
Die Behebung von P17v3-H1 ist sauber und vollständig. Das Plugin fragt eine Kachel nur noch ab,
wenn sie auf diesem Rechner bestätigt ist. Nur dann schickt es Zugangsdaten an ihre Adresse.
Die Bestätigungen liegen in den globalen Einstellungen des Plugins (`known.rs`, `KnownTiles`).
Die Identität einer Kachel (`identity`, `known.rs:191-212`) ist gut gewählt. Sie umfasst alles,
wovon Ziel und Zugang einer Anfrage abhängen:
- Art und Adresse;
- die Zugangsdatenfelder, die die Art liest;
- bei Kubernetes den Namen, weil er den Standardeintrag benennt.

Darstellung, Spalte, Link und Erweitert zählen nicht. Weil `identity` auf dem Ergebnis von
`setup::tile` aufbaut, führt dieselbe Identität immer zu derselben Anfrage. Felder, die die Art
nicht liest, kommen weder in die Identität noch in die Anfrage. Ich habe die Bestätigung mit
eigenen Tests anzugreifen versucht, ohne Erfolg:
- dieselbe Adresse mit anderer Art, anderem Token (`env:`, `credman:git:…`), Basic-Zugang, Pfad
  oder `http://`;
- Leerzeichen und Felder, die die Art nicht liest;
- eine großgeschriebene Art;
- ein anderer Kubernetes-Name, ein fehlender Name, ein Name über 40 Zeichen;
- von Hand geänderte globale Einstellungen.

Der Ablauf vor dem Eintreffen der globalen Einstellungen fragt nichts ab und führt Bestätigungen
beim Laden zusammen.

Die Bedienung bleibt im Normalfall einfach. Bei einer neuen Taste bestätigt die Seite
automatisch, sobald die Adresse dort eingetragen ist; ein zusätzlicher Klick ist nicht nötig.
Bei einer Taste aus einem fremden Profil nennt die Seite den Host und bietet „Bestätigen“. Name,
Token oder Art zu ändern bestätigt dort nichts. Auch N1 bis N5 und die beiden Kleinigkeiten der
Codequalität sind behoben. Die Tests des Reviewers sind umgedreht übernommen. fmt, clippy (Linux
und Windows) und alle Tests sind grün.

Drei neue Befunde, alle niedrig:
- Ein Rest an der Einstellungsseite: Einstellungen, die von außen kommen (`didReceiveSettings`),
  bestätigt die nächste Änderung mit, sobald auf der Seite einmal die Adresse eingetragen wurde
  (P17v4-N1).
- Die deutsche Taste kürzt gerade das Wort, das sagt, was zu tun ist: „Einstellungen be…“
  (P17v4-N2).
- Vor dem Bestätigen nennt die Seite nur den Host, nicht welche Zugangsdaten dorthin gingen
  (P17v4-N3).

## Bewertung

| Kriterium | Gewicht | Note | Begründung |
|---|---:|---:|---|
| Korrektheit & Robustheit | 35 % | 8.9 | H1 ist im Kern behoben. Abgefragt wird nur, wenn `confirmed` gilt (`plugin.rs:99-107`), und das setzt geladene Bestätigungen voraus (`:169`, `:267`). Die Identität ist vollständig und auf das Nötige beschränkt; meine Umgehungsversuche (sechs Tests, siehe unten) scheitern alle. Geladene globale Einstellungen werden über `identity` neu berechnet. So können Werte oder ungelesene Felder eine Kachel weder erweitern noch einen Klartext einschleusen. N1 (`fresh`) und N2 (`note_visible` in `tick` und beim Laden) sind korrekt umgesetzt. Abzug für P17v4-N1: Die Seite hält `addressTyped` auch für Einstellungen, die von außen kommen. Kleiner Rest: Bestätigungen von der Seite vor dem Laden gelten als „neu“ und landen in `fresh`; ohne praktische Folge, siehe Hinweise. |
| Feature-Vollständigkeit | 20 % | 8.8 | Bestätigung je Rechner mit automatischer Bestätigung beim Einrichten. Knopf mit genanntem Host für fremde Tasten. Zustand auf Taste und Seite in Deutsch und Englisch. Nur bestätigte Kacheln in der App-Liste. Tesseras Hinweise vollständig wie in `validate.rs:1497-1543` (Link, `http://`, Benutzer/Passwort, Kubernetes-Name, warn_at > critical_at), Felder gelb markiert. Ausgeblendete Felder werden leer gespeichert. Abzüge: Die deutsche Taste zeigt „in den / Einstellungen be…“ (P17v4-N2), und vor dem Bestätigen fehlt, welche Zugangsdaten gesendet würden (P17v4-N3). |
| Testqualität & Abdeckung | 15 % | 8.7 | Neu: `tests/trust_and_settings.rs` mit neun Tests (H1 über alle drei Wege mit echtem `TileThread` und Recorder, N1, N2, Zusammenführen vor dem Laden, Hinweise), fünf neue node-Fälle der Seite (Bestätigen mit Knopf, automatisch nach der Adresse, nicht nach dem Namen, Hinweise, leere Felder anderer Arten) und Unit-Tests in `known.rs` und `setup.rs`. Der Lauf über den Socket in `run.rs` bestätigt jetzt per Seite. Lücken: Gleiche Adresse mit anderem Zugangsfeld oder anderer Art ist nur indirekt abgedeckt; die Unit-Tests prüfen nur eine andere Adresse und den Kubernetes-Namen. Der Zustand der Seite nach `didReceiveSettings` wird nur für die unmittelbare Prüfung getestet, und das deutsche Tastenbild „bestätigen“ gar nicht. |
| Performance / geringe Last | 10 % | 9.2 | Globale Einstellungen und App-Liste werden nur bei Änderung geschrieben (`Confirmed::Unchanged` schreibt nichts, die App-Liste vergleicht den Inhalt). Das Vermerken der sichtbaren Tasten läuft einmal am Tag. Beim Einrichten entsteht höchstens ein Schreibvorgang je Feldänderung, nicht je Tastendruck (`change`, nicht `input`). |
| Codequalität | 10 % | 9.0 | Klarer Schnitt: `Confirmed` macht die Fälle von `confirm` sichtbar, `identity`/`same_tile` liegen an einer Stelle, die Doc-Kommentare in `plugin.rs:7-29` und `known.rs:1-16` stimmen. Kein `unwrap`/`expect` außerhalb von Tests, der einzige `unsafe`-Block (`main.rs`) hat `// SAFETY:`. `LEVEL_RANGE` (`setup.rs:132`) und `MAX_NAME` (`plugin.rs:470`) sind übernommen. Kleinigkeit: `answer` meldet `confirmed` auch vor dem Laden der Bestätigungen (`plugin.rs:336`). |
| Dokumentation | 10 % | 9.0 | Neuer Abschnitt „Confirming a tile on this computer“ (`docs/streamdeck.md:67-90`), Sicherheit (`:160-162`), Fehlersuche, `SECURITY.md:48-56` mit Begründung, CHANGELOG, HANDOFF (Prüfung am Gerät: Bestätigung nicht im exportierten Profil) und die README der Reviews. Alles stimmt mit dem Code überein; auch die Einschränkung „in this run“ beim Ersetzen von Zwischenständen ist genannt. Keine internen Hostnamen (nur `example.internal` und `attacker.test`), keine Modellnamen. |

**Rechnung:** 0.35·8.9 + 0.20·8.8 + 0.15·8.7 + 0.10·9.2 + 0.10·9.0 + 0.10·9.0
= 3.115 + 1.760 + 1.305 + 0.920 + 0.900 + 0.900 = **8.90**

## Status früherer Befunde

| ID | Status | Beleg |
|---|---|---|
| P17v3-H1 (Hoch) | **behoben** | Abfrage nur bestätigter Kacheln: `crates/streamdeck/src/plugin.rs:99-107` (`Key::query`), `:163-181`, `:264-269`. Vor dem Laden wird nichts abgefragt (`:169`, `:267`). Identität: `known.rs:191-212`. Bestätigen von der Seite: `plugin.rs:271-298`, `:314-321`. App-Liste nur aus bestätigten Kacheln: `known.rs:152-155`, `plugin.rs:300-306`. Seite: `plugin/pi/pi.js:185-187`, `:220-228`, `:300-303`, `:367`. Doku: `docs/streamdeck.md:67-90`, `SECURITY.md:48-56`. Test: `tests/trust_and_settings.rs:117` (umgedreht übernommen), dazu meine sechs Umgehungstests. Rest: P17v4-N1 und N3 (niedrig). |
| P17v3-N1 (Niedrig) | **behoben** | `plugin.rs:271-298` mit `fresh`: Eine neue Bestätigung derselben Taste ersetzt die vorige dieses Laufs, sofern keine andere sichtbare Taste sie zeigt. Test: `tests/trust_and_settings.rs:173`. Wie dokumentiert (`docs/streamdeck.md:87-89`) gilt das nur innerhalb eines Laufs. Wird eine Taste in einem späteren Lauf umgebaut, bleibt die alte Kachel bis zu 30 Tage in der App-Liste (mein Test `a_key_rebuilt_in_a_later_run_leaves_its_old_tile_for_30_days`). Das ist die sichere Seite, weil eine Taste einer anderen Seite sie noch brauchen könnte, und deshalb kein Befund. |
| P17v3-N2 (Niedrig) | **behoben** | `plugin.rs:238-261`: Beim Tageswechsel werden die Kacheln der sichtbaren Tasten vermerkt, danach wird vergessen. Dasselbe beim Laden (`:197`). Test: `tests/trust_and_settings.rs:197` (31 Tage). |
| P17v3-N3 (Niedrig) | **behoben** | Seite: `pi.js:189-218` speichert ausgeblendete Felder leer (Longhorn als `true`). Plugin: `setup.rs:134-144` ignoriert ungelesene Felder. Tests: `setup.rs:278-287`, `tests/pi/pi_page.test.js` („the fields of another kind are stored empty“). |
| P17v3-N4 (Niedrig) | **behoben** | `setup.rs:177-202` (`hints`, `Hint`) deckt alle Warnungen aus `crates/config/src/validate.rs:1497-1543` ab, dazu den ungültigen eigenen Link. Die Seite listet die Hinweise und markiert die Felder (`pi.js:292-299`, `index.html` `.hinted`). Tests: `setup.rs:289-324`, `tests/trust_and_settings.rs:347`, node-Fall „hints are listed and their fields marked“. |
| P17v3-N5 (Niedrig) | **behoben** | `protocol.rs:85-86` beschreibt `{"request": "check", …}` mit `"confirm"`. |
| Codequalität (`LEVEL_RANGE`, `MAX_NAME`) | **behoben** | `setup.rs:132` nutzt `LEVEL_RANGE`, `plugin.rs:470` nutzt `setup::MAX_NAME`. |

## Geprüft
- `docs/reviews/phase-17-attempt-3.md` vollständig gelesen.
- `git diff 8ef0c3c 8f655f4` vollständig gelesen.
- Aus dem Gesamtstand gelesen: `known.rs`, `setup.rs`, `plugin.rs`, `plugin/pi/pi.js`,
  `index.html`, `tests/trust_and_settings.rs` und die neuen Fälle in `tests/pi/pi_page.test.js`.
- Zum Abgleich: `tessera-config` `credentials.rs` (`tile_auth`, `as_read`, `standard_source`,
  `standard_name`), `validate.rs:1460-1550` und `tessera-homelab` `fetch.rs` (`TileQuery::of`).
  Damit habe ich bestätigt, dass außer bei Kubernetes nichts außerhalb der Identität Ziel oder
  Zugang einer Anfrage bestimmt.
- `cargo fmt --all -- --check`: sauber.
- `cargo clippy -p tessera-streamdeck --all-targets --no-deps -- -D warnings`: sauber, auf Linux
  und mit `--target x86_64-pc-windows-gnu`. Vorher habe ich die Crate-Wurzeln per `touch`
  angestoßen. Einzige Ausgabe ist die umgebungsbedingte windres-Warnung.
- `cargo test -p tessera-streamdeck`: alles grün. 44 Unit-Tests, `behaviour` 17,
  `connection_and_pages` 7, `manifest` 3, `pi_page` 1 (node v22), `trust_and_settings` 9.
  `node --check plugin/pi/pi.js` ist in Ordnung.
- Kein Secret-Wert in globalen Einstellungen, App-Liste, Antworten an die Seite oder
  Tastenbildern. Die Antwort nennt Host, Namen, Hinweistexte und Eintragsnamen; Einträge nennt
  sie nur für bestätigte Kacheln.
- Keine internen Hostnamen, keine Modellnamen.
- **Eigene Tests:** `review-tests/phase-17-attempt-4/`
  - `review_p17a4.rs`, sechs Integrationstests. Ausführen:
    `cp review-tests/phase-17-attempt-4/review_p17a4.rs crates/streamdeck/tests/ && cargo test -p tessera-streamdeck --test review_p17a4`,
    danach die Kopie löschen. Ergebnis: 5 grün, `p17v4_bug_the_german_key_text_for_an_unconfirmed_tile_is_cut`
    schlägt absichtlich fehl (N2).
  - `pi_review.test.js` nutzt zur Laufzeit die DOM-Attrappe aus `tests/pi/pi_page.test.js`.
    Ausführen: `node review-tests/phase-17-attempt-4/pi_review.test.js`. Ergebnis: 2 grün,
    `p17v4_bug_settings_from_elsewhere_are_confirmed_by_the_next_change` schlägt absichtlich
    fehl (N1).

  Bestätigt wurden:
  - Gleiche Adresse mit anderer Art (Argo CD, Glances), anderem Token (`env:GITHUB_TOKEN`,
    `credman:git:https://github.com`), Basic-Zugang, anderem Pfad oder `http://` ist nicht
    bestätigt. Es wird nichts abgefragt, und die Seite meldet `confirmed: false`.
  - Leerzeichen in Art, Adresse und Verweisen sowie Felder, die die Art nicht liest (Passwort und
    Benutzer bei Komodo), ergeben dieselbe Kachel *und* dieselbe Anfrage; es geht nichts
    zusätzlich mit. Die Art `Komodo` (großgeschrieben) ist keine Art.
  - Kubernetes: Ein anderer oder ein fehlender Name ist eine andere Kachel. Namen, die sich erst
    nach dem 40. Zeichen unterscheiden, benennen denselben Eintrag und sind dieselbe Kachel.
  - Von Hand geänderte globale Einstellungen: Ein ungelesenes Feld erweitert die Kachel nicht und
    wird beim Speichern entfernt. Eine Kachel mit einem Wert wird verworfen.
  - Auf einer Seite mit fremden Einstellungen bestätigen Änderungen an Name, Token, Link oder Art
    nichts.

## Neue Befunde

### P17v4-N1 (Niedrig) – Die Seite bestätigt Einstellungen von außen mit der nächsten Änderung
`crates/streamdeck/plugin/pi/pi.js:125`, `:220-228`, `:355-359`: Sobald auf der Seite einmal die
Adresse eingetragen wurde, gilt `addressTyped` für den Rest der Seite. Kommen danach Einstellungen
per `didReceiveSettings` (die Seite rechnet damit, `:355`), übernimmt die Seite sie und prüft sie
nur, ohne zu bestätigen. So steht es auch im übernommenen Test („Settings changed elsewhere are
only checked, never confirmed by that“). Die nächste Änderung eines beliebigen Feldes, etwa des
Namens, schickt aber `confirm: true` mit der fremden Adresse. Damit ist die Zusage nur für die
erste Prüfung eingehalten.

Praktisch kommt das kaum vor: Das Plugin ruft nie `setSettings` auf, und die Stream-Deck-App lädt
die Seite nach meinem Verständnis für jede gewählte Taste neu (am Gerät nicht geprüft). Deshalb
nur Niedrig.

Test: `review-tests/phase-17-attempt-4/pi_review.test.js`
(`p17v4_bug_settings_from_elsewhere_are_confirmed_by_the_next_change`).

Vorschlag: `addressTyped` bei `didReceiveSettings` zurücksetzen, wenn sich Art, Adresse oder ein
Zugangsdatenfeld gegenüber den Einstellungen der Seite ändert.

### P17v4-N2 (Niedrig) – Die deutsche Taste kürzt „bestätigen“
`crates/streamdeck/src/plugin.rs:526` (`confirm: "in den Einstellungen bestätigen"`) mit
`crates/streamdeck/src/key.rs:135` (höchstens zwei Zeilen, dann `…`): Die Taste einer
unbestätigten Kachel zeigt auf Deutsch „Gatus“ / „in den“ / „Einstellungen be…“. Gerade das Wort,
das sagt, was zu tun ist, fehlt. Die englische Taste („confirm in the“ / „settings“) passt. Der
Zustand ist der wichtigste neue Hinweis auf der Taste; dass „Einstellungen be…“ ohne die Doku
verständlich ist, bezweifle ich.

Test: `review-tests/phase-17-attempt-4/review_p17a4.rs`
(`p17v4_bug_the_german_key_text_for_an_unconfirmed_tile_is_cut`).

Vorschlag: einen kürzeren Text wie „bestätigen“ oder „Einstellungen: bestätigen“, oder „in den
Einstellungen“ wie bei `set_up` und „bestätigen“ als Titelzeile. Einen Test ergänzen, der das
deutsche Bild prüft.

### P17v4-N3 (Niedrig) – Vor dem Bestätigen fehlt, welche Zugangsdaten gesendet würden
`crates/streamdeck/plugin/pi/pi.js:40`, `:78` und `:312` sowie `crates/streamdeck/src/plugin.rs:337-344`:
Die Seite schreibt „Erst nach der Bestätigung … schickt die Zugangsdaten an {host}“. Die Liste
der Einträge leert das Plugin aber für unbestätigte Kacheln, und die Seite blendet sie aus. Wer
eine Taste aus einem fremden Profil prüft, sieht deshalb den Host und die Verweise in den Feldern,
aber nicht, dass ein leeres Feld etwa den Standardeintrag `apps/server/argocd/api-tessera/TOKEN`
mitschickt. Gerade diese Entscheidung soll der Knopf absichern. Die App-Liste darf diese Einträge
weiter erst nach der Bestätigung führen; die Anzeige auf der Seite ist davon unabhängig.

Beleg: `pi_review.test.js` („the note before the confirmation names the host only“).

Vorschlag: In der Antwort für unbestätigte Kacheln die Namen der gesendeten Einträge und Verweise
mitliefern (etwa `"sends": [...]`, nur Namen) und im Bestätigungskasten nennen.

## Hinweise (kein Abzug)
- Bestätigungen von der Seite vor dem Laden der globalen Einstellungen gelten immer als
  `Confirmed::New` und landen in `fresh`, auch wenn die Kachel schon gespeichert ist. Bestätigt
  dieselbe Seite nach dem Laden eine andere Kachel, wird die gespeicherte vergessen, sofern keine
  sichtbare Taste sie zeigt. Das braucht eine Bestätigung in den ersten Millisekunden nach dem
  Start und hat keine praktische Folge. Ebenso meldet `answer` vor dem Laden `confirmed` nach dem
  unvollständigen Stand (`plugin.rs:336`).
- Ein Hinweis zu *Warnung ab* markiert das Feld gelb im eingeklappten Bereich „Erweitert“. Der
  Hinweistext steht sichtbar unter den Feldern, das genügt.
- Am Gerät prüfen (steht in der Prüfliste von `HANDOFF.md`): Die globalen Einstellungen des
  Plugins dürfen nicht im exportierten `.streamDeckProfile` liegen. Davon hängt die ganze
  Schutzwirkung ab.
- Die Hinweise aus Versuch 2 und 3 gelten weiter: Data-URL-Dekodierung, Schriftbreiten von Segoe
  UI, Installation per Doppelklick, und `pi_page.rs` besteht ohne node stillschweigend.

## Was für 8.5 fehlt
Keine Punkte offen, die das Bestehen verhindern. Offen sind die niedrigen Befunde:
- P17v4-N1: `addressTyped` bei `didReceiveSettings` mit anderer Kachel zurücksetzen;
- P17v4-N2: den deutschen Tastentext für unbestätigte Kacheln kürzen und testen;
- P17v4-N3: vor dem Bestätigen nennen, welche Einträge und Verweise gesendet würden.

Die Tests unter `review-tests/phase-17-attempt-4/` sollten beim Beheben umgedreht in die
regulären Suites übernommen werden.

# Phase 9 – Wallpaper-Widgets (Nachtrag: Zugangsdaten aus Standardpfaden), Versuch 19
**Note: 9.3 / 10** — BESTANDEN (Schwelle 8.5) · Schulnote 1,3

- **Phase:** 9 (Nachtrag Homelab-Statuskacheln: „Zugangsdaten aus Standardpfaden“), Versuch 19
  (Nachprüfung der Befunde P9v18-N1 bis N5)
- **Geprüfter Commit:** `d534e8a` („fix: Befunde P9v18-N1 bis N5 (Zugangsdaten aus
  Standardpfaden)“), geprüft als `git diff a7facba d534e8a` in einem eigenen Worktree (detached).
  Das Feature selbst (`4fe0f3f`) nur dort, wo der Diff es berührt.
- **Reviewer:** Claude-Review-Agent, Reasoning high
- **Maßstab:** Spezifikation „Zugangsdaten der Latinum-Apps“, Abschnitte „Namensregel“,
  „Verweise“, „App-Liste“, „Einstellungsbereich“ und „Standardpfade › Tessera“. Kriterien und
  Gewichte wie in Versuch 18.
- **Eigene Tests:** `review-tests/tessera-phase-9-attempt-19/` (drei Dateien, 9 Tests).
  Produktcode nicht geändert.

## Zusammenfassung

`d534e8a` behebt alle fünf niedrigen Befunde aus Versuch 18. Die Review-Tests aus Versuch 18 sind
als `crates/homelab/src/review_p9a18.rs` übernommen, der Test zu N1 prüft jetzt das Soll.

- **N1:** `TileAuth::may_skip` fragt zusätzlich `half_written` ab: Basic mit geschriebenem
  `username` (Klartext) oder geschriebenem `password`. Dann ist der Standard der anderen Hälfte
  Pflicht. Fehlt er, nennt die Kachel ihn und sendet nichts. Nur wenn beide Felder leer sind,
  fragt sie weiter ohne Anmeldung. Die Konfigurationsprüfung nutzt dieselbe Funktion. Deshalb
  warnt sie jetzt auch bei `http://`, wenn eine Hälfte geschrieben ist.
- **N2:** Der Manager merkt sich, was er übergeben hat (`sent`), und getrennt davon, was der
  Schreiber zuletzt erfolgreich geschrieben hat (`written`, geteilt). Er überspringt nur, wenn
  beides gleich dem neuen Inhalt ist. Nach einem Fehlschlag versucht der Schreiber es einmal nach
  `RETRY_LATER` (5 s), außer es kommt vorher eine neuere Liste. Danach wartet er auf die nächste
  Veröffentlichung, die denselben Inhalt erneut übergibt. Es gibt keine Schleife.
- **N3:** Eine Regel `tessera_homelab::credential_value`/`credential_state` (leer, nur Leerraum,
  Zeilenenden oder NUL gelten als fehlend, kein Text gilt als unlesbar). Sie gilt für
  `read_credential` der Kacheln und für `credential_exists` der Einstellungen. Ein Wert, der kein
  Text ist, wird auf der Seite „Unknown“ mit Begründung.
- **N4:** Die ungenutzte deutsche Fassung ist entfernt. `missing_entry_text(&VaultSource)` liefert
  nur den englischen Text. Die Begründung steht in `docs/wallpapers.md`: Status, Log und
  Einstellungen sind englisch, die Kachel zeigt die Kurzform in ihrer Sprache.
- **N5:** Das maskierte Feld bekommt jedes Frame einen `Undoer` mit `max_undos: 0`. Beim
  Speichern oder Abbrechen wird der `TextEditState` entfernt. Die Doku von `SecretValue` und
  `settings.md` sagt jetzt „best effort“.

Neu ist ein niedriger Befund. Er stammt schon aus `4fe0f3f` und liegt im Dialog, den dieser Diff
ändert: Enter speichert im Dialog „Store value“ nicht (P9v19-N1).

## Bewertung nach Kriterien

| Kriterium | Gewicht | Teilnote | Begründung |
|---|---|---|---|
| Korrektheit & Robustheit (mit Sicherheit) | 35 % | 9.2 | **Positiv:** N1 ist richtig eingegrenzt. `half_written` wirkt nur bei Basic. Bearer und Komodo (ohnehin Pflicht) bleiben gleich. Ein `username` aus Leerraum zählt als leer. Ein fehlender geschriebener `vault:`-Verweis nennt seinen eigenen Eintrag (meine Tests). Die N2-Logik habe ich auf Wettläufe geprüft: (a) A geschrieben, B übergeben und noch nicht geschrieben, dann wieder A. `written == A`, aber `sent == B`, also wird A übergeben. Die Datei endet mit A. (b) Derselbe Inhalt während des Schreibens übergeben: Er wird doppelt übergeben, der Schreiber findet die Datei unverändert. Das ist harmlos. (c) Fehlschlag und neuere Liste in der Pause: Die neuere wird sofort geschrieben. (d) Fehlschlag, später Versuch scheitert auch, dann ist der Weg wieder frei: kein weiterer Versuch ohne Veröffentlichung. Alles mit Tests belegt. `Disconnected` in der Pause beendet den Thread. Ein vergiftetes Mutex wird mit `PoisonError::into_inner` behandelt, ohne Panik. N3: Die Seite und die Kachel nutzen dieselbe Funktion, eine Abweichung ist nicht möglich. Der dekodierte Text wird bei „leer“ und bei `credential_state` überschrieben. Der Blob in `credential_exists` wird mit `write_volatile` genullt. Der `unsafe`-Block hat einen angepassten `// SAFETY:`-Kommentar. Kein `unwrap`/`expect` außerhalb von Tests. **Abzug:** Enter im Dialog speichert nicht, nur der Knopf „Store“ (P9v19-N1). Das ist Bedienung, keine Sicherheitsfrage: Es wird nie etwas Falsches geschrieben. |
| Feature-Vollständigkeit | 20 % | 9.3 | Alle Punkte der Spezifikation bleiben erfüllt. „Vorhanden“/„Fehlt“ entsprechen jetzt genau dem, was die Kachel sendet. Den Text bei fehlendem Eintrag gibt die Spezifikation nur als Beispiel („z. B.“). Die Entscheidung für nur Englisch ist begründet und dokumentiert. Die Kachel nennt den Eintrag verständlich in ihrer Sprache. Der zusätzliche Zustand „Unknown“ (Wert ist kein Text) ist eine sinnvolle Ergänzung. |
| Testqualität & Abdeckung | 15 % | 9.3 | Jeder Befund hat Tests: `credentials/tests.rs` (`may_skip` je Hälfte), `review_p9a18.rs` (N1 mit Anfrage, beide Richtungen, `http://`-Warnung), `fetch.rs` (sieben leere Blobs, `NotText`), Einstellungen (leere Einträge als *Missing*, `Unknown` bei Nicht-Text), Daemon (Wiederholung bei der nächsten Veröffentlichung, späterer Versuch, letzte Konfiguration gewinnt, nichts in der Warteschlange) und UI (Undo-Zähler 0, Ctrl+Z wirkungslos, Zustand nach Escape entfernt). **Kleine Schwächen:** Die Daemon-Tests hängen von Zeiten ab (Schlafen von 600–700 ms gegen 250 ms zwischen den Versuchen). In `a_failed_write_is_tried_again_at_the_next_publication` ist `written == None` vor dem ersten Erfolg trivial wahr. Den Weg mit Enter prüft niemand, sonst wäre P9v19-N1 aufgefallen. Die Windows-Pfade (`credential_exists` mit leerem Blob) sind auf Linux weiterhin nicht ausführbar. |
| Performance / geringe Last | 10 % | 9.3 | Der Schreiber wartet blockierend, auch in der Pause (`recv_timeout`). Es gibt keine Abfrage im Takt und höchstens einen zusätzlichen Versuch. Die Mutex-Abschnitte sind kurz. `without_undo` legt je Frame einen leeren `Undoer` an, und das nur, solange der Dialog offen ist. Das kostet nichts Messbares. |
| Codequalität | 10 % | 9.3 | Die gemeinsame Regel liegt an einer Stelle (`credential_value`). `win.rs` und die Einstellungen ordnen nur zu. `half_written` ist klein, `const` und dokumentiert. `missing_entry_text` nimmt jetzt die `VaultSource` statt loser Zeichenketten. Toter Code (`missing_text`) ist weg. Die Schreiber-Schleife ist knapp und lesbar. Die Gründe für die Doppelprüfung (`sent` und `written`) stehen im Code. Die Kosten: `CredentialList::new` ist nicht mehr `const`, ohne Folgen. |
| Dokumentation | 10 % | 9.3 | Nachgezogen sind `wallpapers.md` (Halbes Basic, leere Einträge, nur Englisch, Wiederholung), `settings.md` (*Missing* bei leerem Wert, kein Undo, „best effort“), `daemon.md`, `CHANGELOG.md` und `docs/reviews/README.md` („behoben, noch nicht nachgeprüft“). Die Rustdoc-Kommentare beschreiben das neue Verhalten genau. Klein: Dass Enter speichern soll, sagt die Doku nicht. Der Code beabsichtigt es aber (P9v19-N1). |

**Rechnung:**
0.35 × 9.2 + 0.20 × 9.3 + 0.15 × 9.3 + 0.10 × 9.3 + 0.10 × 9.3 + 0.10 × 9.3
= 3.220 + 1.860 + 1.395 + 0.930 + 0.930 + 0.930 = **9.265 ≈ 9.3** (kaufmännisch gerundet)

**Schulnote: 1,3 (sehr gut).** Alle Befunde aus Versuch 18 sind sauber und mit Tests behoben. Die
neue Wiederholung beim Schreiben ist frei von den naheliegenden Wettläufen. Kacheln und
Einstellungen haben jetzt dieselbe Regel für leere Einträge. Offen bleibt nur eine
Bedienungsschwäche im Dialog (Enter).

## Status früherer Befunde

| ID | Status | Beleg |
|---|---|---|
| P9v18-N1 (Niedrig) | **behoben** | `crates/config/src/credentials.rs:261-271` (`may_skip` mit `half_written`), `crates/homelab/src/fetch.rs:404-415`. Die Tests `review_p9a18::a_written_password_needs_the_standard_user` und `credentials::tests::tiles_read_their_standard_entries` sind grün. Meine Tests ergänzen: Ein fehlender geschriebener `vault:`-Verweis nennt sich selbst, ein Benutzer aus Leerraum zählt als leer, beide geschrieben heißt kein Standard, ein Token ersetzt beide Hälften. |
| P9v18-N2 (Niedrig) | **behoben** | `crates/daemon/src/credential_list.rs:81-161`. `written` wird erst nach dem Ergebnis gesetzt (bei Fehler `None`). Es gibt einen späteren Versuch nach 5 s und die Wiederholung bei der nächsten Veröffentlichung. Meine Tests prüfen: keine Schleife, eine neuere Liste in der Pause gewinnt, derselbe Inhalt während des Schreibens ist harmlos. |
| P9v18-N3 (Niedrig) | **behoben** | `crates/homelab/src/fetch.rs:245-280` (`credential_value`/`credential_state`), `crates/homelab/src/win.rs:301-312`, `crates/settings/src/credentials.rs:105-119`, `crates/settings/src/platform/windows.rs:32-58`. Mein Test vergleicht beide Funktionen über elf Blobs, darunter NBSP, NUL-Paare und ungerade Längen ohne UTF-8. |
| P9v18-N4 (Niedrig) | **behoben** (entfernt) | `crates/config/src/credentials.rs:346-359`, `TileError::missing_text` gelöscht. Die Begründung steht in `docs/wallpapers.md` (Abschnitt Standardpfade). Mein Test prüft den Text gegen das Feld `detail` einer Komodo-Kachel. |
| P9v18-N5 (Niedrig) | **behoben** | `crates/settings/src/ui/credentials_page.rs:116-131` (`without_undo`), `:173-176` (Zustand entfernt), Doku `crates/settings/src/credentials.rs:39-44`. Mein Test prüft: kein Verlauf über mehrere Eingaben und einen Rückschritt, ein zweiter Dialog beginnt leer. Hinweis: Der Weg „Store“ entfernt den Zustand im Code ebenso (`store \|\| close`). Per Enter ist er wegen P9v19-N1 nicht erreichbar, per Klick habe ich ihn nicht simuliert. |
| P9v17-N1, P9v17-N2 (Niedrig) | nicht betroffen, offen | `crates/homelab/src/layout.rs` ist unverändert. |
| P9v12-N1 (Niedrig) | nicht betroffen | `crates/lyrics` ist unverändert. |

## Geprüft

- `cargo fmt --all -- --check`: sauber.
- `cargo clippy --workspace --all-targets -- -D warnings`: sauber.
- `cargo clippy --workspace --all-targets --target x86_64-pc-windows-gnu -- -D warnings`: sauber
  (darunter `tessera-homelab` mit `win.rs` und `tessera-settings` mit `platform/windows.rs`).
- `cargo test -p tessera-config -p tessera-homelab -p tessera-daemon -p tessera-settings`: alle
  grün. Unit-Tests: `tessera-config` 321, `tessera-homelab` 44 (davon 12 übernommene
  Review-Tests), `tessera-daemon` 299 (2 ignoriert, wie vorher), `tessera-settings` 476
  (1 ignoriert, wie vorher). Dazu kommen die Integrationstests. Der Diff fügt kein `#[ignore]`
  hinzu.
- **Von Hand nachvollzogen:**
  - Rückgabe und Löschen des `Undoer` von egui bei `max_undos: 0`: `add_undo` legt ab und
    entfernt sofort wieder, `flux` bleibt `None`.
  - `IdTypeMap::remove::<TextEditState>` entfernt auch den persistierten Eintrag.
  - `decode_credential` + `trim` bei NUL-Resten.
  - Die Abfolge in `run` bei `Timeout` und `Disconnected`.
- **Eigene Tests** (`review-tests/tessera-phase-9-attempt-19/`). Vorübergehend eingehängt, danach
  wieder entfernt, der Worktree ist sauber. **9 grün**, `cargo fmt --check` und Clippy
  (`--lib --tests -D warnings`) sauber.
  - `homelab_review_p9a19.rs` → `crates/homelab/src/review_p9a19.rs` mit
    `#[cfg(test)] mod review_p9a19;` in `lib.rs`:
    - N1-Randfälle
    - Beobachtung „eine Standard-Hälfte vorhanden“
    - N3-Regel über elf Blobs
    - N4-Text
  - `daemon_review_p9a19.rs` → `crates/daemon/src/review_p9a19.rs` mit
    `#[cfg(test)] #[path = "review_p9a19.rs"] mod review_p9a19;` in `credential_list.rs`:
    - keine Schleife
    - eine neuere Liste in der Pause
    - derselbe Inhalt während des Schreibens
  - `settings_review_p9a19_ui.rs` → `crates/settings/src/ui/review_p9a19_ui.rs` mit
    `#[cfg(test)] #[path = "review_p9a19_ui.rs"] mod review_p9a19_ui;` in
    `credentials_page.rs`:
    - kein Verlauf beim Tippen
    - zweiter Dialog beginnt leer
    - `finding_enter_does_not_store`: belegt P9v19-N1 und prüft das heutige Verhalten. Er ist bei
      der Behebung umzudrehen.

## Neue Befunde

| ID | Schweregrad | Datei:Zeile | Befund |
|---|---|---|---|
| P9v19-N1 | Niedrig | `crates/settings/src/ui/credentials_page.rs:151-152`, `crates/settings/src/ui/credentials_page.rs:159` | Enter speichert im Dialog „Store value“ nicht, obwohl der Code es vorsieht (`entered && ready`). Das einzeilige `TextEdit` gibt bei Enter den Fokus ab. Gleich danach sieht der Dialog `focused().is_none()` und holt den Fokus mit `request_focus` zurück. Erst dann prüft er `field.lost_focus()`, und das ist zu diesem Zeitpunkt `false`. Folge: Enter tut nichts, nur der Knopf „Store“ speichert. Es wird nie etwas Falsches geschrieben. Der Fehler stammt schon aus `4fe0f3f`. Beleg: mein Test `finding_enter_does_not_store` (Fokus nach Enter wieder auf dem Feld, keine `Action::StoreCredential`). Vorschlag: `entered` vor dem erneuten Anfordern des Fokus bestimmen, oder den Fokus nur im ersten Frame anfordern, oder Enter über `ui.input` prüfen, solange das Feld den Fokus hatte (`field.has_focus() \|\| field.lost_focus()`). Dazu ein Test, der mit Enter speichert und prüft, dass der Zustand entfernt wird. |

**Hinweis ohne Abzug:** backup-ui/crontab-ui mit zwei leeren Feldern, bei denen nur einer der
beiden Standard-Einträge vorhanden ist: Die Kachel fragt ohne Anmeldung und nennt den fehlenden
Eintrag nicht (`crates/config/src/credentials.rs:261-263`, `crates/homelab/src/fetch.rs:410-412`).
Das entspricht der Spezifikation (optionale Standards) und der Doku („while both fields are
empty“). Die Einstellungsseite zeigt den fehlenden Eintrag als *Missing*. Belegt in
`observation_one_standard_half_present`.

## Was für 8.5 fehlt

Keine Punkte offen. Empfohlen, für 8.5 nicht nötig: P9v19-N1 (Enter speichert nicht).

## Nicht ausgeführt

- **Windows-Laufzeit:**
  - `CredReadW` mit leerem oder Nicht-Text-Blob in `credential_exists`
  - Umbenennen auf NTFS, während Castellan die Datei hält (späterer Versuch nach 5 s)
  - Darstellung des Dialogs unter Windows

  Nur für `x86_64-pc-windows-gnu` gebaut und mit Clippy geprüft.
- **Echter Tresor, Vault und Castellan:** nicht berührt, nach Vorgabe. Alle Tests nutzen Fakes
  und temporäre Ordner.
- **Klick auf „Store“** im Dialog nicht simuliert. Die Entfernung des Feldzustands auf diesem Weg
  ist nur im Code nachvollzogen.

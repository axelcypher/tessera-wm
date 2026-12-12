# Review Phase 14 – Automatische Updates (Versuch 4, Nachtrag: privates Repository mit Token)
**Note: 8.9 / 10** — BESTANDEN (Schwelle 8.5)

## Zusammenfassung
Nachtrags-Prüfung von `e287e0f` (`git diff c935706..e287e0f`, ein Commit) im Worktree
`/home/user/tessera-review`. Der Nachtrag macht Updates gegen das private Repository
`axelcypher/tessera-wm` möglich: Der Daemon liest bei jeder Prüfung und jedem Download das
Passwort des generischen Eintrags `latinum/github/releases` aus der Anmeldeinformationsverwaltung,
schickt es als `Authorization: Bearer …` an `api.github.com` und lädt Installer und
`SHA256SUMS.txt` über die Asset-API (`Accept: application/octet-stream`). Den Redirect folgt das
Updater-Modul selbst, nur zu GitHubs Speicher-Hosts und ohne Token.

Der Weg des Tokens ist in zwei Schichten abgesichert: `request_headers` verweigert ein Token für
jeden Host außer `api.github.com` und für Anfragen, die Redirects folgen dürften
(`community.rs:153-158`). Außerdem schaltet WinHTTP Redirects für jede Anfrage mit Token oder
`no_redirects` ab (`win/http.rs:180-186`, `WINHTTP_OPTION_DISABLE_FEATURE` mit
`WINHTTP_DISABLE_REDIRECTS` am Request-Handle, also das dokumentierte Vorgehen). Das Token
erscheint weder im `Debug` noch in `update.json`, im IPC-Status (nur `token: bool`) oder in Logs
(geloggt wird nur der Name des Eintrags). Werte mit Steuerzeichen werden als Header abgelehnt,
und das Token selbst lässt nur sichtbare ASCII-Zeichen zu.

Die Asset-Nummern sind nicht an den Tag gebunden. Gebunden werden sie über die Prüfsummendatei:
Sie muss eine Zeile für genau `Tessera-<version>-windows-x64.msi` haben, und die Version muss
neuer sein als die laufende. Meine Tests bestätigen, dass ein in `update.json` vertauschter
Installer oder eine vertauschte Prüfsummendatei eines älteren Releases nicht installiert wird.
GitHubs Doku verlangt, dass Clients sowohl 200 als auch 302 behandeln; beides funktioniert
(200 mit eigenem Test bestätigt). Alter Zustand ohne API-Adressen wird verworfen, zusammen mit
dem ETag, getestet.

Abzüge gibt es nur für Kleinigkeiten: Fehlermeldungen bei abgelehntem Asset-Download (P14v4-N1),
ein nicht verfolgter 301 nach Umbenennung (P14v4-N2) und der Token als Kommandozeilenargument
in der empfohlenen `cmdkey`-Zeile (P14v4-N3). Die neuen Windows-Teile (`credential_token`,
Redirect-Abschaltung, `Location`) sind ohne Test (P14-N4 bleibt teilweise offen). Ein echter
Lauf gegen GitHub war in diesem Container nicht möglich, weil der Proxy die GitHub-API sperrt.

## Bewertung nach Kriterien
| Kriterium | Gewicht | Teilnote | Begründung |
|---|---|---|---|
| Korrektheit & Robustheit | 35 % | 9.0 | Ablauf stimmig: Liste mit Token und ohne Redirects, 401/403/404 mit und ohne Token unterschieden, Assets über die API (200 direkt oder 3xx → Speicher-Host → muss 200 liefern; ein zweiter Redirect endet als Fehler, per Test bestätigt). Größen- und Prüfsummenprüfung unverändert. Zustand älterer Versionen wird samt ETag verworfen, damit ein 304 nicht „nichts“ anbietet. Das Token wird bei jeder Anfrage neu gelesen. Kleine Abzüge: P14v4-N1, P14v4-N2, und jeder der beiden Hops bekommt die volle Frist (bis zu 2 × 15 min, unkritisch). |
| Erfüllung des Auftrags | 20 % | 9.0 | P14-M1 ist im Code gelöst: Mit einem gespeicherten Token findet und installiert Tessera Updates aus dem privaten Repository. Der Status in CLI und Einstellungen zeigt, ob ein Token genutzt wird, und nennt den Befehl zum Speichern. Der Eintrag ist derselbe wie in Scry und Castellan (`scry-toolbar/crates/update/src/release.rs`, `castellan-cmd/.../UpdateRelease.cs`). Gegen das echte GitHub ließ sich das hier nicht prüfen. |
| Testqualität & Abdeckung | 15 % | 8.5 | Gute Fake-Tests: Token nur an die API, Redirect nur ohne Token, Ablehnung fremder Ziele und leerer `Location`, 401/404-Texte, anonymer Weg, Migration alter Zustände, Header-Injektion, UTF-16/UTF-8-Blobs, `Debug` ohne Token, echte Release-JSON mit Asset-Nummern. Lücken: Die Antwort 200 direkt von der API und das Vertauschen von Asset-Nummern waren ungetestet (jetzt in `review-tests/phase-14-attempt-4.rs`). Ohne Test bleiben `credential_token` (mit `CredWriteW`/`CredDeleteW` unter `cfg(windows)` gut testbar), die Redirect-Abschaltung und das Lesen von `Location` in WinHTTP. |
| Codequalität / Wartbarkeit | 10 % | 9.0 | Klare Trennung: Regeln in `tessera_config::update` (`is_asset_api_url`, `is_storage_redirect`), Header-Bau als testbare freie Funktion `request_headers`, `Token` als Newtype mit verdecktem `Debug`, `System::token` mit Standardimplementierung. `HttpRequest: Default` vereinfacht die Aufrufer. Kommentare treffen den Kern. Clippy sauber. |
| Sicherheit | 10 % | 8.9 | Das Token geht nur an `api.github.com`, abgesichert doppelt (Prüfung im Header-Bau und abgeschaltete Redirects). Die Allowlist der Speicher-Hosts ist streng: Groß-/Kleinschreibung, Benutzerinfo, Port, `?@`, `\@` und abschließender Punkt werden abgelehnt (getestet). Kein Token in Logs, Dateien oder IPC. Header-Injektion ist geblockt. Für `update.json` gilt die Bindung über die Prüfsumme (getestet). Ein Schreiber von `update.json` hat ohnehin dieselben Rechte wie der Nutzer und könnte das Token per `CredRead` direkt lesen; ein Gewinn an Rechten entsteht nicht. Die `unsafe`-Blöcke haben `// SAFETY:`, und `CredFree` wird nach dem Kopieren aufgerufen. Kleine Abzüge: Kopien des Tokens (Blob, `String`, Header-Puffer) werden nicht gelöscht; dazu P14v4-N3. Assets eines Entwurfs-Releases ließen sich über eine präparierte `update.json` adressieren, aber nur mit passender Prüfsummendatei des Eigentümers und Bestätigung. |
| Konfiguration & Doku | 10 % | 9.0 | `configuration.md`, `installation.md` (Token anlegen mit *Contents: Read-only*, speichern, entfernen; Verhalten bei 401/404), `ipc.md` (`token`, `installer_asset`, `checksums_asset`, Beispiel), `releasing.md`, `settings.md` und `CHANGELOG.md` stimmen mit dem Code überein. Eine Ungenauigkeit: „only files of that release“ (`installation.md:271-272`) gilt über die Prüfsummenbindung, nicht über die Asset-Nummer. |

Gewichtet: 0.35·9.0 + 0.20·9.0 + 0.15·8.5 + 0.10·9.0 + 0.10·8.9 + 0.10·9.0 = 3.150 + 1.800 + 1.275 + 0.900 + 0.890 + 0.900 = **8.915 ≈ 8.9**

## Status früherer Befunde
| Befund | Status | Nachweis |
|---|---|---|
| P14-M1 (Mittel, privates Repository) | behoben (im Code; ein Lauf gegen das echte GitHub fehlt) | `crates/config/src/update.rs:32-43` (`ASSET_API_PREFIX`, `STORAGE_HOSTS`, `CREDENTIAL`), `:224-237`, `:282-293`; `crates/daemon/src/updater.rs:420-470` (Liste mit Token, Fehlertexte), `:479-507` (`fetch_asset`); `crates/daemon/src/win/update.rs:105-133`, `:202-204`; `crates/daemon/src/win/http.rs:180-186`, `:203`; `docs/installation.md:292-308`. |
| P14-N4 (Niedrig, Testlücken) | teilweise | Neu getestet sind Token-Weg, Redirect-Regeln, Header und Blob-Parsing. Weiter ohne Test: `WinHttp::download` (jetzt auch Redirect-Abschaltung und `Location`), `credential_token`, Balloon-Klick, CLI-Ablauf. |
| P14v3-N1 (Niedrig, Junction unter `updates`) | behoben (in `6c1d9de`, außerhalb dieses Diffs, durch Lesen geprüft) | `crates/daemon/src/win/update.rs:57-70`: `machine_updates_folder` prüft nach `create_dir_all` auch `updates` mit `protected_folder` und verweigert sonst. Der Windows-Test aus `review-tests/phase-14-attempt-3.rs` lässt sich hier nicht ausführen. |
| P14v3-N2 (Niedrig, `elevated` in IPC-Doku) | behoben | `docs/ipc.md:162-163` (Text) und das JSON-Beispiel (`"elevated":false`). |

## Neue Befunde

### Niedrig

**P14v4-N1 – Abgelehnter Asset-Download nennt nur den Status** —
`crates/daemon/src/updater.rs:570-572`, `:584-586`.
Läuft das Token zwischen Prüfung und Installation ab oder fehlt ihm der Zugriff auf die Dateien,
endet die Installation mit „SHA256SUMS.txt could not be downloaded (status 401)“ bzw. „(status
404)“. Anders als bei der Liste (`:449-469`) fehlt der Hinweis auf das Token bzw. auf
`latinum/github/releases`. Das bestätigt `p14v4_note_a_refused_file_download_names_only_the_status`.
Behebung: Für 401/403/404 aus `fetch_asset` dieselben Erklärungen wie in `fetch` verwenden.

**P14v4-N2 – 301 der API nach Umbenennung oder Übertragung wird nicht verfolgt** —
`crates/daemon/src/updater.rs:437`, `:470`.
Die Liste wird mit `no_redirects: true` geholt (bei Token zwingend). Wurde das Repository
umbenannt oder übertragen (das ist schon einmal passiert, `windowmanager` → `tessera-wm`),
antwortet die API mit 301 auf `api.github.com/repositories/<id>/…`. Alle installierten Kopien
melden dann nur „GitHub answered with status 301“, ohne Erklärung (bestätigt durch
`p14v4_note_a_moved_repository_is_a_bare_status`). Vor dem Nachtrag folgte WinHTTP dem
Redirect. Behebung: einem 301/302/307/308 innerhalb von `https://api.github.com/` einmal mit Token
folgen, oder wenigstens die Meldung erklären („the repository was moved; update Tessera by
hand“).

**P14v4-N3 – Empfohlene `cmdkey`-Zeile legt das Token auf die Kommandozeile** —
`crates/config/src/update.rs:43`, `docs/installation.md:299`, `CHANGELOG.md:42` (angezeigt auch
von `crates/cli/src/format.rs` und `crates/settings/src/ui/updates.rs`).
`/pass:<token>` macht das Token für andere Prozesse des Nutzers in der Befehlszeile sichtbar und
kann je nach Shell im Verlauf landen. PSReadLine filtert die Zeile nur zufällig wegen des Worts
„token“ in `/user:token` aus der Verlaufsdatei. `cmdkey … /pass` ohne Wert fragt das Passwort
verdeckt ab. Behebung: `cmdkey /generic:latinum/github/releases /user:token /pass` empfehlen
(nach dem Befehl wird das Token eingegeben); die Abstimmung mit Scry und Castellan, die
denselben Eintrag nutzen, bleibt dem Auftraggeber überlassen.

## Was für 8.5 fehlt
Keine Punkte offen. Empfohlen, aber nicht nötig zum Bestehen: P14v4-N1 bis N3 beheben, die
Tests aus `review-tests/phase-14-attempt-4.rs` übernehmen und `credential_token` unter
`cfg(windows)` mit einem selbst angelegten Eintrag (`CredWriteW`/`CredDeleteW`) testen.

## Ausgeführte Prüfungen
- **Basis:** Worktree `/home/user/tessera-review`, detached auf `e287e0f`, Diff gegen `c935706`.
  Gelesen: Diff vollständig, dazu `tessera_config::community::parse_https_url`,
  `expected_sha256`, `Updater::new`/`download_and_install`, `win/http.rs` (`request`,
  `query_text`), `win/update.rs` (`machine_updates_folder`, `credential_token`).
- **Recherche:** GitHub-Doku „Get a release asset“: Mit `Accept: application/octet-stream`
  antwortet die API mit 302 oder streamt direkt (200); „API clients should handle both a 200 or
  302 response“; für Fine-grained-Tokens ist *Contents: read* nötig. Beides deckt der Code ab.
  Direkte Abfragen von `api.github.com` sperrt der Proxy des Containers (403), daher kein Live-Test.
- `cargo fmt --all -- --check` → Exit 0.
- `cargo clippy -p tessera-config -p tessera-daemon -p tessera-cli -p tessera-settings
  --all-targets --no-deps -- -D warnings` (Linux) → scheitert nur in `tessera-settings` an
  älteren, Linux-spezifischen Warnungen in Dateien außerhalb des Diffs
  (`ui/review_p7a3.rs:33/35`, `tests/review_p7a4.rs:17`, `platform/titlebar.rs:76`). Dasselbe
  ohne `tessera-settings` → Exit 0.
- Dasselbe mit `--target x86_64-pc-windows-gnu` (alle vier Crates) → Exit 0.
- `cargo test -p tessera-config -p tessera-daemon -p tessera-cli -p tessera-settings` → alles
  grün (u. a. Config 300, Daemon-Lib 279 bestanden/2 ignoriert, Settings-Lib 462/1 ignoriert,
  CLI 27 + 18).
- **Eigene Tests:** `review-tests/phase-14-attempt-4.rs`, vorübergehend per `include!` am Ende
  von `crates/daemon/src/updater/tests.rs` eingebunden (`cargo test -p tessera-daemon --lib
  p14v4`), danach mit `git checkout` zurückgesetzt. 8 Tests, alle grün: 6 × `p14v4_ok_*`
  (200 direkt von der API, kein zweiter Redirect, vertauschte Installer- und Prüfsummennummer
  werden nicht installiert, Token nicht im `Debug`, Host in anderer Schreibweise ohne Token,
  ungewöhnliche `Location`-Werte abgelehnt) und 2 × `p14v4_note_*`, die das heutige Verhalten
  hinter P14v4-N1 und N2 festhalten.
- **Nicht durchgeführt:** Lauf unter Windows (WinHTTP, `CredReadW`, `msiexec`), Lauf gegen das
  echte private Repository.
- **Aufräumen:** Produktcode unverändert; `git status` zeigt nur `review-tests/phase-14-attempt-4.rs`
  und diesen Bericht.

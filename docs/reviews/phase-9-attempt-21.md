# Phase 9 – Wallpaper-Widgets (Nachtrag: Zugangsdaten der Kacheln, k3s ohne Namen, credman:-Namen unter apps/), Versuch 21
**Note: 9.2 / 10**: BESTANDEN (Schwelle 8.5) · Schulnote 1,3

- **Phase:** 9 (Nachtrag Homelab-Statuskacheln: Zugangsdaten der Kacheln), Versuch 21
- **Geprüfter Commit:** `9c3b2cc` („fix(zugangsdaten): k3s-Kachel ohne Namen liest ihren Vault-Standard, credman:-Namen unter apps/ nur nach der Regel“), geprüft als `git diff 9218f24..9c3b2cc` in eigenem Worktree
- **Reviewer:** unabhängiger Review-Agent, Reasoning high
- **Maßstab:** Spezifikation „Zugangsdaten der Latinum-Apps“, Abschnitte „Verweise in den Apps“ und „Standardpfade › Tessera“ (jeweils mit der Ergänzung vom 29.11. abends) sowie „Abgleichstest“. Kriterien und Gewichte wie in Versuch 20.
- **Eigene Tests:** `review-tests/tessera-phase-9-attempt-21/homelab_review_p9a21.rs` (`review_p9a21.rs`, 6 Tests). Produktcode nicht geändert.

## Zusammenfassung

`9c3b2cc` setzt die Rückmeldung des Auftraggebers („Komodo kommt aus Vault, k3s nicht“) und die Ergänzung der Spezifikation um. Dazu kommen die beiden niedrigen Befunde aus Versuch 20.

1. **k3s ohne Namen.** `credentials::standard_name` (`crates/config/src/credentials.rs:172-182`) liefert den Namen für den Standardpfad:
   - zuerst den geschriebenen `name`,
   - sonst den ersten Teil des Hosts der Adresse, wie `tile_name`;
   - für IPv4, eine IPv6-Adresse in Klammern oder einen leeren Host nichts.

   `standard_source` nutzt ihn, und alle Verbraucher gehen über `standard_source`/`tile_auth`: Leser, `needed`/App-Liste, Konflikte, Platzhalter und Prüfung. So bleiben Lesen und Liste zwangsläufig gleich. Meine Tests belegen:
   - Der Leser fragt genau den gelisteten Eintrag `apps/server/k3s-a/api-tessera/TOKEN` an. Fehlt er, nennt der Fehler ihn samt Vault-Quelle.
   - IP, IPv6, leerer Host und ein Host, der kein Pfadsegment ist (`kü`), ergeben keinen Standard, nichts wird gelesen oder gelistet.
   - Ein ungültiger Name (`my cluster`) fällt laut Spezifikation **nicht** auf den Host zurück. Ein Name nur aus Leerzeichen gilt als leer.
   - Zwei namenlose Kacheln mit gleichem erstem Host-Teil teilen sich einen Eintrag. Der Zweck nennt den gezeigten Namen (`Kubernetes "k3s": token`).

   Die Prüfung warnt nur noch, wenn wirklich kein Standard entsteht. Der Platzhalter sagt dann `Default: apps/server/<name>/api-tessera#TOKEN (give the tile a name)`.
2. **`credman:` unter `apps/`.**
   - `SecretRef::parse` gibt `SecretRefError::CredManApps` zurück (`crates/config/src/secret.rs:177-185`, `:208-210`). Erkennung: `apps/` oder `apps#` ohne Groß/Klein, nach dem Trimmen (`under_rule_mount`, `:250-254`).
   - Die Variante läuft über den vorhandenen Weg `SecretRef::Invalid`: in `validate.rs:1493-1495` als Fehler am Schlüssel, im Leser als `Unreadable` mit der Meldung (`fetch.rs:226`, `:637`, `win.rs:273`), in der App-Liste gar nicht, weil der geschriebene Wert den Standard ersetzt.
   - Eine eigene Stelle, die die Variante einzeln zeigen müsste, gibt es nicht. Die Meldung erscheint überall über `Display`. Mein Test prüft Prüfung, Leser und Liste.
3. **P9v20-N1/N2:** behoben (siehe Tabelle).

**Geprüft:**
- `cargo fmt --all -- --check`: sauber
- `cargo clippy --workspace --all-targets -- -D warnings`: sauber
- `cargo clippy --target x86_64-pc-windows-gnu -p tessera-config -p tessera-homelab -p tessera-settings --all-targets -- -D warnings`: sauber
- `cargo test -p tessera-config -p tessera-homelab -p tessera-settings`: 1081 bestanden, 0 fehlgeschlagen, 7 ignoriert
- Reviewer-Tests (vorübergehend als Modul in `tessera-homelab`): 6 bestanden

## Status früherer Befunde

| ID | Status | Beleg |
|---|---|---|
| P9v20-N1 (Niedrig, Abgleichstest ohne Felder ohne Standard) | **behoben** | `crates/homelab/src/app_list_match.rs:249-269` (`fields_without_a_standard_are_listed_as_read`, übernommen) für `token` von glances, backup-ui, crontab-ui und komodo als `vault:` und als `credman:` nach der Regel. Die Modul-Doku `:11-13` ist nachgezogen. Ein geschriebenes `password` bei Arten ohne Passwort-Standard läuft über denselben Zweig `Credential::written` und wird bei backup-ui/crontab-ui mitgeprüft. Restrisiko gering. |
| P9v20-N2 (Niedrig, Regel bei password/api_key/Schema) | **behoben** | `docs/configuration.md:1599-1600`, `crates/config/src/widget.rs:659-692`, Schema-Beschreibung von `SecretRef` (`secret.rs:306-312`), `schema/tessera.schema.json` neu erzeugt (Schema-Test grün) |
| P9v19-N1, P9v18-N1 bis N5 | weiter grün | `review_p9a18.rs` (angepasst an den Host-Rückfall) und `review_p9a19*.rs` laufen grün |
| P9v17-N2, P9v12-N1 | nicht betroffen | unverändert |

## Bewertung nach Kriterien

| Kriterium | Gewicht | Teilnote | Begründung |
|---|---|---|---|
| Korrektheit & Robustheit (mit Sicherheit) | 35 % | 9.3 | Der Host-Rückfall sitzt an der einen Stelle, die alle Verbraucher nutzen. Leser, Liste, Konflikte und Platzhalter können nicht auseinanderlaufen. Die Grenzfälle verhalten sich wie die Spezifikation: IP, IPv6, leerer Host, ungültiger Name ohne Rückfall, Name aus Leerzeichen, Port, Pfad. Die Variante `CredManApps` wird lückenlos über `Invalid` gemeldet, nichts wird still gelesen. Kein `unwrap`/`expect` außerhalb von Tests, kein neues `unsafe`, keine Werte in Meldungen. Kleiner Abzug: die irreführenden Texte in P9v21-N1. |
| Feature-Vollständigkeit | 20 % | 9.3 | Beide Punkte der Ergänzung vom 29.11. abends sind umgesetzt, dazu die beiden offenen Befunde. Der Auftraggeber bekommt k3s jetzt ohne Eingabe aus Vault, wenn die Adresse einen Hostnamen hat. |
| Testqualität & Abdeckung | 15 % | 9.0 | Neue Unit-Tests für Platzhalter, Name, IP und IPv6, Prüfung, Editor, Parser und Liste (`review_p9a18.rs`). Der Abgleichstest ist um Felder ohne Standard erweitert. Lücke P9v21-N2: Der Abgleichstest über den Leser prüft Kubernetes nur mit `name`, der neue Host-Rückfall geht nicht durch den Leser. Er ist nur über `needed` und den Platzhalter geprüft. Mein Test schließt das. |
| Performance / geringe Last | 10 % | 9.4 | `standard_name` macht ein paar Zeichenkettenschnitte und ein `IpAddr`-Parse, nur beim Aufbau von Abfrage und Liste. Nichts davon läuft im Takt. |
| Codequalität | 10 % | 9.1 | Knapp und gut dokumentiert. Die Host-Logik steht aber zweimal: `standard_name` und `WallpaperWidget::tile_name` (`widget.rs:823-841`). Ein Test sichert die Gleichheit für einen Fall (`credentials/tests.rs:186`). Eine gemeinsame Hilfsfunktion wäre robuster. |
| Dokumentation | 10 % | 8.9 | CHANGELOG, wallpapers.md (Standardtabelle, Beispiel), configuration.md (`token`), settings.md und Schema sind nachgezogen. Abzug P9v21-N3: Dass andere Namen unter `apps/` abgelehnt werden, fehlt an einigen Stellen. |

**Rechnung:**
0.35 × 9.3 + 0.20 × 9.3 + 0.15 × 9.0 + 0.10 × 9.4 + 0.10 × 9.1 + 0.10 × 8.9
= 3.255 + 1.860 + 1.350 + 0.940 + 0.910 + 0.890 = **9.205 ≈ 9.2**

**Schulnote: 1,3 (sehr gut).**

## Neue Befunde

| ID | Schweregrad | Datei:Zeile | Befund und Vorschlag |
|---|---|---|---|
| P9v21-N1 | Niedrig | `crates/settings/src/ui/widget_editor/tile_editor.rs:45`, `:56`; `crates/config/src/validate.rs:1521-1523` | Die Hilfetexte bei fehlendem Kubernetes-Standard passen nicht in jedem Fall. Der Platzhalter sagt „(give the tile a name)“ auch dann, wenn die Kachel einen Namen hat, der nur kein Pfadsegment ist (`my cluster`). Die Prüfung meldet dafür richtig „its name … cannot be part …“. Die Warnung „give the tile a name (or an address with a host name)“ erscheint auch, wenn die Adresse einen Hostnamen hat, der kein Pfadsegment ist (`kü.example.internal`). Harmlos, aber irreführend. Vorschlag: Im Editor zwischen „kein Name“ und „Name ungültig“ unterscheiden wie die Prüfung, und bei einem Host, der kein Pfadsegment ist, den Grund nennen. |
| P9v21-N2 | Niedrig | `crates/homelab/src/app_list_match.rs:44`, `:127`, `:184` | Der Abgleichstest über den Leser setzt bei Kubernetes immer `name = "k3s"`. Der neue Host-Rückfall (Kachel ohne Namen) geht nicht durch `TileQuery::of` → `fetch_tile` → `lookup`. Geprüft ist er nur über `needed` (`review_p9a18.rs:126-140`) und den Platzhalter. Das Verhalten ist richtig, weil derselbe Weg über `tile_auth` läuft (mein Test `ohne_namen_liest_der_leser_den_gelisteten_eintrag_des_hosts`). Die Spezifikation verlangt aber „jedes Zugangsfeld jeder Integration“ über den Leser. Vorschlag: meinen Test übernehmen oder im Abgleichstest für Arten mit `{name}` zusätzlich die Variante „ohne Namen, Hostname aus `url`“ fahren. |
| P9v21-N3 | Niedrig | `crates/config/src/secret.rs:13-17` (Modul-Doku), `crates/settings/src/ui/widget_editor/tile_editor.rs:36-40` (`REFERENCE_HELP`), `docs/settings.md:399-401`, `docs/configuration.md:1599-1600` | Dass ein anderer `credman:`-Name unter `apps/` abgelehnt wird, steht in CHANGELOG, wallpapers.md, der Zeile `token` in configuration.md und der Schema-Beschreibung von `SecretRef`. In der Modul-Doku von `secret.rs` („`credman:` is any generic credential … The one exception …“), in der Hilfe im Editor, in settings.md und in den Zeilen `password` und `api_key`/`api_secret` von configuration.md fehlt es. Vorschlag: denselben Halbsatz („another name under `apps/` is refused“) dort ergänzen. |

## Hinweise (ohne Abzug)

- **H1 (Groß/Klein im Host):** `https://K3S.example.internal` ergibt `apps/server/K3S/api-tessera`. Das folgt „wie beim Titel“, also der Spezifikation. Vault-Pfade unterscheiden aber Groß/Klein, Hostnamen nicht. Neben einer Kachel mit dem Namen `k3s` entsteht ein Konflikt, und keiner der beiden Einträge wird gelistet (mein Test). Sollte das stören, wäre ein klein geschriebener Host-Name eine Klärung mit Homelab wert.
- **H2 (Verhaltensänderung):** Eine namenlose Kubernetes-Kachel mit Hostnamen fragte bisher ohne Token an. Jetzt verlangt sie den Standard-Eintrag (`required: true`) und zeigt „entry … missing“, bis Castellan ihn füllt. Der Auftraggeber will das so, der CHANGELOG nennt es.
- **H3 (Wortlaut):** Die Meldung von `CredManApps` nennt die `credman:`-Form als „apps/<path>/<FIELD>“ ohne Präfix, wie Scry und Cavea. Verständlich.
- **H4 (Adresse mit Zugangsdaten):** Eine Adresse mit `user@` zeichnet keine Kachel, ihr Host-Eintrag steht aber in der Liste (mein Test `adresse_mit_userinfo`). Das gilt schon vorher für alle Arten. Die Prüfung meldet die Adresse als Fehler, und eine solche Konfiguration wird nicht übernommen. Kein Befund.

## Was für 8.5 fehlt

Keine Punkte offen. Empfohlen, für 8.5 nicht nötig: P9v21-N2 (Test übernehmen), P9v21-N1 und P9v21-N3 (Texte).

## Nicht ausgeführt

- Windows-Laufzeit (echter Tresor, `win.rs`): nur mit Clippy für `x86_64-pc-windows-gnu` gebaut.
- Die Oberfläche der Einstellungen ist nicht im Fenster geprüft, nur über die vorhandenen Render-Tests.

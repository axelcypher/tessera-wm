# Phase 9 – Wallpaper-Widgets (Nachtrag: Homelab-Statuskacheln), Versuch 17
**Note: 9.1 / 10** — BESTANDEN (Schwelle 8.5)

- **Phase:** 9 (Nachtrag Homelab-Statuskacheln), Versuch 17
- **Geprüfter Commit:** `0418441` („feat(homelab): short rules within a tile (24 px, centred)“),
  geprüft als `git diff 00e692b 0418441`
- **Reviewer:** unabhängiger Review-Agent, Reasoning high
- **Eigene Tests:** `review-tests/phase-9-attempt-17.rs` (Produktcode nicht geändert)

## Zusammenfassung

`0418441` zieht die Änderung der Homepage nach (gitops-homelab #144). Die Striche innerhalb einer
Kachel sind dort jetzt fest 24 px (1.5rem) hoch, 1 px breit, vertikal mittig zum Inhalt und
gleich gefärbt. Tessera setzt das so um:

- **Höhe:** Neue Konstante `RULE_HEIGHT = 24.0` (`layout.rs:57`). Der Strich ist
  `RULE_HEIGHT * s` hoch, wie alle Maße bei 100 % angegeben und mit `scale` (DPI × eigene
  `scale`) multipliziert.
- **Lage:** `y = (PAD_Y + (body - RULE_HEIGHT) / 2) * s` (`layout.rs:298-303`). Der Strich ist
  also mittig im Körper. Die Spalten sind ebenfalls im Körper zentriert, damit liegt er auch
  mittig zu den Werten.
- **Breite und Farbe:** unverändert. x und Breite sind gerundet (`(RULE * s).round().max(1.0)`),
  die Farbe ist weiter `pal.track`.
- **Gemeinsame Höhe:** Sie bleibt bestehen (Versuch 16, #129). Der Körper ist mindestens zwei
  Zeilen (46 px), der Strich passt also immer hinein. Bei zwei Zeilen beginnt er bei 17 px, bei
  drei Zeilen bei 29 px, bei zehn Zeilen (Kappung bei 238 px) bei 113 px.
- **Striche zwischen Kacheln:** Tessera zeichnet keine; jede Kachel ist ein freies Widget.
  Argo CD und Komodo sind in Tessera zwei Kacheln mit je einer Spalte. Den Strich „zwischen den
  beiden Teilen“ einer kombinierten Kachel gibt es hier also nicht. Mein Test belegt: Nur eine
  zweite Spalte bringt einen Strich (Kubernetes, Glances), Argo CD, Komodo, Crontab, Backup und
  Gatus haben keinen.
- **Renderer und Vorschau:** Beide brauchen keine Änderung. Der Direct2D-Renderer
  (`win/tiles.rs:186-192`) zeichnet das Rechteck mit `FillRectangle`, die egui-Vorschau
  (`tile_editor.rs:140-142`) mit `rect_filled(…, 0.0, …)`. Beide nehmen genau das Rechteck aus
  dem Layout, also zeichnen sie denselben Strich.
- **Tests und Doku:** Die übernommenen Review-Tests von Versuch 15 und 16, der Layout-Test und
  der Test in `homelab.rs` sind auf 24 px und Mitte umgestellt. `wallpapers.md`, CHANGELOG und
  die Modul-Doku von `layout.rs` beschreiben den kurzen Strich.

Neu sind nur niedrige Befunde:

- **N1:** Die Doku von `layout_in` sagt noch „its rules as high as it“. Die Modul-Doku nennt
  24 px „half of two rows“; zwei Zeilen sind in Tessera aber 46 px.
- **N2:** y und Höhe des Strichs sind nicht gerundet. Bei 125 % und 150 % und bei einer
  gemeinsamen Höhe aus einer Crontab-Liste liegen die Enden zwischen zwei Pixeln. Das ist
  praktisch unsichtbar.

## Bewertung nach Kriterien

| Kriterium | Gewicht | Teilnote | Begründung |
|---|---|---|---|
| Korrektheit & Robustheit | 35 % | 9.2 | **Positiv:** Mein Test prüft jeden Körper von zwei bis zehn Zeilen (in der linken wie in der rechten Spalte). Dazu kommen gemeinsame Höhen von 46, 54,4, 70, 73,6, 94 und 238 px, `1e6` (gekappt) und NaN, jeweils bei DPI 1,0, 1,25, 1,5 und 2,0. Ergebnis: genau ein Strich, 24 px × scale hoch, seine Mitte auf der Mitte des Körpers und auf der Mitte der Werte der höheren Spalte (Oberkante des ersten Werts bis Unterkante des letzten Balkens), ganz innerhalb des Körpers, x und Breite auf ganzen Pixeln. Auf einer Oberfläche mit einer Crontab-Liste von vier Jobs (73,6 px) als höchster Kachel bleibt der Strich der Glances-Kachel daneben 24 px × DPI hoch und mittig. Die Farbe ist unverändert die Spur der Balken (Text mit 20 %, mal Deckkraft). Weil der Körper nie unter 46 px fällt, kann der Strich nicht über den Körper hinausragen. Kein `unwrap`/`expect` außerhalb von Tests, kein neuer `unsafe`-Code. **Abzug (gering):** y und Höhe sind nicht gerundet. Bei 125 % liegen die Enden bei 21,25 und 51,25 px, bei 150 % bei 25,5 und 61,5 px (N2). |
| Feature-Vollständigkeit | 20 % | 9.2 | Die Anforderung ist erfüllt: Striche innerhalb einer Kachel sind halb so hoch wie zuvor bei zwei Zeilen, fest 24 px bei 100 %, 1 px breit (bis 149 %), mittig zum Inhalt, gleiche Farbe. Die gemeinsame Körperhöhe der Kacheln bleibt. Dass die 24 px mit DPI und `scale` wachsen, entspricht der Homepage (1.5rem wächst mit dem Zoom) und der Regel „Maße bei 100 %“. Der Teil „bei Argo CD · Komodo zwischen den beiden Teilen“ betrifft Tessera nicht: Beide sind eigene Kacheln mit einer Spalte. Vorbestehend, nicht neu bewertet: Bei 150 % wird die Breite auf 2 px gerundet. |
| Testqualität & Abdeckung | 15 % | 8.9 | **Vorhanden:** `layout.rs` prüft zwei und drei Zeilen mit festen Rechtecken (`[148, 17, 1, 24]`, `[148, 29, 1, 24]`). `review_p9a15` prüft alle Arten und Sonderfälle (vier Disks, 39 Gatus-Endpunkte) bei sechs Skalierungen: 24 px × s und mittig zum Icon, das mittig im Körper steht. `review_p9a16` prüft die gemeinsame Höhe von 94 px bei vier DPI-Stufen mit der erwarteten Oberkante. `homelab.rs` prüft 24 × 1,25 in der geteilten Höhe. Damit ist die Anforderung echt geprüft (Höhe und Mitte), nicht nur nachgezogen. **Lücken:** Körper über vier Zeilen, gebrochene gemeinsame Höhen aus Crontab-Listen, die gekappte Höhe und die unveränderte Farbe prüft kein regulärer Test. Ebenso fehlt die Mitte relativ zu den Werten statt zum Icon. Meine Tests holen das nach. |
| Performance / geringe Last | 10 % | 9.2 | Keine Änderung am Ablauf. Eine Konstante statt der Körperhöhe, gerastert wird weiter nur bei Änderung. |
| Codequalität | 10 % | 9.0 | Klein und klar: benannte Konstante mit Herkunft („1.5rem on the homepage“), Kommentar am Rechteck angepasst, keine doppelte Logik zwischen Renderer und Vorschau. Die übernommenen Review-Tests sind nachvollziehbar angepasst, ihre Modul-Doku sagt das. **Abzug:** Die Doku von `layout_in` (`layout.rs:272-273`) beschreibt noch Striche so hoch wie der Körper (N1). |
| Dokumentation | 10 % | 8.6 | `wallpapers.md:1305-1307` beschreibt den kurzen Strich (24 px bei 1.0, mittig) und warum er kurz ist. Die Aussage „gleich lang bei gleicher `scale`“ ist gestrichen, die Begründung der gemeinsamen Höhe ist jetzt „so that the names line up“. CHANGELOG, Modul-Doku von `layout.rs` und Doku von `tile_requests` sind nachgezogen, die Zeilen umbrochen. **Abzüge:** Die veraltete Doku von `layout_in` (N1). „24 pixels high (half of two rows)“ (`layout.rs:7`) stimmt für Tessera nicht genau: Zwei Zeilen sind 46 px, die Hälfte wären 23 px. Gemeint ist die Hälfte des früheren Strichs der Homepage. |

**Rechnung:**
0.35 × 9.2 + 0.20 × 9.2 + 0.15 × 8.9 + 0.10 × 9.2 + 0.10 × 9.0 + 0.10 × 8.6
= 3.220 + 1.840 + 1.335 + 0.920 + 0.900 + 0.860 = **9.075 ≈ 9.1**

## Status früherer Befunde

| ID | Status | Beleg |
|---|---|---|
| P9v16-N1 (Niedrig) | behoben, inzwischen gegenstandslos | In `00e692b` wurde „at the same `scale`“ ergänzt. Mit `0418441` haben alle Striche eine feste Länge (24 px × scale). Die Aussage „every line has the same length“ ist aus `wallpapers.md`, `layout.rs` und `tile_requests` (`homelab.rs:113-115`) gestrichen. Der Test `tiles_of_other_scale_have_rules_of_other_length` prüft jetzt 24 und 36 px bei `scale` 1,0 und 1,5. |
| P9v16-N2 (Niedrig) | behoben | (a) `layout.rs:54`: „The body is at least two rows high.“ (b) `layout.rs:280`: „At most ten rows, so that a wrong value cannot make a huge texture.“ (c) Der Absatz „Look“ in `wallpapers.md:1302-1313` ist umbrochen, keine Zeile über 100 Zeichen. |
| Rest von P9v15-N2 (y und Höhe runden, optional) | offen, als P9v17-N2 neu gefasst | Siehe unten. Durch den kurzen Strich sind die Enden etwas auffälliger als bei einem langen, bleiben aber praktisch unsichtbar. |
| P9v12-N1 (Niedrig) | nicht betroffen | `crates/lyrics` ist unverändert. |

## Geprüft

- `cargo fmt --all -- --check`: sauber.
- `cargo clippy -j 2 --no-deps -p tessera-homelab -p tessera-fx -p tessera-config --lib --tests -- -D warnings`:
  sauber.
- `cargo clippy -j 2 --no-deps --target x86_64-pc-windows-gnu -p tessera-homelab -p tessera-fx
  -p tessera-settings --all-targets -- -D warnings`: sauber, nur die bekannten windres-Hinweise.
- `cargo test -j 2 -p tessera-homelab`: 31 grün.
- `cargo test -j 2 -p tessera-fx --lib`: mit meinem Modul 273 grün, 1 bekannter Fehlschlag
  (`service::tests::deciding_never_waits_for_media_files`).
- `cargo test -j 2 -p tessera-settings --lib`: 465 grün, 1 ignoriert.
- **Zentrierung, von Hand nachgerechnet** (bei 100 %): zwei Zeilen 6 + (46 − 24) / 2 = 17, drei
  Zeilen 29, vier Zeilen 41, zehn Zeilen 113. Crontab mit drei Jobs (54,4 px) als gemeinsame
  Höhe: 21,2. Die Mitte liegt immer bei 6 + body / 2, wie die Mitte der Spalten und des Icons.
- **Pixelausrichtung:** Die Kachel liegt auf ganzen Pixeln (`place` rundet). Der Strich liegt in
  x und Breite auf ganzen Pixeln, also seitlich scharf. In y gilt:
  - Bei 100 % und 200 % mit Zeilen-Körpern liegen die Enden auf ganzen Pixeln.
  - Bei 125 % (21,25 … 51,25) und 150 % (25,5 … 61,5) sind die Endpixel teilweise gedeckt.
    Der Strich hat 20 % Alpha (51/255), die Endpixel also etwa 38 bzw. 13. Auf 30 bis 36 px
    Länge ist das ein kaum messbares Ausblenden des letzten Pixels, kein sichtbarer Fehler.
  - Text und Balken liegen ebenfalls auf gebrochenen y-Werten. Der Strich ist also nicht
    schlechter ausgerichtet als die Werte neben ihm.
- **Renderer und Vorschau:** `win/tiles.rs` gelesen und für das Windows-Ziel gebaut, nicht
  ausgeführt. Er zeichnet `Shape::Rule` als `FillRectangle` mit dem Rechteck aus dem Layout, die
  Vorschau (`tile_editor.rs:140-142`) als `rect_filled` ohne Rundung, skaliert mit `k`. Beide
  nutzen dasselbe Rechteck, eine Anpassung ist nicht nötig. Die Vorschau zeigt eine Kachel in
  eigener Höhe, der Strich ist dort auf deren Körper zentriert, wie dokumentiert.
- **Eigene Tests:** `review-tests/phase-9-attempt-17.rs`, vorübergehend als
  `crates/fx/src/review_p9a17.rs` mit `#[cfg(test)] mod review_p9a17;` in `crates/fx/src/lib.rs`
  eingehängt, danach wieder entfernt. Der Arbeitsbaum ist bis auf die zwei neuen Dateien
  unverändert. **6 grün**, Clippy (`--lib --tests -D warnings`) und `cargo fmt --check` sauber.
  Übernahme: als `crates/fx/src/review_p9a17.rs` mit `#[cfg(test)] mod review_p9a17;`.
  - Fünf prüfen das Soll:
    - Jeder Körper von 2 bis 10 Zeilen, gemeinsame (auch gebrochene, gekappte, NaN) Höhen, vier
      DPI-Stufen: 24 px × scale, mittig zu Körper und Werten, im Körper, ganze Pixel in x.
    - Die Farbe ist die Spur der Balken, auch mit Deckkraft.
    - Nur eine zweite Spalte bringt einen Strich (alle Arten, Argo CD und Komodo ohne).
    - Auf einer Oberfläche mit einer Crontab-Liste als höchster Kachel ist der Strich auf den
      gemeinsamen Körper zentriert.
    - Breite 1 px bei 100 % und 125 %, 2 px bei 150 % und 200 %.
  - Einer belegt P9v17-N2 (`finding_the_ends_of_the_rule_fall_between_pixels`).

## Neue Befunde

| ID | Schweregrad | Datei:Zeile | Befund |
|---|---|---|---|
| P9v17-N1 | Niedrig | `crates/homelab/src/layout.rs:272-273`, `crates/homelab/src/layout.rs:7` | (a) Die Doku von `layout_in` sagt noch „its figures are centred in it and its rules as high as it“. Seit `0418441` sind die Striche 24 px hoch und mittig. (b) Die Modul-Doku nennt 24 px „half of two rows“. Zwei Zeilen sind in Tessera 46 px (2 × 22 + 2), die Hälfte also 23 px. Vorschlag: „1.5rem, as on the homepage“ oder „half of the former rule“. |
| P9v17-N2 | Niedrig | `crates/homelab/src/layout.rs:298-303` | y und Höhe des Strichs werden nicht gerundet. Bei 125 % und 150 % liegen die Enden zwischen zwei Pixeln (Zwei-Zeilen-Körper: 21,25 … 51,25 bzw. 25,5 … 61,5). Bei einer gemeinsamen Höhe aus einer Crontab-Liste (54,4 px) gilt das schon bei 100 % (21,2). Das Endpixel ist dann nur teilweise gedeckt (Alpha etwa 13 bis 38 statt 51). Praktisch unsichtbar, und Text und Balken liegen genauso auf gebrochenen Werten. Optional: `y` runden und die Höhe als `(RULE_HEIGHT * s).round()` setzen; die Mitte verschiebt sich dabei höchstens um einen halben Pixel. Beleg: `finding_the_ends_of_the_rule_fall_between_pixels`. |

## Was für 8.5 fehlt

Keine Punkte offen. Empfohlen, für 8.5 nicht nötig: P9v17-N1 (Doku von `layout_in` und die
Begründung der 24 px richtigstellen). Optional: P9v17-N2 (y und Höhe des Strichs auf ganze
Pixel legen).

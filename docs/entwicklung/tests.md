---
title: Tests
description: Wie man die Tests laufen lässt, welche Datei was prüft, was „gleicht einem vollen Lauf“ vergleicht, woher Fixtures und Sollwerte kommen und wie die Goldbilder Änderungen am Bild auffangen.
code:
  - renderer/tests/assets.rs
  - renderer/tests/cli.rs
  - renderer/tests/common/mod.rs
  - renderer/tests/gpu.rs
  - renderer/tests/heights.rs
  - renderer/tests/kennzahlen.rs
  - renderer/tests/licht.rs
  - renderer/tests/metatile.rs
  - renderer/tests/banner.rs
  - renderer/tests/region_format.rs
  - renderer/tests/render.rs
  - renderer/tests/richtung.rs
  - renderer/tests/tiles.rs
  - renderer/tests/world_reader.rs
  - renderer/tests/fixtures
  - web/tests/smoke.spec.ts
  - web/tests/ebenen.spec.ts
  - web/tests/aktionsebenen.spec.ts
  - web/tests/mitspieler.spec.ts
  - web/tests/api-server.ts
  - web/tests/ebenen-welt.ts
  - web/tests/test.ts
  - web/tests/formen.spec.ts
  - web/tests/gelaende.spec.ts
  - web/tests/messung-flaechen.spec.ts
  - web/tests/messung-ebenen.spec.ts
  - web/tests/messung-viele-orte.spec.ts
  - web/tests/pick.spec.ts
  - web/tests/saum.spec.ts
  - web/tests/zwei-finger.spec.ts
  - web/skins/tablett/tests/tablett.spec.ts
  - web/skins/tablett/tests/bilder.spec.ts
  - web/skins/tablett/tests/karte.spec.ts
  - web/skins/tablett/tests/marmor.spec.ts
  - web/skins/tablett/tests/auslagern.spec.ts
  - web/skins/tablett/tests/brett.spec.ts
  - web/skins/tablett/tests/gerendert.spec.ts
  - web/skins/tablett/tests/fixtures/brett
  - web/skins/tablett/tests/fixtures/brett-alle.json
  - web/playwright.config.ts
  - web/tests/kamera.ts
  - web/tests/seite.spec.ts
  - web/tests/gegenproben.mjs
  - web/tests/gegenproben-laufen.mjs
---

# Tests

Die Rust-Tests laufen mit `cargo nextest`, in Debug und Release, das
Frontend mit Playwright. Sollwerte stammen aus unabhängigen Quellen: einem
eigenen Python-Decoder, den Klassen des 26.2-Clients oder einer Rechnung
mit den Werten des Spiels, nicht aus dem Code selbst. Goldbilder fangen
jede Änderung am Bild. Was die CI davon laufen lässt, steht in
[CI](ci.md).

## Laufen lassen

```bash
cd renderer
cargo fmt --all
cargo clippy --all-targets -- -D warnings
cargo nextest run --all-targets
cargo nextest run --all-targets --release
cargo deny check
```

```bash
cd web
npm run check     # tsc --noEmit
npm run lint      # ESLint
npm test          # Playwright, baut vorher zweimal: ohne Skin und mit SKIN=./skins/tablett
```

Die Builds laufen unter `vite preview` auf 4173, 4175 und 4176. Ohne CI
nutzt Playwright einen Server, der dort schon läuft. Belegt einen der Ports
ein fremder Server, etwa einer anderen Sitzung, prüften die Tests dessen
Code. Dann einen eigenen Port setzen; die anderen liegen 2 und 3 darüber,
und Playwright startet die Server selbst:

```bash
PW_PORT=4193 npm test
```

Lighthouse lokal: [CI](ci.md), „Lighthouse“.

Testbauten rechnen mit Optimierung: die Abhängigkeiten mit `opt-level` 2
(`[profile.dev.package."*"]`), das Crate und die Tests mit 1
(`[profile.test]`), beide in `renderer/Cargo.toml`. `debug-assertions` und
`overflow-checks` bleiben an, die Prüfungen des Debug-Builds also auch. Die
Suite braucht so lokal rund 22 statt 90 s, in der CI auf ubuntu 24 statt
186 s; das Bauen kostet in der CI dafür 31 bis 98 s mehr, siehe
[Tests schneller](../messungen/2026-10-02-tests-schneller.md).

Ein Test läuft nur in Release: `eimer_zaehlen_wie_die_binaersuche` in
`pyramid.rs` prüft jeden f32 von 0 bis 1, gut eine Milliarde Werte, in
rund zwei Sekunden. Im Debug-Build dauerte er zu lange und trägt dort
`#[cfg_attr(debug_assertions, ignore = …)]`.

## Welche Datei was prüft

| Datei | Prüft |
|---|---|
| `renderer/tests/world_reader.rs` | den Welt-Reader am Fixture einer echten Region |
| `renderer/tests/region_format.rs` | beschädigte Regionsdateien, zur Laufzeit gebaut |
| `renderer/tests/assets.rs` | den Asset-Layer am synthetischen Assetbaum |
| `renderer/tests/render.rs` | Projektion, Baking und Rasterizer zusammen: von der Blockstate bis zu den Pixeln des Sprites |
| `renderer/tests/metatile.rs` | ganze Welten im Speicher, gerendert, samt Goldbildern |
| `renderer/tests/banner.rs` | das Banner ohne Welt für die Ebenen: Drehung je Richtung, auch mit Krone, Massstab, Winkel, Grenze ohne und mit Krone, die Krone nur über dem Querholz, unbekannte Muster und seine Goldbilder, siehe [Blockentities](../renderer/blockentities.md), „Banner ohne Welt“ und „Die Krone“ |
| `renderer/tests/richtung.rs` | die Richtungen der Kamera: Modelle gedreht, Seiten nach der Welt schattiert, auch die eines Blockentities, Licht, Alternativen und Biome aus der Welt; gedrehte Szenen je Kamera aus allen vier Richtungen wie aus der Vorgabe: Treppen, Türen, Zäune, Scheiben, Licht unter einem Dach, Teile in fremden Würfeln, Blockentities, einen Spawner vor vollen Blöcken und Wasser, dazu Eis und Wasser in Stufen, siehe [Richtungen](../renderer/richtungen.md) |
| `renderer/tests/heights.rs` | die Höhen für die Koordinatenanzeige und `projektion.json` für das Frontend |
| `renderer/tests/tiles.rs` | die Naht: jede Kachel gegen den Ausschnitt eines grossen Renderings |
| `renderer/tests/cli.rs` | die ganze Exportkette über das echte Binär, auch Updates gegen einen vollen Lauf |
| `renderer/tests/gpu.rs` | die Karte gegen die CPU, Byte für Byte |
| `renderer/tests/kennzahlen.rs` | nur von Hand, mit der Testwelt: die Kennzahlen des Looks über 24 Ansichten (`kennzahlen_der_ansichten`) und die Bilder des Renderers zu Cinematic (`bilder_zu_cinematic`), siehe unten |
| `renderer/tests/licht.rs` | die Ausbreitung des Lichts gegen einen Lauf von Vanilla 26.2 und an gebauten Welten |
| `renderer/tests/common/mod.rs` | gemeinsame Szenen und Helfer |
| `web/tests/formen.spec.ts` | Regionen, Kreise, Linien und Kartenschrift am Demo-Kachelbaum, mit derselben Welt wie `ebenen.spec.ts`: eine Zickzacklinie mit 61 Ecken 0,6 px neben der Sehne behält im Pfad jeden gerechneten Punkt, Leaflet vereinfacht nicht noch einmal, auch nicht nach seinem Runden auf ganze Pixel; eine Region im iso auf Höhe 10 und 40 auf 1 px dort, wo die Projektion ihre Ecken hinlegt, Fläche und Rand, im iso die Fläche ohne Füllung und ohne Nebel, Rand in der Farbe ohne Alpha; mit `ground` Fläche, Rand und Linie auf dem Boden, Nadel und Schrift auf der Oberfläche; ohne Datei in `ground` dort `heights`, mit `groundCell` 1 deren gröbere Zellen; mit `groundCell` 1 eine Linie über einem Plateau von 20 Blöcken auf seiner Höhe; ein Haus von 6 Blöcken am Weg hebt die Linie nicht; hinter einem Haus bleibt eine Linie voll; Flächen und Ränder holen `ground` nur für den Ausschnitt, weit herausgezoomt über 64 Regionen je Block mit Meldung auf `heights`; unter Kronen ein Rand voll, hinter einem Hang des Bodens dünn, gestrichelt und blass; die Wand auf Zoom 0 mit 6 Bändern, 6 Blöcke hoch, Deckkraft von unten nach oben fallend, `nonzero`, nicht an Linien, ohne Rand, um einen Kreis nur mit Rand oder von oben; von oben eine Fläche in ihrer Farbe gefüllt, im iso nicht; `ground` nur für Flächen und Linien; eine Linie über einem Grat so weit, wie ihre Punkte auf ihrer Höhe liegen, unabhängig nachgerechnet; eine lange gestrichelte Linie nicht am Rand des Renderers geschnitten; eine Fläche auf jeder Stufe mit denselben Punkten; von oben ein Kreis rund mit seinem Radius; von oben über einem Hang Linie, Kartenschrift, Nadel und Banner auf 1 px dort, wo die Projektion ohne Höhe sie hinlegt; hinter einem Wall keine Füllung und der Rand dünn, gestrichelt und blass, davor alles; eine gestrichelte Linie setzt ihre Striche nach einem verdeckten Stück fort, auch eine Stufe tiefer; der Name einer Fläche als Text beim Zeigen, ihre Tafel beim Klick gehalten, eine Nadel darüber; ihre Tafel erst nach 50 ms Ruhe am Ort der Ruhe, jede Bewegung von vorn; ein Klick auf eine Region nur mit Namen schliesst eine Tafel und hält keinen Block; ihre Tafel beim Zeigen, von Hand unter dem Zeiger geschlossen erst nach neuem Zeigen wieder, auch durch die ausblendende Tafel hindurch, vom Schliessknopf neben der Fläche hinaus und wieder hinein offen, per Tippen; eine Fläche mit Tafel per Tastatur, Enter und Escape, nach einem Klick ohne Rahmen, für die Tastatur ihr Umriss als Strich, ohne Gelände ein gefüllter Kreis mit den Seiten nach 0111 ohne Netz und Wand, die Wand mit Bändern ab 8 px, höchstens 12, unter 1 px keine, beim Zoomen neu gerechnet und unter dem Rand; nach 0111 ändern Formen weit ausserhalb die Punkte nicht, Herauszoomen erhöht sie nie, ein grosser Kreis hat als Rand und als Fläche höchstens 2 · Umfang auf dem Schirm / ε Punkte, auf −6 nach 0123 ganz gerechnet: zweimal 1120 px gezogen bleiben alle Pfade dieselben Elemente; eine Fläche aus dem Ausschnitt ist kein Ziel, zurück wieder unter ihrem Rand und der späteren Fläche; eine gehaltene Tafel bleibt offen, wenn die Fläche beim Zoomen neu gerechnet wird; ganz verdeckt kein Ziel; Höhen nur innerhalb von `area`, jede Region einmal, eine Linie weit ausserhalb des Ausschnitts ohne Pfad, herausgezoomt mit Höhen nur aus `area`; eine Linie, die eine Region an der Ecke streift, lädt deren Höhen, auch weit herausgezoomt; der Umriss beim Tippen über den Flächen und unter den Nadeln; nach einem Mausklick auf eine Fläche mit Tafel oder nur mit Namen kein Fokusring um ihren Rahmen (Pixel an der Ecke, `outline`), ohne Tafel bleibt der Fokus bei der Karte, nach Escape aus der Tafel der Umriss als Strich ohne Kasten; Flächen nach `order` übereinander, unter den Nadeln, eine ohne Namen und Tafel lässt Klicks durch; über die Grenzen mit Meldung; die Kartenschrift in der Schrift der Karte, ein „H“ auf einer Leinwand so hoch wie `size` Blöcke, auf 96 gedeckelt, unter 8 Pixeln aus, Sperrung, Kontur, Text bleibt Text, die Führung unsichtbar; der Pfad der Schrift im iso dort, wo die Projektion ihn hinlegt, nach links umgekehrt, zu kurz verlängert, ein Punkt waagrecht, die Grundlinie eine halbe Höhe der Grossbuchstaben unter dem Pfad; die Schrift im Pane ihrer Ebene, nach deren Flächen; die Grenzfälle aus dem Format: Kontur bei `{}`, `null`, Text und `width` als Text aus, `color` als Zahl mit Vorgabe, `size` 0, −2 und `"4"` als 16, `spacing` 5 auf 1, −1 und `"0.3"` auf 0, `color` als Zahl mit Vorgabe |
| `web/tests/messung-flaechen.spec.ts` | keine Prüfung, eine Messung: läuft nur mit `MESSUNG=1`, ein Kreis mit 2000 Blöcken Radius, nur mit Rand, gefüllt und gefüllt mit Tafel und Schrift, von oben und im iso; Zeit, Heap nach der Speicherbereinigung, Spitze beim Laden, Punkte; jeder Schritt mit Frist; siehe [Flächen im Browser](../messungen/2026-10-09-flaechen-im-browser.md) |
| `web/tests/messung-ebenen.spec.ts` | keine Prüfung, eine Messung: läuft nur mit `KOPIE`, dem Ordner einer Kopie der Ebenen eines Servers ausserhalb des Repositorys; Punkte je Art in den SVG-Pfaden, JS-Heap nach der Bereinigung und lange Aufgaben beim Verschieben, weit und nah, mit und ohne eine Ebene grosser Kreise; siehe [Ebenen im weiten Blick](../messungen/2026-10-19-ebenen-im-weiten-blick.md) |
| `web/tests/messung-viele-orte.spec.ts` | keine Prüfung, eine Messung: läuft nur mit `STRESS=1`, 1000 Banner und 1000 Nadeln auf zwei Ebenen, dicht und weit, bei dpr 1 und 3, CPU 1× und 4×; Frames, lange Aufgaben, Heap, DOM-Knoten und Pixel der Leinwände beim Laden, Ziehen, Rad und Pinch; siehe [Viele Nadeln und Banner](../messungen/2026-10-24-viele-nadeln-und-banner.md) |
| `web/tests/gelaende.spec.ts` | `web/src/gelaende.ts` in Node: nach 0123 `verdeckt` mit `hoch` bitgleich zum einfachen Strahl auf Wellen mit Gipfeln, einem Loch ohne Werte und einer leeren Kante, bei `grund` −20, 63 und 120, 2:1 und genordet in allen Richtungen, verdeckt wie sichtbar je mindestens ein Zehntel; das Glätten entlang des Wegs, eine Steigung bleibt, ein Haus bis 8 Blöcke fällt heraus, ein Plateau von 20 bleibt, ein Ring über den Anfang, das Ende eines offenen Zugs ungeglättet; zug auf einer Steigung im Inneren auf seiner Höhe; ein Haus verdeckt die Linie nur kurz und lässt sie voll, ein langer Kamm macht sie gestrichelt; die Wand in Bändern, alle Ringe gleich herum, ohne Loch, wo sich Vorder- und Rückseite decken, ohne verdeckte Strecken; Abtasten an den Zellen, über 512 Zellen gedeckelt, im Rahmen nach 0111 ausserhalb nur die Ecken; `kreisSeiten` mit Pfeilhöhe unter ε und den wenigsten Seiten; `zug` mit Schirm höchstens ε vom Zug an den Zellen, auf jedem Zoom, jeder Wechsel von verdeckt bleibt, Herauszoomen nie mehr Punkte, höchstens 2 · Länge / ε und die Ecken; Kreis als Vieleck, `kreisRing` mit höchstens 512 Seiten, ohne Gelände 128, `H` bilinear und mit Ersatz leerer Zellen; verdeckt in allen vier Richtungen diagonal und genordet mit Neigung, diagonal ab der nächsten Mitte, genordet ab der übernächsten, ein Hang nur, wenn er steiler steigt als der Strahl, eine fehlende Region auf `grund`; die Sichtbarkeit der Felder in einem Durchgang gleich `verdeckt` an jeder Mitte eines Felds auf hügeligem Gelände, in jeder Richtung, dazu ein schmaler Turm zwischen zwei Mitten; das Netz auf ebenem Grund so gross wie die Fläche mal der Projektion, mit Loch, ein Umriss mit so vielen Punkten wie sein Umfang, auf unebenem Grund so gross wie die Felder einzeln projiziert; hinter einem Wall leer, davor unverändert; mit Schirm nach 0111 auf einer schiefen Ebene jeder falsch drinnen oder draussen liegende Punkt höchstens ε vom Rand der Fläche, auf Zoom 0 bis −8, über Wellen ebenso, auch für ein Quadrat mit allen Kanten auf den Linien grober Felder, Herauszoomen nie mehr Punkte, höchstens 2 · Umfang / ε und die Ecken, ausserhalb des Rahmens nichts; ein Zug auf einem Grat Punkt für Punkt auf seiner Höhe; Flächen und Züge im Rechteck beschnitten; der Pfad der Schrift über genau 32 Blöcke mittig gemittelt |
| `web/tests/ebenen.spec.ts` | die Ebenen am Demo-Kachelbaum mit Dateien und Höhen, die der Test liefert, gebaut in `web/tests/ebenen-welt.ts`: ohne `layers.json` keine Liste und bis zum Neuladen keine Nachfrage; die Liste nach `order`, bei Gleichstand nach `id`, an oder aus nach `visible`, eine verborgene Ebene lädt erst beim Einschalten, die Wahl bleibt nach dem Neuladen; nach 0113 mit ▲ und ▼ umgestellt, Liste und Panes folgen, nach dem Neuladen gleich, gemerkt unter der eigenen Wurzel, gesperrte Pfeile und der Fokus per Tastatur, „Reihe des Servers“ leert den Speicher; eine neue Ebene über der obersten mit `order` nicht höher, sonst unten, eine verschwundene ohne Zeile, nichts zurückgeschrieben; ein kaputter Eintrag gibt die Reihe des Servers, ohne `localStorage` bis zum Neuladen; aus `se`, `sw` und `nw` steht die Spitze einer Nadel auf 1 px dort, wo eine eigene Drehung und Projektion sie hinlegen, mit `y` und auf der Höhe aus `map.json`; ohne `y` aus `se` und `sw` bilinear über Höhen mit Gefälle, eine leere Zelle aus ihren Nachbarn im Umkreis von zwei Zellen, in einem gekrümmten Feld, ohne Höhen auf `seaLevel`, gegen die Regel unabhängig nachgebaut; das Schild in allen drei Grössen Pixel für Pixel gleich der Komposition aus den Bildern des Designers, ein Symbol in falscher Grösse lässt es leer und meldet es; nach 0118 eine Nadel mit `head` als Gesicht 16 × 16, je Pixel 2 Pixel des Geräts, die Mitte genau auf dem Fuss, der Name mittig darunter, die Spitze der Tafel 7 px unter dem Gesicht, mit fehlendem oder kaputtem Kopf und mit `head` in Grossbuchstaben (ohne Anfrage) die Nadel, je Kopf eine Anfrage; Nadeln, Banner und Köpfe nach 0119 auf jeder Stufe gleich gross, der Name bis 16 Blöcke je Pixel voll, darunter mit `scale` 0,5, 0,25 und 0,0625, bei 8 px deckend, bei 4 px ohne Deckung und `hidden`, beim Zoom von −7 auf −8 über mehrere Bilder ausgeblendet und sichtbar bis zuletzt, ohne neues Icon, die Variablen am Pane der Nadeln statt am Container, ein Zoom ohne neuen Wert schreibt nichts, die Tafel 7 px unter der Oberkante, Nadeln mit geradem Namen, Banner mit dem Namen im Bogen (Radius 2 · Höhe = 80, der tiefste Punkt 12 px unter dem Fuss, Sperrung 2 px, ein langer Name öffnet bis 120° und flacht dann ab), alle wie die Kartenschrift, 16 px, Farbe und Kontur der Vorgaben von `label`, ohne Kasten, die Schrift geladen ohne Kartenschrift in der Ebene; ein Banner von 32 × 64 und eines von 21 × 40 Pixel für Pixel, der Fuss bei ⌊Breite / 2⌋ auf 1 px, 33 × 64, 32 × 65, ein GIF und ein Bild ausserhalb von `images/` mit Meldung übergangen, geholt nur die erlaubten; Banner mit einem Bild holen es einmal; mit `design` in einem Baum 2:1 das Sprite des Satzes, mit `capital` das aus `krone/`, die linke obere Ecke auf Ort − `foot` (12, 49), der Bogen des Namens um den Winkel aus `satz.json` gedreht, geholt nur Sprites und `satz.json` des Satzes; ein Baum von oben nimmt `oben`, ein fehlendes Sprite fällt auf `image` zurück, ohne `image` fehlt das Banner mit Meldung; ohne `trees.json` `image` und keine Anfrage unter `banner/`; Ebenen nach `order` übereinander, auch bei `order` 2 gegen 1 und der unteren tiefer, in der Ebene die spätere oben; Aus während des Ladens zeigt nichts, ebenso eine Ebene, die während des Ladens aus `layers.json` fällt; sagt `Content-Length` mehr als die Grenze, liest sie die Datei nicht und meldet es; ein Laden, das länger dauert als bis zum nächsten Nachfragen, startet nicht neu, und die Ebene erscheint; an, aus, an lässt genau die Gruppe des letzten Einschaltens stehen, auch wenn das erste Laden zuletzt fertig wird; ändert der Betreiber `visible`, folgen die Nadeln; eine gezeigte Ebene, die `permission` bekommt, weicht, und die abgewiesene `version` holt die Karte nur einmal; ein Klick auf eine Nadel zieht den Fokus nicht in die Tafel; mit der Uhr des Tests: die Tafel nach 50 ms Zeigen über der Nadel, offen beim Wandern in sie, zu 300 ms nach dem Verlassen, kurzes Zeigen öffnet nichts, Rückkehr binnen 300 ms hält sie offen, ein Klick hält sie; eine gehaltene Tafel übersteht das Zeigen auf ein anderes Ziel, per Klick wie per Enter mit dem Fokus darin, ein Klick wechselt; Ebene aus, Tafel zu; beim Zeigen weder Verschieben der Karte noch Loslassen des festgehaltenen Blocks, gehalten verschiebt sie; ein Banner mit Tafel um seine Höhe versetzt, Enter zieht den Fokus auch in eine schon offene Tafel; bei `devicePixelRatio` 1,25, 1,5 und 2 ein Pixel des Banners 1, 2 und 2 Pixel des Geräts breit, Pixel für Pixel; ein neues `devicePixelRatio` ohne `resize` zeichnet die Icons neu; Escape und ein Klick daneben schliessen erst nur die Tafel, der festgehaltene Block bleibt; Bilder der Tafel von 512 auf 320 verkleinert und geglättet, im Verhältnis von `width` und `height`, auch wenn die Datei ein anderes hat, vergrössert um `k = round(Faktor)` mit `pixelated` (9 bleibt 9, 16 auf 32, 24 und 20 gerundet auf 32 und 16), bei `devicePixelRatio` 1,5 je Pixel der Datei 2 Pixel des Geräts, höchstens 320 breit; Tippen öffnet und hält, Tippen daneben schliesst; die Tafel als Text ohne Markup, Bilder nur unter `images/` mit `?v=`, kein `data:`, dunkel wie im Mod mit Grund, Schrift und Rahmen, ein Titel unter 3:1 aufgehellt (`#2B3A55` zu `#556177`, `#000000CC` zu `#666666CC`), ein heller unverändert, die Punkte der Wertung, eine lange Tafel scrollt, keine Verletzung der Content-Security-Policy; per Tastatur Enter, Fokus in der Tafel, Escape zurück zur Nadel, auch vom Schliessknopf, eine Nadel ohne Tafel kein Ziel; nach 30 Sekunden und bei `visibilitychange` `layers.json` mit `no-cache`, neu nur bei neuer `version`, dann auch ein neues Bild unter gleichem Namen, der Fokus in der Liste bleibt; Kennungen und Bilder gegen „Kennung“ (Grossbuchstaben, andere Endung, 65 Zeichen, `.` vorn oder hinten, Geräte von Windows, ausserhalb von `images/`) übergeht die Karte mit Meldung und holt die Bilder nicht, unbekannte Objekte übergeht sie; über 1000 Nadeln und Banner, eine Wertung über 20 Punkte, ein Bild über 512 px und eine Datei mit `permission` übergeht sie mit Meldung; eine Nadel mit Namen lädt die Kartenschrift auch ohne Banner; das Schild gleich, auch wenn `getImageData` einer Leinwand Zufall liefert; `lesePng` liest die drei Felder wie der Browser |
| `web/tests/mitspieler.spec.ts` | Erkennung per IP und Mitspieler gegen denselben nachgebauten Server (`web/tests/api-server.ts`): über die IP „Erkannt als … (über die IP)“, „Nicht du?“, kein Abmelden, Knöpfe gesperrt mit Hinweis, ein Klick schickt nichts, `403` beim Klick gibt denselben Hinweis; über IPv6 der Grund; mit `X-Heroic-Erkennen` der Tausch per `POST` ohne Cookie mit `{}`, dann `api/anmelden` mit dem Token und eine lesende Sitzung, ohne Erkennung dort der Hinweis; eine andere Adresse als `…/api/erkennen` fragt die Karte nicht; die Mitspieler alle 2 s, der Betrachter hervorgehoben, Namen nur als Text, eine Figur wandert als dasselbe Element; nach 15 s ohne neues `jetzt` weg, mit neuem wieder da, aus in der Liste keine Abrufe mehr; auch ohne `layers.json`; ein Gast fragt nur `api/ich`; nach 0114 das Gesicht Pixel für Pixel bei `devicePixelRatio` 1, 1,25 und 2, je Pixel 2, 2 und 4 Pixel des Geräts, der Betrachter mit gelbem Rahmen, ein neuer `kopf` zeichnet neu, ohne Verletzung der CSP; ein Punkt bei `kopf` ohne 64 Zeichen hex (ohne Anfrage), 404, über 16 KiB und 16 × 16; je Kopf eine Anfrage über mehrere Abrufe |
| `web/tests/aktionsebenen.spec.ts` | Anmeldung, Aktionsebenen und Knöpfe gegen einen Server unter `api/`, den der Test im Speicher nachbaut (`web/tests/api-server.ts`): ein Gast fragt beim Laden einmal `api/ich`, bekommt `204`, sieht den Hinweis zum Anmelden, keine Aktionsebene, und fragt sonst nichts unter `api/`; ohne Server, auch bei einer `index.html` mit Status 200, kein Hinweis; der Anmeldelink verlässt die Adresse, steht in keiner Anfrage und in keinem `replaceState`, geht nur im Kopf `Authorization` an `api/anmelden`, danach Name, Aktionsebene in der Liste, Abmelden; ein abgelaufener Link mit Meldung; ein Link im schon offenen Tab per `hashchange`, ohne `ich.json` beim Server nur „Angemeldet“; ein Knopf mit `aria-pressed`, beim Klick `aria-busy`, bis der neue Zustand kommt, dann zeichnet die Aktionsebene neu, ein Doppelklick ein `POST` mit genau `ebene`, `objekt`, `knopf`, der Fokus bleibt; ohne neuen Zustand nach 3 s frei mit „noch keine Antwort“, fünfmal `knoepfe.json`; ein Objekt ohne Tafel bekommt eine nur mit dem Knopf, eine `401` beim Nachfragen nimmt sie wieder; nach 0113 bleibt eine Aktionsebene, die ein Gast nicht sieht, beim Umstellen an ihrem Platz und steht angemeldet, wo sie war |
| `web/tests/test.ts` | Playwrights `test` für alle Specs: Jeder Test fällt, in dessen `page` ein Fehler unbehandelt bleibt. Seiten aus einem eigenen Kontext deckt es nicht. Eine Regel in `web/eslint.config.js` verbietet `test` aus `@playwright/test` in Specs |
| `web/tests/smoke.spec.ts` | das Frontend am Demo-Kachelbaum, dass es `map.json`, `trees.json` und Höhen mit `cache: 'no-cache'` holt, den Stand der Karte aus `Last-Modified`, darunter den Hinweis von Mojang und den Link auf `lizenzen.txt` aus dem Build mit `NOTICE` vorn, `LICENSE`, der Lizenz der Kartenschrift, jeder Abhängigkeit aus `package.json` und dem Copyright von Leaflet, den Hinweis so gross wie den Stand, dass auf einem Telefon und knapp über 600 px Breite kein Control ein anderes deckt, auch mit Koordinaten, die Koordinaten mit Maus und Touch über Höhen, die der Test liefert, mit `projection` aus `map.json`, aus jeder Richtung in Weltkoordinaten, ohne Anzeige bei unbekanntem `azimuth` oder `direction`, den Umriss nur beim Tippen, die Adresse, die der Karte folgt, ohne Einträge im Verlauf, den Knopf für die ganze Karte per Maus und Tastatur, das Kopiersymbol für `/tp` mit Maus, Tastatur und Finger samt Rückmeldung ohne Zwischenablage oder bei einem Fehler, den Sprung über einen editierten Wert mit Y aus der Höhenkarte, abgewiesene Eingaben, Abbruch per Escape und Klick daneben und das Minus auf dem Touchscreen, Ziele ab 24 px und 16 px im Feld für Finger, ohne Skin kein Tablett und nur das Bündel der Karte, auch mit quadratischem `area`, ohne Skin die Farben der UI von vor den Variablen, die Namen der Variablen in `skin-api.ts` gleich denen in `style.css`, die Grundschicht unter den feinen Kacheln: solange diese hängen, liegt sie schon überall, wo sie hinkommen, darunter (`zIndex`), drei Stufen gröber und nur für das Fenster, eine Kachel auf Stufe 1 bei zwei Stufen über der feinsten; beim Start `layers.json` und `api/ich`, bevor `map.json` da ist, je einmal; mit `?tree=` `map.json` dieses Baums, während `trees.json` noch hängt, einmal geholt, ein unbekannter Name nimmt den ersten Baum; `?tree=` mit `../x`, `..%2Fx`, `a%2F..%2F..%2Fx` oder Grossbuchstaben holt `map.json` erst nach `trees.json` und nur die des ersten Baums; Kompass und Umschalter: ohne 2D eine Liste der Bäume aus `trees.json`, die denselben Block in die Mitte setzt, `flat` als „Einfarbig“, `north-45` mit `cinematic` als „Schräg, Osten oben · Cinematic“; mit 2D und 3D nach 0121 ein Knopf „3D“ und zurück „2D“, mit dem Namen des Ziels als `title`, derselbe Block in der Mitte, `zoom` −2 von scale 4 nach 16 und zurück 0, ein einfarbiger Baum vorn in der Liste ist nicht 2D, ein alter Link mit `px` zeigt die volle Ansicht, beim Wechsel zu einem Baum mit `scale` 1 und zurück derselbe Block gleich gross, dort Zoom bis 64 Pixel je Block, bei `scale` 16 zwei Stufen über der feinsten, dass Zoomen hängende Kacheln abbricht, ohne die CSP zu verletzen, und keine abgebrochene als geladen dasteht, dass Leaflet 1.9.4 ist, dem die Unterklasse `Kacheln` folgt, und dass die Karte unter jedem Header aus `web/headers.json`, wörtlich, ohne Verletzung der Content-Security-Policy läuft |
| `web/tests/seite.spec.ts` | den Kopf der Seite und `robots.txt`, ohne `SITE_URL` am ausgelieferten Build und mit `SITE_URL=https://example.org/karte` an einem eigenen Build; dass `seite.html` alle Marker und beide Blöcke hat, mit den Namen aus dem Build, `robots.vorlage.txt` `%PFAD%`, und dass beide, nach der Regel aus 0085 unabhängig vom Build gefüllt, `index.html` und `robots.txt` Byte für Byte gleichen, ohne und mit `SITE_URL`, mit einem Marker im Titel |
| `web/skins/tablett/tests/tablett.spec.ts` | Rahmen und Tisch: für jede Kamera und Richtung die Ecken der Oberkante gegen `renderer/tests/fixtures/projektion.json`; dass nichts über den Kacheln Gelände über dem Wasserspiegel deckt, bis fast an die Bauhöhe und an jedem Rand zweier Welten, auch nicht die Kopie des Tischs, ausser den Eckstücken; dass Rahmen und Tisch den Schnitt der Welt zur Kamera ganz decken; dass `grenzen` Rahmen und Lilien genau umfasst; dass auf jedem Pfeiler seine Lilie steht, so gross wie in der Vorlage, nach dem Rahmen gemalt, vor den Kacheln; dass je Ecke ein Eckstück die Ecke der Welt 4,5·w tief deckt, vor den Kacheln, zwischen Holz und Lilien; dass das Licht der Flächen ohne Bild von oben links kommt, die linke nahe Wand in 2:1 und 8:5 rund 1,6-mal so hell wie die rechte; dass nur die fernen Seiten eine Innenseite bis zum Boden haben, hinter der Welt; dass Band, Wand, Eckstücke, die Seiten der Pfeiler zur Kamera und der Tisch ihr Bild in `bilder/` haben; dass die Gesamtansicht das Fenster zu 71 bis 100 % füllt, wo es geht zu 92,5 %, gebrochen nur, wo Leaflet die Kacheln verkleinert, und nie unter der Stufe, auf die Leaflet einpasst; dass ein Fenster ohne Fläche keine Gesamtstufe hat, statt abzubrechen; dass eine Leinwand die Pixel des Geräts hat, über 4096² Pixel einen ganzen Teil davon, nie weniger als die des Fensters; dass ihre Mitte wie in der Vorlage unter der Mitte der Karte liegt und der Rahmen nie aus dem Fenster ragt, von Telefonen bis 4K; dass im Bezugsrahmen jeder Gegenstand höchstens 3 px neben seinem Fuss in der Vorlage steht und der Tisch auf 1 px über ihr liegt, mit seinem Auslauf rundum; dass jenseits der Vorlage nur Marmor liegt, in jeder Kamera fern und nah erst der Marmor, wiederholt und im Mass des Tischs, gleich danach einmal der Tisch; dass Text aus `SKIN_TEXT_BUCH1` und `SKIN_TEXT_BUCH2` gleich nach dem Bild der Bücher in ihm steht, ohne die Texte keiner. Kameras und Einträge des Renderers nimmt es aus `web/tests/kamera.ts` |
| `web/skins/tablett/tests/bilder.spec.ts` | die Bilder im Repository, ohne das Skript: dass jedes Bild in `bilder/` genommen wird und jedes genommene dort liegt; dass Streifen und Eckstücke das Seitenverhältnis ihrer Flächen haben, Lilien, Gegenstände, Tisch und Marmor ihre Grösse aus `bilder.ts`; im Browser, dass der Marmor aus einfarbigen Blöcken von `MARMOR_PIXEL` im Quadrat in 20 Farben besteht, dass kein Block von 8 × 8 Pixeln des Marmors die Farbe des Holzes hat, die im Tisch über 1000 Blöcke finden, und dass der Tisch über der Vorlage ganz deckt und bis zur Kante seines Bilds auf nichts ausläuft |
| `web/skins/tablett/tests/marmor.spec.ts` | den Skin, wie er ausgeliefert wird, vorerst nur Marmor, im Browser an einer Welt, die kein Quadrat ist: dass die ferne Leinwand das Fenster unter den Kacheln deckt, auf jeder Stufe, ohne Glättung nur mit Farben des Marmors, solange ein Block ein Pixel deckt, sonst geglättet; dass es keine nahe Ebene gibt, nur `marmor.webp` lädt, nach der ersten Kachel, und die Konsole nichts meldet; zur UI den Kontrast nach WCAG AA für Stand, Lizenzen, die Liste der Ebenen, Koordinaten, Kompass und Knöpfe und dass kein Control ein anderes deckt, von Telefonen bis 4K |
| `web/skins/tablett/tests/karte.spec.ts` | das ganze, vertagte Tablett im Browser, am Build mit `SKIN=./skins/tablett/voll` (Projekt `tablett`): beide Ebenen unter und über den Kacheln, gemalt, ohne Klicks, die Koordinaten durch sie hindurch, sichtbar und voll deckend auf der Stufe über der Gesamtansicht und auf der feinsten, auch an der nahen Ecke, die Gesamtansicht als kleinste Stufe; dass die Leinwand das Fenster mit Überstand ist, auf der feinsten Stufe so gross wie in der Gesamtansicht; dass der Skin nach einem Zoom, einem Zug über den Überstand hinaus und einer neuen Fenstergrösse neu zeichnet, nach einem kurzen Zug nicht; dass der Skin Bilder aus `bilder/` legt, jedes geglättet ausser dem Marmor als Muster, und, kommt das Bild des Tischs beim Ziehen, erst danach malt; dass der Marmor auf jeder Stufe von der Gesamtansicht in einem kleinen Fenster bis ganz hinein ohne Glättung liegt, solange ein Block ein Pixel deckt, sonst geglättet; dass der Bildschirm bei `devicePixelRatio` 1,25 und 1,5 die Leinwände zwischen zwei Pixeln des Geräts Pixel für Pixel zeigt, um höchstens zwei Pixel versetzt; dass keine Anfrage für ein Bild des Skins vor dem Ende der ersten Kachel startet und die Leinwände einblenden; die Gesamtansicht zwischen zwei Stufen mit 92,5 %, die Leinwand Pixel auf Pixel, geglättete Kacheln und der Weg hinein und heraus; dass die Karte in einem Fenster der Grösse 0 lädt, in einem iframe, und mit der ersten Grösse die Gesamtansicht mit Kacheln zeigt, bei 800 × 600 und bei 300 × 200 unter Zoom 0; dass die Gesamtansicht Kacheln zeigt, wird das Fenster kleiner, auch unter der kleinsten Stufe aus `map.json`; dass sich die Karte hineingezoomt bis über jede Ecke von `area` ziehen lässt; dass in sieben Kameras, in der Gesamtansicht und hineingezoomt an zwei Ecken von `maxBounds`, keine Stelle von 3 × 3 Pixeln neben der Karte Grund zeigt oder durchsichtig ist; dass auf den Buchrücken der Text steht, den `web/playwright.config.ts` beim Build setzt; dass ein `area`, das kein Quadrat ist, kein Tablett zeichnet und es in der Konsole sagt; zur UI den Kontrast nach WCAG AA für Stand, Lizenzen, Koordinaten, Kompass, Knöpfe und Umschalter, den gesperrten Knopf aus Holz statt im Grau von Leaflet, den Rand aus Messing als eckigen Verlauf, per Tastatur den Fokus innen, 2 px, mit 3:1 gegen den eigenen Grund, an einem Knopf und an der Leiste, und dass die UI in der Gesamtansicht keinen Gegenstand, nicht das Pergament und kein Control ein anderes deckt, in Fenstern von Telefonen bis 4K, und im Bezugsrahmen der Zoom auf dem Marmor zwischen Pergament und Holzrand liegt |
| `web/skins/tablett/tests/auslagern.spec.ts` | dass die Karte mit einer Kopie des Skins aus einem Ordner ausserhalb des Repositorys baut, der Skin ein eigenes Stück ist und Leaflet nur im Bündel der Karte steht |
| `web/skins/tablett/tests/brett.spec.ts` | die gerenderten Bilder in Node, für alle 32 Blicke: dass der Name einer Kamera dem von `--camera` und `--direction` folgt; dass Ecken, Mitte und ein Punkt über der Karte, über `lage` gelegt, auf 10⁻⁶ px ihren Bildpunkt der Projektion treffen; dass jedes Bild die Gesamtansicht in Fenstern von Telefonen hochkant bis 21:9 und 4K deckt, bei `devicePixelRatio` 1 bis 3, mit `tests/fixtures/brett-alle.json`; dass die Gesamtansicht ein ganzes n nimmt, wo eine erlaubte Stufe zwischen 71 und 100 % eines hat, die nächste an 92,5 %, sonst die Stufe nach 0067, und unter 71 % keines |
| `web/skins/tablett/tests/gerendert.spec.ts` | den Skin mit gerenderten Bildern im Browser, gebaut mit dem Platzhalter für 2:1 aus `tests/fixtures/brett` wie ein Skin von aussen, die Seite aus dem Build ohne Server: bei `devicePixelRatio` 1 ohne ganzes n, bei 2 mit n = 3, bei 1,5 mit n = 2 und bei 2 in 1920 × 1080 unter dem Deckel, in der Gesamtansicht und eine Stufe tiefer, dass die Leinwand das Mass aus `leinwandMass` hat, die Stufe die aus `gesamtstufe` ist, beide Leinwände nur Farben des Bilds haben, 99,9 % der Stichproben genau ihr Pixel zeigen und das Bild höchstens 1 px neben der Lage aus der Projektion liegt; dass Gesamtstufe und Auflösung der Leinwände einem neuen `devicePixelRatio` ohne `resize` folgen, per CDP, mit dem `change` der Anfrage nach der Auflösung vom Test; dass das Tablett ausbleibt und die Konsole es sagt, wenn die Kamera in `brett.json` fehlt |
| `web/tests/saum.spec.ts` | die Grundschicht am Rand der Welt nach [0141](../entscheidungen/0141-grundschicht-nur-deckend.md), an einer Szene in einer Farbe, schräg wie im iso und gerade wie in 2D, Alpha wie `pyramid.rs`: ein Pixel mit Alpha 254 in der Grundschicht; nach dem Laden der Ausschnitt pixelgleich ohne Grundschicht, auch wenn `getImageData` Zufall liefert; beim Laden nur die Farbe der Welt und der Grund der Karte, keine Mischung |
| `web/tests/zwei-finger.spec.ts` | den Zoom mit zwei Fingern am Demo-Kachelbaum: über einer halben Stufe folgt die Karte den Fingern und endet auf der nächsten, hinein und hinaus; an der höchsten und tiefsten Stufe bleibt sie stehen und verrutscht um höchstens 1 px; über die Grenze hinaus hält sie genau auf ihr; Region und Nadel liegen danach zueinander wie frisch geladen. Die Finger setzt `Input.dispatchTouchEvent`, weil `Input.synthesizePinchGesture` sie weiter spreizt als `scaleFactor` |
| `web/tests/pick.spec.ts` | den Strahl: für 2:1, 8:5, 4:3, 1:1, 5:3, `top`, `top-north` und `north-45` jeder Bildpunkt eines kleinen Geländes gegen den Würfel, den das Zeichnen dort in der Reihenfolge (y, v, u) und nach der Füllregel hinterlässt; dazu die Projektion jeder Kamera und die Kantenpixel auf Oberseiten und an Wänden gegen `renderer/tests/fixtures/projektion.json` des Renderers |

Dazu stehen Unit-Tests in den Quelldateien selbst, unter `mod tests`.

## Gleich wie ein voller Lauf

Viele Tests vergleichen einen Baum mit einem vollen Lauf über dieselbe Welt,
etwa nach einem Update oder nach `--repack` (`gleiche_baeume` und
`schnappschuss` in [`renderer/tests/cli.rs`](../../renderer/tests/cli.rs)).
„Gleicht Byte für Byte einem vollen Lauf“ heisst in der Doku: in diesen
Dateien.

- **Verglichen:** jede Kachel `*.webp`, mit Relief auch die der Schicht und
  des Rests; `map.json`; die Höhen.
- **Nicht verglichen:**
  - **die Hashes** in `pixel/`, mit Relief auch in `relief/pixel/` und
    `relief/rest/pixel/`. Sie weichen schon zwischen zwei gleichen Läufen
    ab: Jeder Eintrag trägt die Zeit der letzten Änderung seiner Kachel in
    ns, siehe [Updates](../benutzung/updates.md), „Gleiche Pixel“. Die
    Einträge stehen nach ihrem Platz geordnet, die Reihenfolge der Threads
    ändert daran nichts.
  - **das Manifest:** Sein ETag ist Grösse und Zeit jeder Kachel, es weicht
    also ebenso ab, siehe [Plugin](../plugin.md), „Format“.
  - **der Stand,** `stand.bin` und `stand/`: `schnappschuss` nimmt ihn
    nicht mit.
- **`map.json` nur bei derselben Kennung:** `world` beginnt mit einem Salz,
  das jeder Baum bei seinem ersten Lauf zufällig bekommt, siehe
  [Welten und Kennung](../benutzung/welten.md), „Die Kennung“. Die Welten
  dieser Tests haben kein `level.dat` und damit `"world": null`. Zwei Bäume
  derselben echten Welt unterscheiden sich in `world`; `--repack` und
  Updates behalten das Salz ihres Baums.

## Fixtures

Das Fixture unter `renderer/tests/fixtures/` ist eine 40 KB grosse Region
mit 2×2 echten Terrain-Chunks aus der Testwelt (DataVersion 4903, 26.2).
Die Sollwerte der Tests stammen aus einem unabhängig geschriebenen
Python-Decoder, damit die Tests nicht dieselbe Annahme prüfen wie der Code.

Für das Licht liegen unter `renderer/tests/fixtures/licht/` 4×4 Chunks
der Testwelt, x und z von -18 bis -15. Ein Vanilla-Server 26.2 hat ihr
gespeichertes Licht gelöscht (`--forceUpgrade --eraseCache`), sie neu
beleuchtet und gespeichert, darüber gebaute Szenen: Tunnel mit Glowstone
hinter Platten und getöntem Glas, Löcher im Dach mit Platten und Treppe,
ein Becken mit Seelaterne und Magma, eine Fackel neben Schnee und
Ackerboden, eine Säule aus Laub. `licht_wie_im_spiel` vergleicht jede
Zelle der 2×2 Chunks in der Mitte, deren Rand von 14 Blöcken im Fixture
liegt: in jeder Section mit gespeichertem Array die Stufe darin; in einer
Section ohne Array, neben der Blöcke stehen, 0, denn dort hält das Spiel
das Licht im Speicher und lässt nur das leere Array weg
(`SerializableChunkData.copyOf`). Sections ganz ohne Speicher zählen
nicht, dort liegt keine Zelle vor einer Fläche.

Beschädigte Regionsdateien lassen sich nicht aus einer echten Welt
extrahieren. `renderer/tests/region_format.rs` baut sie deshalb zur
Laufzeit: ausgelagerte `.mcc`-Chunks, kaputte Längenfelder und
Tabelleneinträge, Paletten ohne Indexdaten, Indizes jenseits der Palette.

Für den Asset-Layer liegt unter `renderer/tests/fixtures/assets-base` und
`assets-overlay` ein kleiner, von Hand geschriebener Assetbaum. Er ist
synthetisch, bildet aber die Formen ab, die eine Bestandsaufnahme über
Vanilla 26.2 und das Pack der grossen Welt ergeben hat. Für die Blockentities
bringt er Truhe, Banner und Krug mit einem Modell nur aus der
Partikeltextur wie im Spiel und kleine, selbst gemalte Texturen unter
`textures/entity`. Der Spawner hat nur das innere, in x gespiegelte
Element von `cube_all_inner_faces` aus 26.2, einfarbig, die untere Schicht
der Mangrovenwurzeln eine eigene Farbe. Das Pack `assets-platten` zeichnet
jeden Zustand der Eichenplatte mit dem Modell der unteren, für zwei
Familien mit demselben Bild, die verschieden decken. Das Pack
`assets-wurzeln` gibt den Mangrovenwurzeln die sechs Schichten aus 26.2,
für ihre Seiten aus jeder Richtung. Das Pack `assets-wurzeln-loch` gibt
ihnen zwei Schichten wie das Modell des Spiels, oben grau mit einem Loch
von 4 × 4 Texeln, unten blau. Das Pack `assets-pflanzen` gibt dem Kreuz
`pflanze` die Textur `richtung` und der Feldfrucht `feldfrucht` die
Textur `spaerlich`, damit von oben Lage und Löcher zu sehen sind. Biome und Bannermuster für die Tests liegen
unter `renderer/tests/fixtures/data-base`.

## Welten im Speicher

`renderer/tests/metatile.rs` baut aus diesem Assetbaum ganze Welten im
Speicher und rendert sie; `renderer/tests/cli.rs` ruft dafür die echte
Binärdatei auf, weil der Weg über `--center` eine eigene Fehlerquelle ist.
`renderer/tests/tiles.rs` prüft die Naht: jede einzeln gerenderte Kachel
gegen den entsprechenden Ausschnitt eines grossen Renderings. Und
`tests/cli.rs` hält die ganze Exportkette fest, unter anderem, dass jede
Kachel einer gröberen Stufe Pixel für Pixel die Verkleinerung ihrer vier
Kinder ist.

`schneller_weg_gleicht_der_referenz` rendert eine Szene über mehrere Chunks,
Biome und Sections Byte für Byte gegen `render_area_without_culling`, die
Referenz ohne jede Abkürzung, in 2:1 bei scale 2, 6 und jedem Vielfachen
von 4 bis 32, dazu bei jeder Kamera der Invarianten. Die Projektionen
rechnet er parallel, sonst bestimmte er allein die Dauer der Suite.

## Kameras

Die Invarianten gelten für jede Kamera. `kameras()` in
`renderer/tests/metatile.rs` liefert sie: 16:9, 8:5, 4:3, 1:1 und `top`
bei scale 32, 5:3 bei scale 30, 1:1 und `top` bei scale 4 und 6, dazu sechs
Paare aus gültigem W:H und scale, gezogen mit fester Saat, damit jeder Lauf
dieselben prüft, ohne 2:1 und ohne eine Kamera zweimal. Genordet kommen
`top-north` und `north-45` je bei 16 und seinen nativen Stufen 8 und 4
dazu, `top-north` bei 6 und 24, `north-45` bei 12 und 48, und je ein
gezogener ungerader scale. Jede läuft aus der Vorgabe. Aus einer der drei
anderen Richtungen, reihum, laufen je Art die mit dem kleinsten scale und
die genordete mit ungeradem: 9:5 bei 18, 1:1, `top`, `top-north` und
`north-45` bei 4 und `top-north` bei 31. So prüft jede Invariante alle
vier Richtungen, schräg wie genordet. Die Spalten dreht `spalten_im_blick`
unabhängig von Kamera und scale, die Drehung je Kamera prüft
`gedrehte_szene_wie_aus_der_vorgabe`, siehe
[Richtungen](../renderer/richtungen.md). Das Bild ist bei
`verdecken_aendert_kein_pixel` und `schneller_weg_gleicht_der_referenz`
das Rechteck um alle Blöcke der Szene, bei jeder Kamera. Je Kamera:

| Test | Prüft |
|---|---|
| `verdecken_aendert_kein_pixel` | Verdecken ist nur eine Abkürzung |
| `schneller_weg_gleicht_der_referenz` | Kandidaten und Bitmasken gegen die Referenz |
| `kein_loch_in_deckendem_gelaende` | kein offener Pixel, auch auf Kanten, die Pixelmitten treffen |
| `hoeher_gesetzt_gleiches_bild` | dieselbe Welt 40 Blöcke höher gibt dasselbe Bild, auch von oben, wo die Referenz dasselbe Band abläuft |
| `kleine_ausschnitte_gleichen_dem_grossen_bild` | Ausschnitte von 128 Pixeln gleichen dem Bild der ganzen Szene, für 2:1 aus allen vier Richtungen, 4:3, `top`, `top-north` und `north-45` bei 16 und `north-45` bei 7, jede aus der Vorgabe und aus einer anderen Richtung, als Karte und mit Cinematic; das ganze Bild ist zweimal gleich; ein Ausschnitt liest nur die Sections und Chunks seines Bands (`y_span`) |
| `cinematic_zeichnet_dieselben_draws_wie_die_karte` | Cinematic zeichnet dieselben Draws wie die Karte, sein Licht ist durch die Lightmap gerechnet ihres, und ein Pixel ist genau da, wo die Karte einen hat; dazu 2:1 bei 4, 16 und 32 |
| `projektion_als_datei_ist_aktuell` (`renderer/tests/heights.rs`) | die Datei für das Frontend, samt Kantenpixeln |

Dazu einzeln: `von_oben_ragt_der_turm_durch_den_teppich` (`metatile.rs`),
`heights_traegt_hoehen_nach` auch für einen Baum von oben und einen in
`north-45`, `genordeter_baum_mit_azimut_und_richtung` und
`kamera_ohne_ganze_pixel_bricht_vor_der_welt_ab` (`cli.rs`). Die Ablage
unter einer Wurzel prüfen `liste_der_baeume_unter_der_wurzel`,
`alte_ablage_nennt_den_ordner`, `baum_statt_wurzel_nennt_die_wurzel`,
`eine_wurzel_eine_welt`, `kaputter_nachbar_wird_uebergangen` und
`andere_richtung_im_ordner_wird_abgelehnt` (`cli.rs`). Welche Richtungen
eine Kamera nimmt, prüfen `richtung_wird_je_kamera_geprueft` (`cli.rs`),
jede Kamera mit jeder ihrer Richtungen, und `falsche_richtung_nennt_die_vier`
(`projection.rs`), die Drehung nach der Tabelle
`richtungen_drehen_die_welt_wie_die_tabelle` (`projection.rs`). Den Lauf
mit `--direction` prüft `richtung_ist_ein_eigener_baum` aus `nw` und `sw`,
`--center` aus jeder Richtung `center_in_der_welt_aus_jeder_richtung`
(`cli.rs`). Die Tabellen der weichen Beleuchtung je Richtung prüfen
`ecken_im_blick_passen_zu_den_nachbarn` (`metatile.rs`) und
`ecken_der_seiten_im_blick` (`rasterizer.rs`), aus `nw` und `sw` mit
festen Zahlen. Cinematic prüfen ausserdem
`hdr_haelt_die_tiefe_der_vordersten_flaeche`,
`hdr_haelt_die_tiefe_des_vorderen_draws`,
`himmelslicht_der_oberwelt_in_jedem_biom` und
`wasser_spiegelt_den_himmel_des_bioms` (`metatile.rs`), mit dem Radius 2
aus `nw`, und `ein_baum_ein_look` (`cli.rs`): Ordner, `look`, `lookHash`, ein look,
den es nicht gibt, und `trees.json`. Die Werte des Looks, das Licht je
Stufe, die Umgebung, den Weissabgleich und den Himmel ohne Biom prüfen die
Unit-Tests in `look.rs` und `kino.rs` gegen Zahlen, die aus den Formeln
des Spiels, aus 0058, aus 0069 und aus 0076 gerechnet sind.

Dazu Unit-Tests in den Quelldateien: die Achse je Kamera, die Regel
„ganze Pixel“ und die genordete Projektion (`projection.rs`), Spalten,
Reihenfolge und Band für beide Azimute (`metatile.rs`), welche Flächen die
Kamera sieht (`rasterizer.rs`), Umriss, Deckung, Licht unbekannter Blöcke,
die Teile je Würfel ohne Naht und ein Modell ganz in einem fremden Würfel
(`sprites.rs`), Schalter und Meldungen (`cli.rs`). Zwei ignorierte Tests
laufen über alle Vanilla-Zustände: die Haarlinien von oben und bei
`north-45` und die Modelle, die in 2:1 ganz in einem fremden Würfel
liegen, siehe [Die Kamera](../renderer/kamera.md), „Von oben“,
„Genordet“ und „Sortiert wird nach Würfeln“.

## Mutationen

Ob ein Test eine Stelle wirklich prüft, zeigt eine Mutation: die Stelle
einzeln falsch machen, die Tests dazu laufen lassen, zurücksetzen. Fällt
kein Test, prüft ihn keiner. Mutationen bauen mit dem Profil `mutation`:
Es rechnet wie `release`, mit `codegen-units = 16` und `incremental`, und
baut nach einer Änderung neu in rund 11 statt 86 s, siehe
[Tests schneller](../messungen/2026-10-02-tests-schneller.md).

```bash
cargo nextest run --cargo-profile mutation -E 'binary(metatile)'
```

Messungen bauen weiter mit `release`.

Im Frontend stehen die Gegenproben in
[`web/tests/gegenproben.mjs`](../../web/tests/gegenproben.mjs): je eine
Stelle `alt` in `datei`, wie sie falsch aussähe, `neu`, und der Test aus
`spec` mit `titel`, der dann fallen muss. Der Läufer
[`gegenproben-laufen.mjs`](../../web/tests/gegenproben-laufen.mjs) macht
eine nach der anderen, je mit einem Lauf von Playwright im Projekt `grund`:

```bash
cd web
PW_PORT=4203 npm run gegenproben                     # alle
PW_PORT=4203 npm run gegenproben -- tafel-auf-30     # einzelne, nach name
```

- **Zurück:** Die Datei bekommt danach immer ihre Bytes zurück, auch nach
  einem Fehler oder Strg+C, und der Läufer prüft, dass sie wieder genau wie
  vorher ist. Gegen einen harten Abbruch liegen die Bytes zusätzlich in
  `web/node_modules/.gegenprobe-offen.json`; der nächste Lauf stellt sie
  zuerst her. Die Server von `vite preview` aus einem hart abgebrochenen
  Lauf können weiterlaufen und den Port belegen; dann bricht der nächste
  Lauf mit `is already used` ab, bis sie beendet sind.
- **Ergebnis:** je Gegenprobe `ROT`, gut, oder `GRÜN`, ohne Wirkung. Steht
  `alt` nicht genau einmal in der Datei, heisst sie `VERALTET`. Fällt schon der
  Build, etwa weil die Mutation eine Funktion ungenutzt lässt, heisst sie
  `BAUFEHLER`: Dann hat kein Test etwas gefunden. Bei `GRÜN`, `BAUFEHLER`
  oder `VERALTET` endet der Läufer mit 1.
- **Ohne CI:** Jede Gegenprobe baut einmal; die 58 vom 11.10. brauchten
  zusammen 1299 s.
  Wer eine Stelle ändert, die eine Gegenprobe nennt, zieht sie im selben PR
  nach.
- **Stellen in der CI:** `node tests/gegenproben-laufen.mjs --anker` prüft
  ohne Tests, dass jedes `alt` genau einmal in seiner Datei steht, und endet
  sonst mit 1. Der Job „Frontend“ führt es nach dem Lint aus. Bis zum 13.11.
  liefen 8 Gegenproben unbemerkt ins Leere.

## Goldbild

Unter `renderer/tests/fixtures/golden/` liegen Goldbilder: jede Änderung an
Projektion, Baking, Rasterizer oder Maleralgorithmus fällt damit auf.
`metatile.png` zeigt 2:1, `metatile-4x3.png`, `metatile-top.png`,
`metatile-top-north.png` und `metatile-north-45.png` die Szene aus
`common::szene` in 4:3, von oben, genordet von oben und in `north-45`,
`metatile-nw.png` dieselbe in 2:1 aus `nw` um die Treppe aus Stein,
`metatile-cinematic.png` sie mit Cinematic in 2:1 aus `se` um dieselbe
Treppe, alle bei scale 16. `metatile-wurzeln.png` zeigt die
Mangrovenwurzeln aus #243 genordet von oben bei scale 4, den Grund durch
ihre Löcher. `metatile-pflanzen-top-north.png` zeigt Bodenpflanzen auf
Gras genordet von oben bei scale 16, flach über ihrem Block, siehe
[Die Kamera](../renderer/kamera.md), „Pflanzen von oben“.
`pyramide-top-north-2px.png` und `pyramide-top-north-1px.png` zeigen die
Szene genordet von oben bei scale 4, 32 × 32 Blöcke, auf den Stufen der
Pyramide mit 2 und 1 px je Block, siehe
[Zoomstufen](../benutzung/zoomstufen.md), „1 und 2 px je Block“.
`metatile-relief-slope.png` und `metatile-relief-shadows.png` zeigen
dieselbe Szene bei scale 4 mit dem Relief von oben, siehe
[Relief von oben](../renderer/relief.md); sie schützen
`ZEICHENSTAND_RELIEF`.
`metatile-flat.png` zeigt die ganze Szene in der einfarbigen
Ansicht von `--flat`, `top-north` bei scale 1, 32 × 32 Pixel, siehe
[Die einfarbige Ansicht](../renderer/einfarbig.md). Der Test vergleicht alle, schreibt zu jedem
abweichenden das Ist-Bild daneben, als `<name>-ist.png`, und fällt erst
dann; in CI liegen sie als Artefakt am fehlgeschlagenen Lauf. Neu erzeugen nach einer gewollten Änderung: Skill
[`goldbild-erneuern`](../../skills/goldbild-erneuern/SKILL.md).

Die Goldbilder der Banner ohne Welt liegen getrennt unter
`renderer/tests/fixtures/golden-banner/`: `banner-2x1.png` und
`banner-north-45.png` mit einer Lage, `banner-2x1-krone.png` und
`banner-north-45-krone.png` dasselbe mit Krone, `banner-16-lagen.png` in
2:1 mit 16.
An ihnen hängt `BANNERSTAND`, nicht der Zeichenstand eines Looks; neu
erzeugen mit `UPDATE_GOLDEN=1 cargo test --test banner`.

An den Goldbildern hängt der Zeichenstand:
`zeichenstand_folgt_den_goldbildern` in
[`renderer/src/render/stand.rs`](../../renderer/src/render/stand.rs) hält
FNV-1a über alle in `GOLDBILDER` fest und fällt, sobald sich eines ändert,
siehe [0098](../entscheidungen/0098-der-zeichenstand-statt-des-builds.md).

## Testhaken

Umgebungsvariablen, mit denen Tests einen Lauf an einer Stelle scheitern
lassen; ohne sie läuft der Renderer, wie er ist.

| Variable | Wirkung | Test |
|---|---|---|
| `HEROIC_ABBRUCH=vor-pyramide` | bricht nach der Basis ab, bevor die Pyramide von der Platte entsteht | `update_nach_abbruch_gleicht_einem_vollen_lauf` |
| `HEROIC_ABBRUCH=basis-N` | bricht nach N neu geschriebenen Basiskacheln ab | ebenda |
| `HEROIC_ABBRUCH=umpacken-N` | bricht `--repack` und `--compact-tree` nach N neu gepackten Kacheln ab, mitten in einem Block | `umpacken_nach_abbruch` |
| `HEROIC_ABBRUCH=stand-haelfte` | bricht am Ende ab, wenn die Hälfte der geänderten Regionen in `stand/` liegt, vor dem Kopf | `stand_je_region_nach_abbruch` |
| `HEROIC_GPU_GRENZE` | lässt die Karte schon beim Anlegen des Zeichners an einer Grenze in Bytes scheitern | `versagende_karte_steht_einmal_im_log` |

## GPU-Tests

Die Tests, die eine Karte brauchen, überspringen sich ohne Karte und sagen
es. In der CI laufen sie auf Software-Adaptern, und dort ist ein fehlender
Adapter ein Fehler, siehe [Grafikkarte](../benutzung/grafikkarte.md),
„Adapter und Backends“.

**Ein Prozess je Test.** Die GPU-Tests laufen nur mit nextest, auch in der
Coverage, siehe [0144](../entscheidungen/0144-coverage-mit-nextest.md). Mit
`cargo test` oder `cargo llvm-cov` ohne `nextest` laufen sie als Threads in
einem Prozess. Dann stürzt der Vulkan-Loader unter lavapipe ab (SIGSEGV):

- Ein Thread legt ein Gerät an (`vkCreateDevice`), während ein anderer
  ein Objekt benennt (`vkSetDebugUtilsObjectNameEXT`) oder die Adapter
  aufzählt (`vkEnumeratePhysicalDevices`).
- `tests/gpu.rs`, je 40 Läufe unter Ubuntu in der CI, Stand 16.11.2026:

  | Wie | Abstürze |
  |---|---|
  | unter gdb, 6 Threads, instrumentiert | 31 |
  | unter gdb, 6 Threads, nicht instrumentiert | 28 |
  | unter gdb, 1 Thread, instrumentiert | 0 |
  | unter gdb, 6 Threads, instrumentiert, Instanz ohne `InstanceFlags::DEBUG` | 2 |
  | unter gdb, nur Vulkan, instrumentiert, Instanz ohne `InstanceFlags::DEBUG` | 1 |
  | `cargo llvm-cov`, wie die Coverage vor 0144 | 9 |
  | `cargo llvm-cov nextest`, wie die Coverage seit 0144 | 0 |

- Der Renderer öffnet in einem Lauf nur ein Gerät. Im Betrieb tritt der
  Wettlauf darum nicht auf.

## Sollwerte aus dem Spiel

Ein Test, der Verhalten des Spiels festschreibt, nennt die Herkunft des
Werts in einem Satz. Wie man den Beleg holt: Skill
[`spielverhalten-belegen`](../../skills/spielverhalten-belegen/SKILL.md).
Wo eine Rechnung zu viele Fälle hat, um sie von Hand nachzurechnen, gibt
ein kleines Java-Programm die Werte aus den Klassen des Spiels selbst aus:
für Biomzoom, Seed und Sumpfrauschen
[`renderer/src/world/Biomwerte.java`](../../renderer/src/world/Biomwerte.java),
siehe [Biomfarben](../renderer/biomfarben.md), „Belege“.

## Tests mit den Vanilla-Assets

Die CI hat keine Vanilla-Assets. Ein Test, der sie braucht, trägt
`#[ignore]` und liest ihre Wurzeln aus der Umgebung:
`toenungskarte_an_allen_vanilla_bloecken` in `sprites.rs` prüft die
Tönungskarte an allen Blöcken, die gefärbt oder geflutet sein können, mit
den Wurzeln wie `--assets` als Pfadliste in `ASSETS`. Der Aufruf steht am
Test, das Ergebnis in [Biomfarben](../renderer/biomfarben.md), „Tönung beim
Zeichnen“.

`kennzahlen_der_ansichten` in `renderer/tests/kennzahlen.rs` braucht dazu
die Testwelt: Er rendert die 24 Ansichten, an denen 0058 abgestimmt ist,
und schreibt je Pixel die Masken für die Kennzahlen des Looks. Aufruf und
Ergebnis in [Look am Renderer](../messungen/2026-10-03-look-am-renderer.md).
`bilder_zu_cinematic` in derselben Datei rendert die Bilder des Renderers
in [Cinematic](../renderer/cinematic.md) nach `BILDER_AUS`; es ruft der
Skill [`doku-bilder-rendern`](../../skills/doku-bilder-rendern/SKILL.md).

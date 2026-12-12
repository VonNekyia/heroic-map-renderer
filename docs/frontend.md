---
title: Frontend
description: Das Leaflet-Frontend - wie es die Kacheln ausliefert, einem laufenden Render zusieht, map.json in ein Koordinatensystem übersetzt, die Koordinaten des Blocks unter Maus und Finger zeigt als /tp kopiert und per Eingabe dorthin springt, zwischen Ansichten umschaltet, mit einem Knopf die ganze Karte zeigt, den Stand der Karte nennt, Ebenen mit Nadeln, Bannern, Infotafel, Regionen, Kreisen, Linien und Kartenschrift zeigt, einen Spieler per Link aus dem Spiel anmeldet oder über die IP erkennt und ihm Aktionsebenen, Knöpfe und seine Mitspieler zeigt, den Hinweis von Mojang zeigt und die Lizenzen verlinkt, wie es einen Skin beim Build einbindet, wie es mit Adresse, Titel und Vorschaubild für Suchmaschinen und geteilte Links gebaut und unter welchen Headern, auch für den Cache, es ausgeliefert wird und warum es nicht mehr tut.
code:
  - web/src/main.ts
  - web/src/ebenen.ts
  - web/src/konto.ts
  - web/src/ebenen
  - web/src/formen.ts
  - web/src/gelaende.ts
  - web/src/pruefen.ts
  - web/src/schrift.ts
  - web/src/hoehen.ts
  - web/src/png.ts
  - web/src/pick.ts
  - web/src/skin-api.ts
  - web/src/skin-modul.d.ts
  - web/eslint.config.js
  - web/tsconfig.json
  - web/playwright.config.ts
  - web/src/style.css
  - web/index.html
  - web/vite.config.ts
  - web/headers.json
  - web/package.json
  - web/public/tiles-demo
  - web/public/vorschau.jpg
  - web/public/favicon.png
  - web/public/apple-touch-icon.png
---

# Frontend

Das Frontend ist eine Seite mit Vite, TypeScript und Leaflet
([`web/src/main.ts`](../web/src/main.ts)). Es liest `map.json`, baut daraus
ein Koordinatensystem, in dem eine Karteneinheit ein Pixel der feinsten
Stufe ist, und zeigt die fertigen Kacheln, dazu Ebenen, wenn das Plugin
sie schreibt, siehe „Ebenen“; keine Spieler. Der Browser bekommt fertige
Bilder und ein Koordinatensystem, dazu die Höhen, aus denen er die
Koordinaten unter Maus und Finger und die Lage der Nadeln rechnet.

![Frontend](bilder/frontend.png)

## Ansehen

```bash
cargo run --release --manifest-path renderer/Cargo.toml -- --world ./world --assets ./vanilla-assets --assets ./assets --data ./vanilla-data --tiles web/public/tiles
cd web && npm install && npm run dev
```

Der Renderer schreibt die Kacheln direkt dorthin, wo der Devserver sie
ausliefert; damit braucht das Frontend keine Konfiguration, siehe
[0006](entscheidungen/0006-kacheln-unter-web-public.md). `npm run build`
legt die Seite unter `web/dist` ab, ohne `public/tiles`: dort liegt oft ein
Link auf Hunderte Gigabyte, und Vite folgte ihm beim Kopieren, auch unter
`npm test`. Wohin die Kacheln beim Ausliefern gehören, steht unter
„Ausliefern“.

Ohne echte Kacheln zeigt `http://localhost:5173/?tiles=/tiles-demo` einen
kleinen Kachelbaum, der mit im Repository liegt, 7 Dateien, 6,6 kB. Er ist
zugleich das Fixture des Smoke-Tests.

## Laden

Beim Öffnen holt die Seite, was nicht aufeinander wartet, zugleich
([`main.ts`](../web/src/main.ts), `start`):

- **Gleich zu Beginn:** `trees.json`, `layers.json` und, ohne Anmelde-Token,
  `api/ich` (`ebenenVorab` in [`ebenen.ts`](../web/src/ebenen.ts)). Die
  Ebenen nehmen die Liste und die erste Antwort von `api/ich` von dort, statt
  sie nach dem Aufbau der Karte noch einmal zu fragen. Mit Token fragt die
  Seite `api/ich` erst nach dem Anmelden.
- **Mit `?tree=`** geht `map.json` dieses Baums mit `trees.json` los, aber
  nur, wenn der Name die Form eines Baums hat, `^[a-z0-9-]{1,64}$`
  (`BAUM_NAME`); ein Link kann alles enthalten. Nennt die Liste den Baum,
  nimmt die Karte diese Antwort, sonst holt sie den ersten Baum wie bisher.
- **Danach** in dieser Reihe: `map.json`, die Karte, dann je Ebene ihre Datei,
  bei Bannern mit Entwurf `satz.json` und die Sprites, und die Kartenschrift.
- **`satz.json` mit der Datei:** Trägt der Eintrag in `layers.json`
  `designs: true`, geht `satz.json` zugleich mit der Datei der Ebene los,
  bei einer Aktionsebene nach ihrer Antwort aus `api/` (`satzVorab` in
  `ladeEbene`). Nennt die Datei dann doch keinen Entwurf, bleibt die Antwort
  ungenutzt. Ohne das Feld wie bisher erst nach der Datei. Siehe
  [Ebenen](benutzung/ebenen.md), „Liste der Ebenen“; gemessen in
  [satz.json mit der Datei](messungen/2026-10-24-satz-mit-der-datei.md):
  das erste Banner eine Umlaufzeit früher.
- **Gemessen** in [Start der Webkarte](messungen/2026-10-24-start-der-webkarte.md):
  bei 150 ms Umlaufzeit kommt das erste Objekt einer Ebene 330 ms früher, mit
  `?tree=` 530 ms früher, die erste Kachel mit `?tree=` 180 ms früher.

## Einem Render zusehen

Wer einem langen Render zusehen will, legt die Kacheln woanders ab und
setzt einen Link auf die Wurzel von `--tiles`, nicht auf einen Baum darin,
sonst lägen `trees.json` und `../heights` ausserhalb: unter Windows
`mklink /J web\public\tiles <wurzel>`, sonst
`ln -s /pfad/zur/wurzel web/public/tiles`. Findet Vite unter `public/`
einen Link, fragt es bei jeder Anfrage die Platte und liefert auch Kacheln
aus, die nach seinem Start entstanden sind, etwa durch `--pyramid`, siehe
[Pyramide und Fortsetzen](benutzung/pyramide-und-resume.md). Aus einem
echten Verzeichnis dort liefert es nur, was beim Start dalag, bis zum
nächsten Neustart. Neue Dateien meldet ihm sonst sein Watcher, und den hat
`vite.config.ts` von den Kacheln abgekoppelt: er beobachtete jede der
Millionen Dateien und verbrannte Kerne, die der Render braucht.

Die gröberen Stufen baut dabei `--pyramid` nach, wiederholt und nach dem
Ende des Renders ein letztes Mal, siehe
[Pyramide und Fortsetzen](benutzung/pyramide-und-resume.md), „Pyramide
nachbauen, Karte während des Renders ansehen“.

## Das Koordinatensystem

Das Frontend liest `map.json` und baut daraus ein Koordinatensystem, in dem
eine Karteneinheit ein Pixel der feinsten Stufe ist. Leaflets `CRS.Simple`
rechnet mit `2^zoom`; hier bekommt stattdessen die feinste Stufe den Faktor
1, siehe
[0007](entscheidungen/0007-karteneinheit-ist-ein-pixel-der-basis.md):

```ts
scale: (zoom: number) => 2 ** (zoom - info.maxZoom),
zoom: (scale: number) => Math.log2(scale) + info.maxZoom,
```

Gespiegelt wird nicht: `screen_y` des Renderers zeigt schon nach unten.
Negative Kachelkoordinaten sind damit kein Sonderfall. Die Felder von
`map.json` stehen in [map.json](benutzung/map-json.md).

## Zoom über und unter den Kacheln

Über die feinste gerenderte Stufe hinaus sind weitere Zoomstufen erlaubt,
mindestens zwei und so viele, dass ein Block 64 Pixel breit werden kann:
`max(2, ⌈log2(64 / scale)⌉)`, `extraZoom` in `main.ts`. Ab `scale` 16 sind
es zwei, bei einem einfarbigen Baum mit `scale` 1 sechs. Dort vergrössert
Leaflet nur noch die vorhandenen Kacheln (`maxNativeZoom`), und
`image-rendering: pixelated` hält die Pixelkunst scharf, statt sie zu
verwischen.

Nach unten geht es unter Zoom 0, wenn die ganze Karte dort nicht ins
Fenster passt, etwa nachdem die Welt gewachsen ist. Dann verkleinert
Leaflet die Kacheln von Zoom 0 (`minNativeZoom`), bis alles zu sehen ist.
Die Untergrenze setzt die Karte; die Ebene der Kacheln hat keine eigene
(`minZoom` −∞). So zeigt sie auch Kacheln, wenn ein Skin die Untergrenze
senkt, weil das Fenster kleiner wird.

Unter + und − steht ein dritter Knopf ⌂, `aria-label` „Ganze Karte“: Er
passt die ganze Karte ins Fenster ein, wie beim Laden ohne `at`. Er ist ein
Link wie die beiden darüber, also per Tastatur erreichbar. Die Adresse
folgt wie nach jeder Bewegung, siehe „Ansichten und Kompass“.

`bounds` auf der Kachelebene hält Leaflet davon ab, beim Herumziehen
Kacheln anzufragen, die es nicht gibt. Innerhalb der Grenzen sind einzelne
404 möglich: der Vorlauf kennt nur die Hüllkästen der Blockspalten. Leaflet
lässt solche Kacheln leer.

## Zoom mit dem Rad

Das Rad zoomt mit Leaflets `scrollWheelZoom` und seinen Vorgaben, siehe
[0140](entscheidungen/0140-rad-von-leaflet.md). Die eigene Logik aus
[0135](entscheidungen/0135-eigener-handler-fuer-das-rad.md) und
[0136](entscheidungen/0136-rad-spielt-nichts-nach.md) ist abgelöst.

- **Leaflets Regel:** Es sammelt die Pixel eines Rads 40 ms
  (`wheelDebounceTime`) und zoomt dann um den Zeiger, 60 Pixel nach
  `L.DomEvent.getWheelDelta` sind etwa eine Stufe (`wheelPxPerZoomLevel`). Eine
  angefangene Stufe rundet es auf; was in einer Animation kommt, geht verloren.
- **Kein Springen beim nächsten Zoom:** Nach jedem `zoomend` liest ein
  Microtask den Stil der SVGs der Formen, nach `moveend`. So beginnt der
  Übergang eines Zooms, der im Bild danach startet, beim Massstab 1, gleich wer
  ihn startet. Siehe [0140](entscheidungen/0140-rad-von-leaflet.md),
  „Entscheidung“.
- Was ein echtes Rad oder Touchpad je Raste meldet, ist nicht gemessen; die
  Tests erzeugen ihre Ereignisse selbst.

## Zoom mit zwei Fingern

Der Zoom mit zwei Fingern ist Leaflets `touchZoom`. Solange die Finger
liegen, folgt die Karte ihnen stufenlos; beim Loslassen rundet Leaflet auf
eine ganze Stufe (`zoomSnap` 1).

- **An der höchsten und der tiefsten Stufe bleibt die Karte stehen**
  (`bounceAtZoomLimits: false` in [`main.ts`](../web/src/main.ts)). Mit
  Leaflets Vorgabe folgte sie den Fingern darüber hinaus, federte beim
  Loslassen zurück und verrutschte dabei zur Seite.
- **Bekannte Lücke:** Wer um weniger als eine halbe Stufe spreizt oder
  kneift, landet wieder auf der Stufe vom Anfang. Beim Runden behält Leaflet
  ausserdem die Mitte der ungerundeten Stufe. Liegen die Finger neben der
  Mitte des Fensters, steht der Punkt unter ihnen danach woanders. Der Weg
  dafür ist offen, siehe
  [#462](https://github.com/VonNekyia/heroic-map-renderer/issues/462).
- **Formen und Nadeln** liegen nach der Geste zueinander wie frisch geladen.
  Das ist im Test belegt; [0137](entscheidungen/0137-pfade-erst-nach-dem-zoom.md)
  hatte es nur am Code von Leaflet gelesen.
- Die Tests setzen die Finger in Chromium selbst. Ein echtes Telefon ist nicht
  geprüft.

## Grundschicht

Unter den Kacheln liegt eine zweite Ebene derselben Kacheln, drei Stufen
gröber (`GRUND` in [`main.ts`](../web/src/main.ts)), nur für das Fenster.
Sie steht da, solange die feinen Kacheln nach dem Ziehen oder Zoomen noch
laden; statt des Grunds der Karte sieht man dort die Gegend unscharf.

- **Wie:** dieselbe Unterklasse `Kacheln` mit Leaflets eigenen Optionen:
  `tileSize` mal 8, `zoomOffset` −3 und beide Native-Stufen um 3 höher.
- **`_clampZoom` bleibt, wie es ist:** Leaflets `_update` ruft es für eine
  schon begrenzte Stufe noch einmal auf. Eine Überschreibung, die dabei
  wieder abzieht, läuft bei jedem Sprung ab zwei Stufen ohne Ende, und danach
  lädt die Karte nichts mehr.
- **Übereinander:** die Grundschicht mit `zIndex` 0 und der Klasse
  `grund`, die feinen Kacheln mit `zIndex` 1 und `kacheln`, beide im
  `tilePane`. Tests greifen die feinen über `.kacheln`.
- **Kosten und Gewinn**, gemessen in
  [Grundschicht](messungen/2026-10-24-grundschicht.md): eine grobe Kachel
  deckt 8 × 8 feine. Für +3–15 % Bytes fällt das Schwarz beim
  Hineinzoomen weg, beim Ziehen sinkt es von 8–9 % auf 2–5 % des Fensters,
  und das volle Bild nach dem Laden kommt 37–45 % früher. Ein Ring von
  einer Kachel nähme den Rest, kostete aber +26–53 %. Wo die Pyramide
  endet, laden beide dieselbe Stufe, und der Browser holt sie einmal. Beim
  Zeichnen zeigen Kacheln von 2048 px gegenüber `scale(8)` unter
  Software-Raster keinen Unterschied über die Streuung, siehe
  [Grundschicht beim Zeichnen](messungen/2026-11-04-grundschicht-zeichnen.md).
- **Nur deckende Pixel:** Die Grundschicht zeigt Leinwände, `Grund` in
  `main.ts`. Einmal nach dem Laden malt `nurDeckend` das Bild darauf und
  dann die Leinwand zwölfmal mit `destination-in` auf sich selbst; so wird
  jedes Alpha unter 255 zu 0, ohne die Pixel zurückzulesen. Sonst ragten am
  Rand der Welt halb gedeckte Pixel als Saum unter den feinen Kacheln
  heraus. Beim Laden endet die Grundschicht dort bis zu einem groben Pixel
  innerhalb der Kante; mitten in der Welt bleibt sie unverändert. Siehe
  [0141](entscheidungen/0141-grundschicht-nur-deckend.md).
- **Kein Rand:** Weder die Grundschicht noch die feinen Kacheln laden über
  das Fenster hinaus. Ein Rand der feinen Kacheln ist gemessen und
  verworfen: Bei 10 Mbit/s nimmt er den sichtbaren die Bandbreite, und er
  kostet +60 % Bytes; siehe [Rand der feinen Kacheln](versuche/rand-feiner-kacheln.md).
- **Keine eigene Warteschlange:** Die Kacheln fragt Leaflet an wie immer.
  Eine Warteschlange mit Vorrang der Grundschicht ist gemessen und
  verworfen: Über HTTP/1.1 hält Chromium die Anfragen selbst zurück, und
  eine eigene kostet Bytes oder Verbindungen; siehe
  [Warteschlange der Kacheln](versuche/warteschlange-der-kacheln.md).

## Leinwände

Die Karte liest keine Leinwand zurück, nie `getImageData` auf einer
sichtbaren Leinwand und `putImageData` mit dem Gelesenen. Mit Schutz vor
Fingerabdrücken liefert der Browser dabei Zufall oder Rauschen, ohne zu
werfen; Grund und Quellen in
[0141](entscheidungen/0141-grundschicht-nur-deckend.md), „Kein
Zurücklesen“. Schreiben selbst gerechneter Pixel ist unbedenklich.

- **Grundschicht:** malt sich zwölfmal mit `destination-in` auf sich selbst,
  siehe „Grundschicht“.
- **Feld der Nadel:** `lesePng` in [`png.ts`](../web/src/png.ts) liest die
  Pixel des Felds aus dem PNG, nur RGBA mit 8 Bit ohne Interlace, ohne
  Prüfsummen; was anders ist oder nicht zu `SCHILDE` passt, wirft mit dem
  Dateinamen. Darauf rechnet `zeichneNadel` das Feld mal `color` wie in
  [Ebenen](benutzung/ebenen.md), „Nadel“, und schreibt es mit
  `putImageData`. Die drei Felder nutzen die Zeilenfilter 0, 1, 2 und 4.

## Koordinaten

Unten links steht, welcher Block unter Maus oder Finger zu sehen ist,
`X 35  Y 5  Z -15`, auf wenige Blöcke genau; das Symbol daneben kopiert
`/tp`, siehe „Koordinaten kopieren“, und ein Klick auf einen Wert springt
zu einer Eingabe, siehe „Zu Koordinaten springen“. Dazu zeichnet die Karte
seinen
Umriss wie den Auswahlrahmen im Spiel, aber nur beim Tippen mit Finger
oder Stift; mit der Maus zeigt der Zeiger selbst, wohin man zielt, und die
Anzeige genügt, siehe
[0049](entscheidungen/0049-umriss-nur-ohne-zeiger.md). Über Wasser nennt
die Anzeige die Oberfläche, die man sieht; das Spiel zielt dort auf den
Grund. Ohne `heights` in `map.json` gibt es keine Anzeige, ohne Meldung:
Ein Baum ohne Höhen ist kein Fehler. Steht `heights` da, aber ohne
brauchbare `heightsCell`, `minY` und `maxY`, gibt es ebenso keine Anzeige,
und die Konsole sagt, was fehlt. Die Karte lädt in beiden Fällen. Fehlt nur die Höhenkarte einer Region (404
oder eine HTML-Seite statt der Datei), steht dort `X –  Y –  Z –`.

Ein Bildpunkt allein verrät den Block nicht: Die Projektion wirft die
Blickachse der Kamera auf einen Punkt, diagonal (b, 2a, b), genordet
(0, a, b), siehe
[Die Kamera](renderer/kamera.md), „Projektion“. Die Zahlen h, a und b
liest das Frontend aus `projection` in `map.json`, siehe
[map.json](benutzung/map-json.md), „Kamera und Projektion“; fehlt sie,
rechnet es 2:1 aus `scale`. Kennt es `azimuth` oder `direction` nicht,
alles ausser `diagonal` mit `se`, `sw`, `nw`, `ne` und `north` mit `s`,
`w`, `n`, `e`, oder sind `u` und `v` keine ganzen Zahlen ab 1 oder `y`
keine ganze Zahl ab 0, zeigt es keine Koordinaten, und die Konsole nennt
den Grund. Ohne Projektion fehlen auch Kompass, Ebenen und Skin, und
`at` in der Adresse springt nicht: Alle vier rechnen mit ihr. Die Kacheln
zeigt die Karte trotzdem.
[`web/src/pick.ts`](../web/src/pick.ts) geht deshalb den Strahl durch die
Mitte des Pixels ab, wo auch der Renderer abtastet:

1. `strahl` zählt die Würfel von vorn nach hinten auf, von `maxY` bis
   `minY`, als Gang durch das Würfelgitter: bei 2:1 drei je Schicht, rund
   1150 über die ganze Bauhöhe, bei steileren Kameras weniger, von oben
   einen je Schicht. Genordet bleibt x je Pixel fest, nur z wandert, bei
   `north-45` zwei Würfel je Schicht.
   - Gerechnet wird ganzzahlig, damit eine Pixelmitte auf einer Blockkante
     genau dort liegt; das kommt bei 1:1, `top` und etwa 5:3 vor, genordet
     nie.
   - Dort gilt die Füllregel des Renderers: Der Pixel gehört der Fläche
     rechts der Kante, siehe [Rastern ohne Nähte](renderer/naehte.md),
     „Füllregel“. `strahl` rückt die Mitte dafür um ein unendlich kleines
     Stück nach rechts.
2. `pick` nimmt den ersten, dessen Zelle bis zu ihm hinauf gefüllt ist:
   `y` ≤ Höhe der Zelle.
3. Die Höhe steht je Zelle aus `heightsCell` × `heightsCell` Spalten, heute
   4 × 4, in den Höhenkarten des Renderers, eine Datei je Region, siehe
   [map.json](benutzung/map-json.md), „Höhen“. Das Frontend lädt nur die
   Regionen, durch die ein Strahl geht oder unter denen eine Nadel steht,
   und hält höchstens 64 davon, bei 4 × 4 zusammen 2 MiB
   ([`web/src/hoehen.ts`](../web/src/hoehen.ts)).

Aus einer anderen Richtung als `se` oder `s` rechnet `strahl` im Blick:
Die Welt ist dort k Vierteldrehungen gedreht, k aus der Reihenfolge
`se`, `sw`, `nw`, `ne`, genordet `s`, `w`, `n`, `e`, wie in
[map.json](benutzung/map-json.md), „Kamera und Projektion“. Höhen und Anzeige
sind in Weltkoordinaten; `inDieWelt` dreht jeden Block des Strahls
zurück, bevor er seine Höhe nachschlägt, `inDenBlick` dreht hin.

Warum der Strahl gegen Höhen läuft, siehe
[0035](entscheidungen/0035-koordinaten-aus-hoehenkarten.md); warum durch
das Würfelgitter und mit den Zahlen aus `map.json`, siehe
[0051](entscheidungen/0051-kameras-und-richtungen.md), „Strahl im
Frontend“; woher die Höhen
kommen, warum je 4 × 4 Spalten und warum über Wasser die Oberfläche, siehe
[0036](entscheidungen/0036-hoehen-aus-der-heightmap.md).

## Koordinaten kopieren

Rechts neben der Anzeige steht ein Knopf mit einem Kopiersymbol, für
Screenreader „/tp kopieren“, per Tastatur erreichbar. Er kopiert
`/tp X Y Z` für den gezeigten Block, zum Einfügen im Spiel.

- **Y ist einen Block höher** als der gezeigte, sonst stünde man im Block.
  x und z rückt das Spiel selbst auf die Mitte des Blocks: `TeleportCommand`
  nimmt `Vec3Argument.vec3()`, und `WorldCoordinate.parseDouble` zählt zu
  einer ganzen Zahl ohne Punkt 0,5 dazu, für x und z, nicht für y
  (`WorldCoordinates.parseDouble`; Client 26.2, per javap). Aus
  `X 35  Y 5  Z -15` wird `/tp 35 6 -15`, man steht bei (35,5; 6; −15,5)
  mitten auf dem Block.
- **Mit der Maus** hält ein Klick auf die Karte den Block fest. Sonst
  zeigte die Anzeige auf dem Weg zum Knopf jeden Block, über den die Maus
  fährt. Die Anzeige trägt dann einen Rahmen; einen Umriss gibt es mit der
  Maus weiter nicht, siehe
  [0049](entscheidungen/0049-umriss-nur-ohne-zeiger.md). Los lässt sie,
  sobald sich die Karte bewegt, bei Escape oder mit dem nächsten Klick auf
  einen anderen Block. Ist eine Tafel offen, schliessen Escape und Klick
  erst sie, siehe „Ebenen“.
- **Mit Finger oder Stift** bleibt der getippte Block ohnehin stehen: auf
  den Block tippen, dann auf das Symbol.
- **In der Leiste** aus Anzeige, Knopf und Rückmeldung verschiebt Ziehen
  die Karte nicht, und die Maus darüber ändert die Anzeige nicht. Endet ein
  Druck aus der Leiste über der Karte, wählt das keinen Block.
- **Rückmeldung** zwei Sekunden lang neben dem Knopf, als `role="status"`,
  damit Screenreader sie sagen:

  | Fall | Text |
  |---|---|
  | kopiert | `Kopiert: /tp 35 6 -15` |
  | noch kein Block gewählt | `Erst einen Block wählen` |
  | keine Zwischenablage: Die gibt es nur im sicheren Kontext, unter HTTPS oder auf `localhost` | `Kopieren geht nur über HTTPS` |
  | der Browser verweigert das Schreiben | `Kopieren fehlgeschlagen` |

## Zu Koordinaten springen

Jeder Wert der Anzeige ist ein Knopf. Ein Klick oder Tippen, per Tastatur
Enter, macht ihn zu einem Eingabefeld; Enter springt dorthin.

- **Die anderen beiden Werte** bleiben, wie sie beim Klick standen. Während
  des Eintrags folgt die Anzeige keinem Zeiger. Zeigt sie noch keinen
  Block, gilt der in der Mitte der Karte.
- **Y:** Ändert sich X oder Z, kommt Y aus der Höhenkarte, die Oberfläche
  dort; sonst läge die Mitte in der Schrägsicht neben dem Block. Ohne Höhe
  dort bleibt Y. Wird Y selbst geändert, gilt es.
- **Der Sprung** setzt die Mitte der Oberseite des Blocks in die Mitte der
  Karte, auf derselben Stufe, wie `at` in der Adresse. Danach hält die
  Anzeige den Block wie nach einem Klick. Die Adresse folgt wie nach jeder
  Bewegung, mit dem Block, den die Mitte dann zeigt; liegt ein Y in der
  Luft oder im Boden, ist das der Block, den man dort sieht.
- **Abbrechen:** Escape oder ein Klick daneben. Escape lässt dabei einen
  gehaltenen Block gehalten. Das gilt auch, während die Höhenkarte für den
  Sprung noch lädt: Dann springt die Karte nicht mehr, und ein zweites
  Enter springt nicht noch einmal.
- **Abgewiesen** werden Eingaben, die keine ganze Zahl sind, X oder Z über
  ±30 000 000 (die Weltgrenze des Spiels) und Y ausserhalb von `minY` bis
  `maxY`. Das Feld wird rot, trägt `aria-invalid`, die Rückmeldung nennt den
  Grund, und es bleibt offen.
- **Auf dem Handy:** Das Feld ist `type="text"` ohne `inputmode`. Mit
  `inputmode="numeric"` fehlt auf vielen Tastaturen das Minus, auch
  `decimal` bietet es nicht überall.
- **Für Finger grösser:** Ist der Hauptzeiger grob (`pointer: coarse`),
  hat die ganze Leiste 16 px Schrift und doppelte Zeilenhöhe. Werte und
  Kopiersymbol sind dann mindestens 32 px gross, auch ein Wert, der nur „–“
  zeigt; WCAG 2.5.8 verlangt 24 px. Und iOS vergrössert beim Fokus nicht die
  Seite, das tut es bei Feldern unter 16 px Schrift. Am Desktop bleibt die
  Leiste bei 12 px. Gefragt wird nach dem Gerät, nicht nach dem letzten
  Zeiger wie beim Umriss, denn die Grösse muss vor dem ersten Tippen
  stimmen.
- **Mit der Maus** verschiebt ein Klick in die Anzeige die Karte nicht,
  wie überall in der Leiste.

## Ansichten und Kompass

Oben rechts zeigt ein Pfeil nach Norden, gedreht nach `projection` und
`direction`: aus Südosten bei 2:1 um 63,4°, genordet aus Süden gerade nach
oben.

Liegt unter dem Kachelpfad eine `trees.json`, ist jeder Eintrag unter
`trees` ein eigener Baum mit eigenem `map.json`, siehe
[map.json](benutzung/map-json.md), „Liste der Bäume“. Das Frontend öffnet
den aus `?tree=<path>`, sonst den ersten. Ohne `trees.json` (404, oder ein
Server, der stattdessen die Seite schickt) ist der Kachelpfad selbst der
Baum, wie bisher. Eine Liste ohne brauchbare Einträge zeigt die Seite als
Fehler an, wie eine fehlende `map.json`.

Bei mehr als einem Baum steht neben dem Kompass ein Umschalter, nach
[0121](entscheidungen/0121-zwei-d-drei-d-statt-liste.md):

- **2D und 3D:** Gibt es einen Baum aus `top-north`, der nicht einfarbig
  ist (2D), und einen mit einer Kamera W:H (3D), ist er ein Knopf
  `button.zwei-drei` zwischen dem ersten Baum jeder Art. Er trägt den Namen
  der anderen Art, „2D“ oder „3D“, und als `title` deren Namen wie unten.
  Aus jedem anderen Baum, offen über `?tree=`, führt er nach 2D.
- **Sonst** ist er ein `select` mit allen Bäumen.

Beide nennen jeden Baum lesbar, nicht mit seinen Kürzeln:

| Kamera | Name |
|---|---|
| W:H, etwa 2:1 | „2:1 aus Südost“, ebenso Südwest, Nordwest, Nordost |
| `top` | „Von oben aus Südost“ |
| `top-north` | „Von oben, Norden oben“; aus `w` Osten, aus `n` Süden, aus `e` Westen |
| `north-45` | „Schräg, Norden oben“, ebenso |

Ein `look` ausser `map` kommt dazu, `cinematic` als „· Cinematic“, `flat`
als „· Einfarbig“; ein unbekannter wie in `trees.json`. Eine
unbekannte Kamera oder Richtung steht als `camera · direction` da.

Ansichten mit 1 und 2 px je Block gibt es auf der Webkarte nicht; dieselben
Stufen zeigt sie beim Herauszoomen, siehe [Zoomstufen](benutzung/zoomstufen.md),
„1 und 2 px je Block“. Ein alter Link mit `?px` zeigt die volle Ansicht.

Die Wahl lädt die Seite neu, mit bis zu drei Parametern in der Adresse:

| Parameter | Inhalt |
|---|---|
| `tree` | `path` des Baums aus `trees.json` |
| `at` | der Block in der Mitte, `x,y,z` in Weltkoordinaten |
| `zoom` | die Zoomstufe ab der feinsten gerenderten: 0 ist ein Pixel der Kachel je Pixel des Bildschirms, −1 halb so gross |

Der neue Baum setzt die Mitte der Oberseite von `at` in die Mitte der
Karte. `zoom` zählt ab `maxZoom`, weil `maxZoom` je Baum an seiner
Ausdehnung hängt, siehe [Zoomstufen](benutzung/zoomstufen.md),
„Nummerierung“. So bleibt beim Umschalten derselbe Block in der Mitte, auch
aus einer anderen Richtung.

Ein Block bleibt dabei gleich gross auf dem Schirm. Auf der feinsten Stufe
ist er `scale` Pixel breit, und das ist je Baum anders, etwa 16 von oben
und 1 einfarbig. Der Umschalter holt darum vor dem Wechsel `map.json` des
neuen Baums und verschiebt `zoom` um `round(log2(scale_alt / scale_neu))`.
Gerundet, weil Leaflet nur ganze Stufen kennt; über die Stufen des neuen
Baums hinaus hält ihn Leaflet an der Grenze. Lädt `map.json` nicht, bleibt
`zoom`, wie es war. Ohne Koordinaten im alten Baum fehlt `at`, und der
neue zeigt die ganze Karte.

Die Adresse folgt der Karte: Nach jedem Verschieben oder Zoomen schreibt
das Frontend `at` und `zoom` hinein, mit dem Baum in `tree`, wenn es eine
Liste gibt. Es nimmt `history.replaceState`, der Verlauf bekommt also
keine Einträge. Wer die Adresse kopiert oder die Seite neu lädt, sieht
denselben Block in der Mitte auf derselben Stufe. Ohne Koordinaten gibt es
keinen Block für `at`, und die Adresse bleibt, wie sie ist.

## Stand der Karte

Unten rechts steht, wann der letzte Lauf `map.json` geschrieben hat, in
Ortszeit des Browsers, etwa `Stand: 02.10.2026, 21:40`.

- **Woher:** der Header `Last-Modified` von `map.json`, die das Frontend
  ohnehin lädt (`load` in [`web/src/main.ts`](../web/src/main.ts)). Vite
  und übliche Webserver senden ihn von selbst. Fehlt er oder taugt er
  nicht, fehlt die Anzeige.
- **Was er bedeutet:** die Zeit, zu der `map.json` zuletzt geschrieben
  wurde, nicht die der letzten Änderung an der Welt oder an Kacheln:
  - Ein voller Lauf, ein Ausschnitt, `--resume`, `--pyramid` und
    `--heights` schreiben `map.json` jedes Mal, auch wenn sich nichts
    geändert hat. Dann zeigt der Stand die Zeit dieser Prüfung.
  - Ein `--update` (#100), das nichts zu zeichnen findet, schreibt
    `map.json` nicht; der Stand bleibt beim letzten Lauf, der etwas
    geschrieben hat.
  - Läuft gerade ein Lauf, steht dort sein Beginn: Er schreibt `map.json`
    vor der ersten Kachel und noch einmal am Ende, siehe
    [map.json](benutzung/map-json.md), „Wann sie geschrieben wird“.
- **Aktualisiert** wird die Anzeige beim Laden der Seite, wie die Kacheln,
  siehe „Ausliefern“, „Cache“.

## Lizenzen

Unten rechts, unter dem Stand, steht der Pflichthinweis von Mojang, wörtlich
wie in [`NOTICE`](../NOTICE), und dahinter der Link „Lizenzen“ auf
`lizenzen.txt`. Die Datei hat vier Teile, getrennt durch `---`:

1. `NOTICE` des Projekts;
2. `LICENSE`, die Apache-Lizenz 2.0;
3. die SIL Open Font License 1.1 der Kartenschrift IM FELL English SC,
   aus `web/src/ebenen/schrift/OFL.txt`;
4. die Lizenzen aller Abhängigkeiten, die im Bündel stecken, heute nur
   Leaflet (BSD-2-Clause).

- **Warum:** Apache-2.0 verlangt bei jeder Weitergabe die Lizenz und
  `NOTICE` (Abschnitt 4 (a) und (d)); die Seite gibt den Renderer im Bündel
  weiter. BSD-2-Clause verlangt den Copyright-Hinweis in jeder
  Weitergabe in Binärform, also auch im gebündelten JavaScript. Der Build
  lässt die Kommentare aus der Quelle von Leaflet weg, der Hinweis stand
  deshalb nirgends (#144). Die OFL verlangt Copyright und Lizenz bei jeder
  Kopie der Schrift.
- **Woher:** `build.license` in [`web/vite.config.ts`](../web/vite.config.ts).
  Vite schreibt beim Build je gebündeltem Paket Name, Version, Lizenz und
  den Text seiner Lizenzdatei. Ein Skin wird mitgebündelt; seine Pakete
  stehen also mit darin. `NOTICE` und `LICENSE` setzt das Plugin `notice`
  in derselben Datei davor, aus dem Wurzelverzeichnis des Repositorys.
- **Der Hinweis auf der Karte** ist Pflicht: Die Usage Guidelines von
  Mojang verlangen ihn gut sichtbar auf jeder Webseite. Auf die Karte
  gehört er nach #145.
  - Er steht so gross wie der Stand und bricht nach höchstens 22em um.
    Grösse und Breite hat #144 so festgelegt.
  - In Fenstern bis 600 px Breite steht die Ecke unten rechts 32 px höher,
    über der Leiste mit den Koordinaten; daneben hätte er keinen Platz.
- **`.txt`:** So zeigt jeder Browser und Server die Datei als Text, statt
  sie herunterzuladen. Der Inhalt ist Markdown. Vorn steht ein BOM:
  Server senden `.txt` meist ohne `charset`, und der Browser läse die
  Umlaute in `NOTICE` sonst als Latin-1.
- **Nur im Build:** Im Dev-Server gibt es die Datei nicht; der Link führt
  dort ins Leere.

## Ebenen

Liegt neben `trees.json` eine `layers.json`, zeigt die Karte deren Ebenen.
Das Format steht in [Ebenen](benutzung/ebenen.md), die Gründe in
[0095](entscheidungen/0095-ebenen.md), wie der Browser Formen und Schrift
zeichnet, in [0096](entscheidungen/0096-formen-und-schrift-im-browser.md).
Gebaut in [`web/src/ebenen.ts`](../web/src/ebenen.ts): Liste, Nadeln und
Infotafel; dazu [`formen.ts`](../web/src/formen.ts) für Regionen, Kreise
und Linien,
[`schrift.ts`](../web/src/schrift.ts) für die Kartenschrift,
[`gelaende.ts`](../web/src/gelaende.ts) für Höhen, Netz und was verdeckt
ist, ohne Leaflet, und [`pruefen.ts`](../web/src/pruefen.ts) für die
Eingaben.

Banner, feste Grösse und die Tafel beim Zeigen folgen
[0097](entscheidungen/0097-banner-feste-groesse-tafel-beim-zeigen.md). Unter 16 Blöcken je Pixel wird
nur der Name stufenlos kleiner und blendet aus, siehe
[0119](entscheidungen/0119-namen-stufenlos-icons-fest.md)
und [Ebenen](benutzung/ebenen.md), „Nadeln und Banner“. `namenNachZoom`
setzt dafür `--name-teil` und `--name-deck` an jedes Pane der Nadeln, ab
dem Start jedes Zooms (`zoomanim`) und bei jedem `zoom`, aber nur, wenn
sich ein Wert ändert; CSS geht in 250 ms dorthin, mit der Kurve von
Leaflet. Am Container rechnete der Browser bei jedem Bild eines Pinch den
Stil aller Nachkommen neu, auch der Kacheln. Ohne Deckung bekommt das Pane
`namen-weg`, die Namen werden `hidden`, erst nach dem Ausblenden. Kein Icon
wird dabei neu gebaut. Die Breite eines Namens im Bogen misst ein Kontext
für alle Banner.

Ganz ausgeblendete Namen nimmt die Karte aus dem Layout: Eine Dauer nach
`namen-weg` setzt `namenAn` am Pane `namen-aus`, und die Namen werden
`display: none`. Die Dauer steht nur in `--namen-dauer` in
[`style.css`](../web/src/style.css), auch für die Transition; `ebenen.ts`
liest sie bei jedem Wechsel, denn beim Start gilt das Stylesheet womöglich
noch nicht. Fällt `namen-weg` vorher wieder, verwirft `namenAn` den
Zeitgeber; geht es hinein, kommen die Namen erst ins Layout und blenden dann
ein. Weit draussen zieht die Karte so mit 41 % weniger langen Aufgaben, das
Rad hinein mit 61 % weniger; über die Schwelle hinaus kostet der Pinch 15 %
mehr, siehe
[Namen aus dem Layout](messungen/2026-10-24-namen-aus-dem-layout.md).
`transition-behavior: allow-discrete` ginge ohne JS, aber Firefox geht
`display` damit nicht über, laut den Daten von MDN zu `transition-behavior`
(Bug 1882408); dort verschwände der Name schon zu Beginn des Zooms.

![Eine Ebene auf dem Ufer der Testwelt, links schräg in 2:1, rechts von oben](bilder/ebenen-testwelt.webp)

*Wie es entsteht: [Ebenen](benutzung/ebenen.md), „Zeichnen“.*

- **Liste:** oben rechts ein aufklappbares „Ebenen“ mit einem Kästchen je
  Ebene, nach `order`. Die Namen folgen der Sprache des Browsers, Deutsch
  oder Englisch. Die Wahl merkt sich der Browser je Wurzel in
  `localStorage`; ohne Speicher gilt sie bis zum Neuladen. Ohne
  `layers.json` gibt es keine Liste.
- **Umstellen,** entschieden in
  [0113](entscheidungen/0113-reihenfolge-der-ebenen-je-betrachter.md): je
  Zeile „▲“ und „▼“ (`aria-label` „Name nach oben“, „Name nach unten“), oben
  und unten gesperrt; der Fokus bleibt auf dem Pfeil derselben Ebene. Die
  Reihe merkt sich der Browser unter `ebenen-reihe:<wurzel>`, nur nach dem
  Umstellen; eine neue Ebene kommt direkt über die oberste, deren `order`
  nicht höher ist, sonst ganz unten. „Reihe des Servers“ unter der Liste,
  nur bei umgestellter Reihe, löscht den Eintrag. Panes und Liste folgen
  derselben Reihe; „Mitspieler“ bleibt oben.
- **Zoomgrenze,** nach [0131](entscheidungen/0131-zoomgrenze-je-ebene.md):
  Mit `maxBlocksPerPixel` aus `layers.json` lädt und zeigt die Karte eine
  Ebene nur, solange ein CSS-Pixel höchstens so viele Blöcke zeigt
  (`imBereich`). Nach jedem Zoom hängt `bereichAnwenden` sie aus oder ein,
  ohne neu zu laden; eine offene Tafel schliesst dabei, der Fokus geht an
  die Karte. Die Zeile in der Liste bleibt angehakt und steht jenseits der
  Grenze gedimmt mit „(beim Hineinzoomen)“.
- **Laden:** Eine Ebene lädt erst, wenn sie an ist. Alle 30 Sekunden und
  beim Zurückkehren auf den Tab fragt die Karte `layers.json` mit
  `cache: 'no-cache'` nach und lädt neu, was an ist und eine neue `version`
  hat. Die Liste baut sie dabei nur neu, wenn sich Ebenen, Namen oder
  Reihenfolge ändern; der Fokus bleibt. Fehlt `layers.json` beim Laden,
  fragt sie nicht nach, siehe [Ebenen](benutzung/ebenen.md), „Ändern und
  Neuladen“.
  - Lädt eine Ebene noch, startet das Nachfragen sie für dieselbe
    `version` nicht neu. Sonst verwürfe jedes Nachfragen ein Laden, das
    länger braucht als der Takt, etwa auf einem ausgelasteten Rechner, und
    die Ebene erschiene nie.
  - Was nicht mehr in der Liste steht oder nicht mehr an ist, nimmt sie
    weg, auch wenn der Betreiber `visible` ändert und der Betrachter nie
    gewählt hat.
  - Ein Zähler je Ebene: Wer während des Ladens umschaltet, gewinnt; die
    alte Gruppe weicht erst der fertig geladenen neuen, und nur, wenn die
    Ebene noch in der Liste steht und an ist.
  - An jeder Bildadresse hängt `?v=<version>`, so kommt ein neues Bild
    unter gleichem Namen an; ein Fehlschlag bleibt nicht im Cache. Icons,
    Symbole und Bilder der Banner hält jedes Laden selbst, sie fallen mit
    seiner Gruppe weg; Banner mit demselben Bild holen es einmal.
  - Ändert sich `devicePixelRatio` ohne `resize`, etwa auf einem anderen
    Bildschirm oder beim Zoom des Browsers, lädt sie die gezeigten Ebenen
    neu, damit die Icons Pixel auf Pixel bleiben.
  - `json()` prüft erst `Content-Length`, dann den gelesenen Text gegen die
    Grenze.
  - Was über die Grenzen aus [Ebenen](benutzung/ebenen.md) geht, übergeht
    sie und sagt es in der Konsole, ebenso eine Datei mit `permission` oder
    `web: false`, die auf die Webkarte nicht gehört. Eine ältere `version`
    dieser Ebene weicht dann; die abgewiesene holt sie nicht noch einmal.
  - Kennungen und Bilder gegen die Regel aus [Ebenen](benutzung/ebenen.md),
    „Kennung“, übergeht sie ebenso mit Meldung.
- **Nadeln und Banner:** Leaflet-Marker mit ihrem Bild auf einer Leinwand,
  Pixel auf Pixel, der Name darunter wie die Kartenschrift nach
  [Ebenen](benutzung/ebenen.md), „Nadeln und Banner“. Die Kontur ist 4 px
  Strich unter der Füllung (`paint-order`), so bleiben 2 px sichtbar, wie
  bei der Kartenschrift der Ebenen. Die Schrift lädt mit dem ersten Namen,
  `ladeSchrift` in `schrift.ts`:
  - der Name einer Nadel gerade, ein `span` mit `-webkit-text-stroke`;
  - der Name eines Banners im Bogen: `nameImBogen` in `ebenen.ts` misst ihn
    in der Kartenschrift samt Sperrung, rechnet Radius und Bogen nach dem
    Format und setzt ein SVG mit dem Ursprung am Fuss, den Namen als
    `textPath` auf einem unsichtbaren Pfad, wie die Kartenschrift.
    `bannerIcon` wartet dafür, bis die Schrift geladen ist. Die Höhe ist
    die gezeichnete in CSS-Pixeln, der Winkel der aus `satz.json`, mit
    `image` 0;
  - die Nadel: Feld, Symbol und Rahmen aus `web/src/ebenen/schild_*.png`
    nach [Ebenen](benutzung/ebenen.md), „Nadel“; die Bilder stammen vom
    Designer;
  - das Banner mit `design`: das Sprite des Satzes nach
    [Ebenen](benutzung/ebenen.md), „Sprites“, mit `capital` das aus
    `krone/`. Den Satz nennt `main.ts`: ein Baum von oben und ein
    einfarbiger `oben`, jeder andere seinen Pfad aus `trees.json`; ohne
    `trees.json` keinen. `satz.json` liest `ladeEbene` einmal je Laden, nur
    wenn ein Banner einen Entwurf nennt. Fehlt das Sprite, ist es zu gross
    oder liegt der Fuss ausserhalb, nimmt die Karte `image`, mit Meldung;
  - das Banner ohne Sprite: sein Bild aus `images/` der Ebene. Ist es
    grösser als 32 × 64 oder lädt es nicht, fehlt das Banner, mit Meldung.
    Banner mit demselben Bild oder Sprite holen es einmal;
  - der Fuss auf `P(x, y + 1, z)`: beim Sprite der Punkt `foot` aus
    `satz.json`, die linke obere Ecke also auf Ort − `foot`; sonst
    `⌊Breite / 2⌋` Pixel rechts der linken Kante, an der Unterkante; ohne `y` auf der Oberfläche aus den Höhen, bilinear zwischen den
    Zellen, einmal je Punkt gerechnet und für höchstens 4096 Punkte gemerkt,
    der am längsten nicht gefragte fällt zuerst. Koordinaten und Ebenen teilen sich
    einen Cache der Höhen ([`web/src/hoehen.ts`](../web/src/hoehen.ts));
  - die Nadel mit `head`: das Gesicht aus `koepfe/<head>.png` der Wurzel
    statt Schild und Nadel, nach
    [0118](entscheidungen/0118-koepfe-in-ebenen.md). `kopfBild` holt und
    prüft es wie bei den Mitspielern, siehe „Mitspieler“, „Köpfe“, und für
    beide einmal je Seite. Ein Pixel des Gesichts sind 2 Pixel des Bilds,
    die Mitte liegt auf dem Fuss, der Name gerade darunter. Fehlt der Kopf
    oder taugt er nicht, zeichnet `nadelIcon` die Nadel;
  - auf jeder Stufe gleich gross, nur der Name nicht, siehe oben. Ein
    Pixel des Bilds ist `k = max(1, round(devicePixelRatio))` Pixel des
    Geräts breit, das Icon also `b · k / devicePixelRatio` Pixel des
    Bildschirms breit. So bleibt jedes Pixel gleich breit, auch bei 1,25
    oder 1,5;
  - ein Banner als `<img>` mit der Adresse seines Sprites oder `image`, mit
    `pixelated`, nach [0129](entscheidungen/0129-banner-als-bild.md): Alle
    Banner mit demselben Bild teilen es. Nadel und Kopf zeichnet die Karte
    in eine Leinwand, `k`-mal so gross wie das Bild; sie haben keine
    Adresse, und die CSP erlaubt Bilder nur von `'self'`;
  - übereinander: je Ebene ein Pane, `z-index` 510 + Rang in der Reihe der Liste,
    über `shadowPane` (500) und unter `markerPane` (600), `tooltipPane`
    und der Tafel; in einer Ebene liegt das spätere oben;
  - ohne Tafel kein Ziel für Maus und Tastatur;
  - nur im Fenster mit Rand im DOM, nach
    [0128](entscheidungen/0128-marker-nur-im-ausschnitt.md). Der Rand ist
    ein Viertel des Fensters je Seite (`ORT_RAND`). Die Lage rechnet
    `ladeEbene` für alle Orte; Icon und Marker baut `zeigeOrte` erst, wenn
    ein Ort zum ersten Mal in den Rahmen kommt, je 32 zugleich, und gibt
    nach `STUECK_MS` den Hauptfaden frei. Ein gebauter Marker bleibt bis zum
    nächsten Laden der Ebene und wird nur aus- und eingehängt.
  - **Neu gezählt** wird bei `moveend` und gleich nach dem Laden. Beim
    Ziehen zählt die Karte höchstens einmal je Frame neu, sobald das
    Fenster den inneren Rahmen verlässt, den halben Rand.
  - **Bleiben** auch ausserhalb: ein Marker mit offener Tafel, sonst
    schlösse Leaflet sie, und einer mit dem Fokus.
  - **Tab** erreicht nur Nadeln und Banner im Fenster mit Rand. Ein Ort weit
    ausserhalb ist kein Ziel, bis die Karte dorthin geht.
- **Infotafel:** ein Popup von Leaflet, gebaut nur aus Elementen mit
  `textContent` und Bildern unter `images/` der Ebene, dunkel wie im Mod
  nach [Ebenen](benutzung/ebenen.md), „Infotafel“, in der Schrift der UI;
  Titelfarben unter 3:1 hellt `lesbar` in `ebenen.ts` nach der Regel dort
  auf.
  Höchstens 320 Pixel breit und 70 % des Fensters hoch, darüber
  scrollt sie. Bei Nadel, Kopf und Banner steht sie über dem Icon, die
  Spitze 7 px unter seiner Oberkante, gerechnet vom Fuss, bei einer
  Fläche über dem Ort, an dem der Zeiger ruht.
  - **Bilder:** Breitere verkleinert CSS mit `max-width`, im Verhältnis von
    `width` und `height` per `aspect-ratio`, nicht dem der Datei, und
    geglättet, sonst gingen Zeilen verloren. Vergrössert, mit dem Faktor
    `f` aus gezeigten Pixeln des Geräts je Pixel der Datei ab 1, ist jedes
    Pixel `k = round(f)` Pixel des Geräts breit, mit `pixelated`, höchstens
    320 Pixel breit, wie bei den Bannern.
  - **Zeigen und Halten:** `tafelAn` in `ebenen.ts` nach
    [Ebenen](benutzung/ebenen.md), „Infotafel“, mit Zeitgebern für 50 und
    300 ms. Jede Bewegung auf dem Ziel (`mousemove`) beginnt die Ruhe von
    vorn. Ein Klick oder Tippen hält sie; solange eine gehaltene offen ist,
    öffnet Zeigen keine andere (`offen.gehalten`). Nur eine gehaltene Tafel
    verschiebt die Karte (`autoPan`), denn das liesse einen festgehaltenen
    Block los. Weicht das Ziel, mit seiner Ebene oder beim Neuladen,
    schliesst die Tafel. Hat jemand sie unter dem Zeiger
    von Hand geschlossen, öffnet erst ein neues Zeigen sie wieder; sonst
    käme sie nach 50 ms zurück, sobald sich die Maus rührt. Lag der Zeiger
    dabei in ihr, entscheidet das erste Element ausserhalb der Tafel, die
    noch 200 ms ausblendet.
  - **Das Rad:** `radFuerKarte` in `ebenen.ts` nimmt den Halt von Leaflet
    vom Inhalt der Tafel, nach [Ebenen](benutzung/ebenen.md), „Infotafel“.
    Nadel und Banner behalten beim Zoomen ihre Grösse, und ihr Fuss rückt
    vom Zeiger weg; so landet die Tafel über dem Icon unter einem ruhenden
    Zeiger.
  - **Escape und ein Klick daneben** schliessen nur die Tafel: Je ein
    Listener im Capture auf `document` und dem Container hält den Druck vor
    Leaflet und der Leiste zurück. Ein Klick auf ein anderes Ziel mit
    Tafel, erkannt an der Klasse `tafel-ziel`, öffnet dessen Tafel; eine
    Region nur mit Namen zählt als daneben. Ein Klick auf ein Control von
    Leaflet, etwa Zoom oder die Liste der Ebenen, lässt die Tafel offen. Ein Klick nach dem Ziehen der
    Karte zählt nicht.
  - **Per Tastatur:** Enter auf Nadel oder Banner öffnet sie mit dem Fokus
    darin, auch wenn sie beim Zeigen schon offen war; Escape schliesst sie
    und gibt den Fokus dem Ziel zurück, wenn er in der Tafel war. Nach
    einem Klick bleibt der Fokus, wo er ist. Der Fokus scrollt nie
    (`preventScroll`): Ein Scrollen des Containers setzt Leaflet zwar
    zurück, aber erst nach dem Sprung.
- **Regionen, Kreise und Linien:** Pfade von Leaflet in einem SVG je Ebene,
  nach [Ebenen](benutzung/ebenen.md), „Zeichnen“:
  - übereinander: je Ebene ein Pane, `z-index` 410 + Rang, unter den Panes
    der Nadeln; darin erst Flächen, dann Ränder und Linien, zuletzt Schrift.
    Das Pane lässt Klicks durch. Der Umriss beim Tippen liegt im
    `shadowPane` (500), über allen Formen und unter den Nadeln;
  - eine Fläche mit `name` zeigt ihn beim Zeigen als Text, eine mit `panel`
    ihre Tafel wie Nadel und Banner; nur diese fangen Klicks, auch ohne
    Füllung. Eine Fläche mit `panel` erreicht Tab, Enter oder Leertaste
    öffnet die Tafel mit dem Fokus darin, Escape gibt ihn zurück, wie bei
    den Nadeln. Im Fokus hat sie keinen Rahmen, der Kasten um ihre Grenzen
    wäre; für die Tastatur (`:focus-visible`) zeigt sie ihren Umriss als
    Strich von 2 px in `--ui-markiert`. Eine Fläche nur mit `name` ist kein
    Ziel für Tab und nimmt auch beim Klick keinen Fokus: Leaflet hängt für
    den Tooltip `focus` und `blur` an den Pfad, und mit diesen Listenern
    machte Chromium ihn per Klick fokussierbar, zeichnete seinen Fokusring
    um den Rahmen der Fläche und nahm der Karte die Pfeiltasten. Die Karte
    nimmt diese beiden Listener darum wieder ab;
  - die Höhen: für die Schriften je Laden einer Ebene einmal, die Regionen
    aller ihrer Schriften in einem; für die Formen je Ansicht nach 0111, die
    Regionen aller ihrer Formen im Ausschnitt in einem. Für eine Fläche ihr
    Rechteck, für Ränder und Linien die Regionen entlang des Zugs, je samt
    dem Streifen zur Kamera, aus dem Gelände verdecken kann, und nur
    innerhalb von `area`. Formen nehmen `ground`, je Region ohne Datei
    `heights`, mit einem eigenen Cache; Schriften nehmen `heights`, siehe
    [Ebenen](benutzung/ebenen.md), „Die Oberfläche im iso“. Danach
    fallen sie weg. Je Ebene lädt die Webkarte höchstens 32 MiB Höhen für
    die Formen und ebenso viel für die Schrift; eine Region kostet
    (512 / Zelle)² · 2 Byte, bei 4 also 32 KiB, je Block 512 KiB. Mit
    `ground` je Block reicht das für 64 Regionen; braucht eine Ebene mehr,
    liegen ihre Formen mit Meldung auf `heights`. Reicht es auch dafür
    nicht, bei 4 mehr als 1024 Regionen, etwa ohne `area` weit
    herausgezoomt über einem riesigen gefüllten Kreis, liegt die Ebene in
    dieser Ansicht mit Meldung auf `seaLevel`, auch ihre kleinen Formen. Die
    Caches für `ground` und `heights` halten je ebenso viel, `HOEHEN_BYTES`
    in `hoehen.ts`, und verdrängen die am längsten nicht gefragte Karte;
    so verdrängt eine Ansicht ihre eigenen Karten nicht, nach
    [0123](entscheidungen/0123-formen-im-iso-gemerkt-je-stufe.md). Je geladener Karte merkt die Karte ihr Höchstes und das
    Höchste je Block von 16 Zellen. Die Grenze gilt nur für die Webkarte;
  - die Wand am Rand einer Fläche im iso, siehe [Ebenen](benutzung/ebenen.md),
    „Die Wand“; im iso füllt eine Fläche nicht, siehe „Flächen“;
  - **Flächen, Ränder, Linien, Kreise und Wand nach dem Fehler auf dem
    Schirm,** entschieden in [0111](entscheidungen/0111-geometrie-nach-bildschirmfehler.md):
    - je Ansicht gerechnet, für das Fenster plus ein halbes je Seite, 150 ms
      nach dem letzten `zoomend` oder `moveend`; bleibt der Zoom und liegt
      das Fenster im gerechneten Ausschnitt, bleibt alles, wie es ist. Die
      Höhen dafür nur aus den Regionen, die im Ausschnitt liegen können;
    - nach [0137](entscheidungen/0137-pfade-erst-nach-dem-zoom.md) beim Zoom:
      gerechnet ab `zoomanim` für das Ziel, gesetzt erst nach dem Ende der
      Animation, sonst sprang die Grösse einer Region mitten in ihr. Von
      `zoomstart` bis `zoomend` setzt die Karte keinen Pfad,
      auch nicht beim Laden einer Ebene (`ruhig` in `ebenen.ts`);
    - nach [0139](entscheidungen/0139-striche-halten-ihre-breite.md) halten
      Ränder und Linien in der Zoom-Animation ihre Breite auf dem Schirm:
      Breite, Muster und Versatz stehen als `calc(… * var(--strich))` am Pfad,
      und am SVG läuft `--strich` von 1 auf 1 / Massstab, mit Dauer und Kurve
      seines Übergangs; ohne `CSS.registerProperty` bleibt er 1;
    - nach [0123](entscheidungen/0123-formen-im-iso-gemerkt-je-stufe.md):
      - **Ganze Ebene:** Liegt ihr Rahmen über alle Höhen in 9 Fenstern
        und passen ihre Höhen ins Budget, rechnet die Karte sie ganz statt
        im Ausschnitt (`ganzerRahmen`). Auf derselben Stufe rechnet dann
        kein Verschieben neu.
      - **Gemerkt:** Die letzte Rechnung bleibt je Ebene und Stufe, zusammen
        höchstens 16 MB (`GANZ`), und gilt wieder, solange das Fenster in
        ihrem Rahmen liegt.
      - **In Stücken:** `zeichneAnsicht` rechnet je 8 ms (`STUECK_MS`) und
        bricht ab, wenn eine neuere Ansicht gilt.
      - Gemessen in [Regionen im iso schneller](messungen/2026-10-24-regionen-im-iso-schneller.md);
    - eine Form, die bei keiner Höhe im Ausschnitt liegen kann, gibt keinen
      Punkt; eine Strecke ausserhalb nur ihren Anfang;
    - im Ausschnitt an den Zellen abgetastet, geglättet und auf Verdeckung
      geprüft; `verdeckt` überspringt mit `Gelaende.hoch` die Schritte über
      Blöcken, die nicht bis zum Strahl reichen, mit demselben Ergebnis;
      dann auf dem Schirm vereinfacht, bis kein weggelassener Punkt
      mehr als ε = 0,5 px vom Zug liegt; jeder Wechsel von verdeckt oder
      gestrichelt bleibt. Leaflet vereinfacht den Strich nicht noch einmal
      (`smoothFactor` 0), sonst wüchse der Fehler bis 1,5 px;
    - ein Kreis hat so viele Seiten, dass die Pfeilhöhe jeder Seite auf dem
      Schirm unter ε bleibt, mindestens 12;
    - die Wand hat je Band mindestens 8 px, höchstens 12 Bänder, unter 1 px
      keine; bei scale 16 in 2:1 auf Zoom 0 also 6, auf −1 3, auf −2 1;
    - eine Fläche als Netz nur im Ausschnitt, in Feldern von mindestens
      16 px auf dem Schirm: die Zelle, so oft verdoppelt, wie es dafür
      braucht (`feldKante`). Verdeckt nach der Oberfläche in den Mitten der
      Felder; jede Kante an den Zellen abgetastet und auf ε vereinfacht, die
      Ecken der Stücke fest, so vereinfachen zwei Felder ihre gemeinsame
      Kante gleich und lassen keinen Spalt. Eine Seite eines groben Felds
      liegt nur innen oder an der Grenze zum Verdeckten und nimmt nur ihre
      Ecken; damit keine Kante der Fläche auf einer solchen Seite liegt,
      rückt ein Punkt genau auf einer Linie der groben Felder um 10⁻⁶ Blöcke.
      Der Rand des Ziels liegt so höchstens ε neben dem der Fläche;
    - die Ziele der Flächen legt die Karte einmal je `version` an und setzt
      je Ansicht nur ihre Ringe; so bleiben Tooltip, eine offene Tafel und
      der Fokus. Eine Fläche ohne Ringe, ganz verdeckt oder ausserhalb, nimmt
      sie weg, auch aus der Reihe für Tab;
    - mit `?punkte` in der Adresse schreibt die Karte die Zahl dieser Punkte
      als `data-punkte` an das Pane der Formen, für Tests und Messungen,
      dazu die begonnenen und gesetzten Rechnungen als `data-begonnen` und
      `data-gesetzt`;
      gemessen in [Ebenen nach 0111](messungen/2026-10-20-ebenen-nach-0111.md)
      und [Flächen nach 0111](messungen/2026-10-20-flaechen-nach-0111.md);
  - **ohne Gelände,** wenn eine Ebene ganz auf `seaLevel` liegt, ohne Höhen
    oder über der Grenze oben: Flächen und Ränder sind ihre Ringe, ohne Netz,
    ohne Abtasten und ohne Wand. Es ist nichts verdeckt, und es gibt nichts
    zu glätten;
  - ausserhalb von `area` wird nichts gezeichnet: Flächen und Züge werden
    vorher beschnitten;
  - Flächen: Felder zwischen den Mitten der Zellen; welche sichtbar sind,
    rechnet ein Durchgang je Linie zur Kamera mit laufendem Maximum. Die
    sichtbaren ganz drinnen ergeben einen Umriss, die mit Rand geben ihre
    Stücke; alles ein Pfad, gerade/ungerade, einmal gefüllt, ohne
    Vereinfachen durch Leaflet (`smoothFactor: 0`), so treffen sich
    gemeinsame Kanten genau. Die Punkte wachsen mit dem Umfang, siehe
    [0096](entscheidungen/0096-formen-und-schrift-im-browser.md); was das
    kostet, steht in
    [Flächen im Browser](messungen/2026-10-09-flaechen-im-browser.md);
  - Ränder und Linien: je Punkt geprüft, ob er verdeckt ist, und in Läufe
    geteilt. Ein sichtbarer Lauf setzt die
    Striche des Zugs fort (`dashOffset`, neu bei jedem Zoom); ein
    gestrichelter wird nicht am Rand des Renderers geschnitten
    (`noClip`), sonst sprängen seine Striche beim Verschieben;
  - verdeckte Läufe: halb so breit, mindestens 1 Pixel, Striche 3 und 4
    Pixel, Deckkraft 0,4;
  - von oben (b = 0) liegt alles eben, ohne Abtasten und ohne Verdecktes.
- **Kartenschrift:** je Schriftzug ein SVG im Pane der Formen, mit
  `textPath` entlang des Pfads, neu gesetzt bei jedem Zoom und während des
  Zooms ausgeblendet:
  - die Schrift IM FELL English SC als WOFF2 aus
    `web/src/ebenen/schrift/`, nach
    [0130](entscheidungen/0130-kartenschrift-als-woff2.md), mit `FontFace`
    geladen, sobald eine Ebene Schrift oder den Namen einer Nadel oder eines
    Banners zeigt;
  - Höhe der Grossbuchstaben `size · scale · 2^(Zoom − maxZoom)` Pixel;
    die Schriftgrösse ist sie durch 1384/2048, die Oberkante des „H“ der
    Schrift. Unter 8 Pixeln aus, über 96 gedeckelt;
  - Sperrung `spacing` mal diese Höhe; die Kontur als Strich unter den
    Zeichen (`paint-order: stroke`), doppelt so breit wie `width`, sichtbar
    bleibt die äussere Hälfte;
  - mittig auf dem Pfad: die Grundlinie eine halbe Höhe der Grossbuchstaben
    darunter, als `dy` an einem `<tspan>` im `<textPath>`;
  - die Punkte ungerundet aus `map.project`, so springt kleine Schrift nicht
    zwischen ganzen Pixeln;
  - der Pfad: abgetastet wie ein Rand, die Höhen über 32 Blöcke gemittelt.
    Richtung und Verlängerung wie in [Ebenen](benutzung/ebenen.md),
    „Kartenschrift“ unter „Zeichnen“, ein einzelner Punkt wie beim Feld
    `path`.
- **Im Skin Tablett** trägt die Liste der Ebenen die Farben der UI. Die
  Tafel bleibt dunkel wie ohne Skin, in festen Farben wie im Mod (#253),
  und die Namen von Nadeln und Bannern stehen wie ohne Skin in der
  Kartenschrift. Kontrast und Platz prüft
  `skins/tablett/tests/marmor.spec.ts`.

## Aktionsebenen

Ein Spieler meldet sich mit einem Link aus dem Spiel an. Danach sieht er
seine eigenen Ebenen und Knöpfe in den Tafeln. Das Format steht in
[Ebenen](benutzung/ebenen.md), „Aktionsebenen und Knöpfe“, der Server
dazu in [Server](benutzung/server.md), „Aktionsebenen“: Der Renderer
antwortet unter `api/` neben der Seite. Warum so:
[0107](entscheidungen/0107-aktionsebenen.md) (#294). Gebaut in [`web/src/konto.ts`](../web/src/konto.ts)
für die Aufrufe und in [`web/src/ebenen.ts`](../web/src/ebenen.ts) für Liste,
Ebenen und Knöpfe.

- **Anmeldelink:** `/karte anmelden` im Spiel gibt einen Link
  `<karte>/#anmelden=<token>`. Die Seite löscht das Fragment mit
  `history.replaceState` als Erstes, vor jeder Anfrage, und schickt das
  Token im Kopf `Authorization: Bearer …` an `POST api/anmelden`. Es steht
  danach weder in der Adresse noch im Verlauf, noch in einer Anfrage ausser
  dieser. Ist die Karte im Tab schon offen, lädt der Link die Seite nicht
  neu; dann meldet `hashchange` an.
- **Sitzung:** ein Cookie mit `HttpOnly`, das die Seite nie sieht. Wer
  angemeldet ist, sagt `GET api/ich`; die Liste zeigt „Angemeldet als …“ und
  „Abmelden“ (`POST api/abmelden`). Ohne `ich.json` beim Server kommt nur
  die UUID; dann steht dort nur „Angemeldet“. Nach dem Anmelden klappt die Liste auf.
  Ein abgelaufener oder benutzter Link steht als Meldung darunter.
- **Bei jedem Laden** fragt die Seite `GET api/ich`, auch ohne
  `layers.json`; ein Gast bekommt `204`, keinen Fehler in der Konsole. Ohne
  Erkennung steht unter der Liste „Anmelden für eigene Ebenen und
  Mitspieler: im Spiel /karte anmelden“; Aktionsebenen fehlen in der Liste.
- **Über die IP erkannt** (`"ueber":"ip"`, siehe [Server](benutzung/server.md),
  „Erkennung per IP“): „Erkannt als … (über die IP)“, darunter klein
  „Nicht du? Im Spiel /karte anmelden“, ohne „Abmelden“. Der Spieler sieht
  Aktionsebenen und Mitspieler, klicken kann er nicht: Knöpfe stehen mit
  `aria-disabled` da, darunter „Zum Schalten im Spiel /karte anmelden“, und
  ein Klick schickt nichts. Sagt der Server beim Klick `403`, steht derselbe
  Hinweis da.
- **Über IPv6:** Trägt `204` oder `401` von `api/ich` den Kopf
  `X-Heroic-Erkennen`, tauscht die Seite sich über IPv4 ein: `POST` an genau
  diese Adresse, nur `http(s)://…/api/erkennen`, mit
  `credentials: 'omit'`, den Köpfen wie jeder `POST` und `{}`. Mit dem Token
  aus der Antwort `POST api/anmelden`, dann `api/ich` neu; das gibt eine
  lesende Sitzung. Trägt die Antwort `X-Heroic-Ip: 6`, steht der Grund da:
  „Über IPv6 erkennt die Karte dich nicht. Für eigene Ebenen und
  Mitspieler: im Spiel /karte anmelden“.
- **Ohne Server des Renderers** gibt es keinen Hinweis. Als ohne Server
  gilt: keine Antwort, ein Fehler ausser `401`, oder kein gültiges JSON,
  etwa die `index.html` eines statischen Servers.
- **Aktionsebene:** `"player": true` in `layers.json`. Ihre Datei kommt aus
  `api/ebenen/<modname>/<ebene>.json` mit `cache: 'no-store'`, ihre Bilder
  wie sonst aus `layers/<modname>/images/`. Sie fragt bei jedem Nachfragen,
  alle 30 s, und zeichnet nur neu, wenn sich der Inhalt geändert hat. Eine
  `401` heisst abgemeldet: Aktionsebenen und Knöpfe fallen weg.
- **Knöpfe:** aus `api/knoepfe.json`, je Objekt höchstens 4, unter der
  Tafel des Objekts als `<button aria-pressed>` mit dem Zustand des
  Spielers. Ein Objekt mit Knopf und ohne Tafel bekommt eine nur mit den
  Knöpfen; Linien und Kartenschrift haben keine Tafel, also auch keine
  Knöpfe. Ändert sich, welche Objekte Knöpfe haben, zeichnet ihre Ebene
  neu. Sonst ändern sich nur Text und Zustand der Knöpfe in einer offenen
  Tafel, und der Fokus bleibt.
- **Klick:** `POST api/aktion` mit `{"ebene","objekt","knopf"}`, den
  Köpfen `Content-Type: application/json` und `X-Heroic-Map: 1`. Der Server
  antwortet `202`; den neuen Zustand setzt erst das Plugin. Bis dahin ist
  der Knopf mit `aria-busy` und `aria-disabled` gesperrt, nicht mit
  `disabled`, das ihm den Fokus nähme; ein Doppelklick schickt einen
  `POST`. Die Seite fragt `api/knoepfe.json` nach 0,3, 0,8, 1,5 und 3 s und
  hört beim ersten neuen Zustand auf; dann lädt sie die Aktionsebenen neu.
  Kommt in 3 s nichts, wird der Knopf mit dem alten Zustand frei, darunter
  „noch keine Antwort“; den Rest holt das Nachfragen alle 30 s. Ein `404`
  heisst: Den Knopf gibt es nicht mehr.

## Mitspieler

Wer erkannt ist, über eine Sitzung oder die IP, sieht auf der Karte sich
selbst und die Mitspieler, die er im Mod sähe (#305). Was der Server dazu
liefert: [Plugin](plugin.md), „`Web:` und `sicht.json`“, und
[Server](benutzung/server.md), „Erkennung per IP“. Gebaut in
[`web/src/konto.ts`](../web/src/konto.ts) für den Abruf und in
[`web/src/ebenen.ts`](../web/src/ebenen.ts) für Liste und Figuren.

- **Liste:** „Mitspieler“ steht erst nach der Erkennung oben in der Liste
  der Ebenen, an nach Vorgabe und gemerkt wie eine Ebene
  (`heroicmap:mitspieler`). Ohne `layers.json` steht nur sie da.
- **Abruf:** `GET api/sicht.json` alle 2 s, nur erkannt, nur an und nur bei
  sichtbarer Seite; beim Zurückkehren auf den Tab sofort. Höchstens 256
  Spieler und 64 KiB; Namen bis 16 Zeichen, nur als Text. Eine `401` heisst
  abgemeldet.
- **Veraltet:** Ändert sich `jetzt` 15 s lang nicht, gemessen mit der Uhr der
  Seite, verschwinden alle Figuren. Die Uhr des Browsers wird nie mit der des
  Servers verglichen; das Plugin schreibt alle 5 s, auch ohne Bewegung. Ohne
  `jetzt`, also ohne Datei beim Server, gibt es keine.
- **Figuren:** je Spieler sein Gesicht aus dem Skin, sonst ein Punkt, mit
  dem Namen darunter; der Betrachter mit gelbem Rahmen, als Punkt gelb. Sie
  stehen auf der Mitte ihres Blocks, im iso auf der Oberfläche wie
  eine Nadel ohne `y`, in einem eigenen Pane über den Nadeln (590). Eine
  bekannte Figur wandert, statt neu zu entstehen; wer fehlt, verschwindet.
  Ohne Glättung zwischen zwei Abrufen.
- **Köpfe,** entschieden in
  [0114](entscheidungen/0114-koepfe-der-mitspieler.md): `kopf` in
  `sicht.json` nennt den SHA-256 des Gesichts unter `koepfe/` der Wurzel,
  nur mit genau 64 Zeichen hex. Die Karte holt es einmal je Seite, höchstens
  16 KiB, nur als PNG von 8 × 8, über `createImageBitmap`, und zeichnet es in
  eine Leinwand, je Pixel 2 · max(1, round(devicePixelRatio)) Pixel des
  Geräts. Ein neues Icon nur mit anderem Kopf, Namen oder
  `devicePixelRatio`. Ohne `kopf`, bei 404, zu gross oder nicht 8 × 8 bleibt
  der Punkt, mit einer Meldung je Kopf.
  - **Datenschutz:** Der Name der Datei ist der Hash des Bildes, nicht die
    UUID. Wer `sicht.json` nicht lesen darf, kann einem Kopf keinen Spieler
    zuordnen; Skins sind ohnehin öffentlich.

## Skins

Ein Skin gestaltet um die Karte und ihre UI, ohne ihre Logik zu kennen. Er
ist optional; der Betreiber wählt ihn beim Build. Koordinaten, Kopieren,
Sprung, Kompass, Umschalter und Stand wissen nichts von ihm. Warum so:
[0063](entscheidungen/0063-tablett-als-skin.md). Der einzige Skin bisher:
[Tablett](tablett.md), vorerst nur mit dem Marmor
([0079](entscheidungen/0079-tablett-vertagt-nur-marmor.md)).

- **Schalter:** `SKIN` nennt das Modul des Skins, einen Pfad ab `web/` oder
  ein Paket, etwa `SKIN=./skins/tablett npm run build`. Das Plugin `skin` in
  [`web/vite.config.ts`](../web/vite.config.ts) löst `virtual:skin` darauf
  auf. Ohne `SKIN` fällt der Import aus dem Bündel; es ist 64 Byte grösser
  als vor #112, siehe [Skin Tablett](messungen/2026-10-03-skin-tablett.md).
- **Laden:** `start` in `main.ts` lädt den Skin per `import()`, während
  `map.json` kommt, und ruft ihn an genau einer Stelle auf, bevor es die
  Ansicht setzt.
- **Schnittstelle:** [`web/src/skin-api.ts`](../web/src/skin-api.ts), nur
  Typen und `VERSION`. Ein Skin ist der Default-Export seines Moduls, vom
  Typ `Skin`:
  - Er bekommt einen `Kontext`: Karte, Container, Projektion samt
    `projiziere` und `k`, `maxZoom`, `area`, `seaLevel` und `minY` aus
    `map.json`, `fitZoom` und die Texte.
  - Er gibt eine `Antwort` zurück oder nichts. `ganzeKarte` sind die
    Grenzen, auf die die erste Ansicht und der Knopf ⌂ einpassen und nach
    denen sich die kleinste Stufe der Kacheln richtet.
  - Wer die Schnittstelle ändert, hebt `VERSION`. Ein Skin vergleicht sie
    mit `kontext.version` und bleibt bei einer anderen aus. Seit den
    Variablen der UI ist sie 2.
- **UI:** Farben, Rahmen, Hintergründe, Schrift und Abstände der UI stehen
  in CSS-Variablen; ihre Namen nennt `UiVariable` in `skin-api.ts`, ihre
  Vorgaben `:root` in [`web/src/style.css`](../web/src/style.css), mit den
  Werten von vor den Variablen. Auch die Knöpfe von Leaflet nehmen sie,
  gesperrt wie offen.
  - Ein Skin setzt sie in seinem Stylesheet unter seiner Klasse am
    Container. Was Variablen nicht fassen, etwa Rand und Bilder, hängt er an
    die Klassen der UI: `leaflet-bar` mit den Knöpfen für Zoom und ganze
    Karte, `kompass`, `baeume`, `leiste` mit den Koordinaten, `stand`,
    `lizenzen` und `ebenen` mit der Liste der Ebenen. Die Infotafel,
    `tafel`, hat feste Farben wie im Mod und nimmt keine Variablen; ein
    Skin kann sie über die Klasse trotzdem umgestalten. Die Namen von
    Nadeln und Bannern gehören zur Karte, nicht zur UI.
  - Abnahme: Kontrast nach WCAG AA, Ziele für Finger ab 24 px, sichtbarer
    Fokus, Tastatur wie ohne Skin. Die Smoke-Tests laufen mit und ohne
    Skin; ohne prüfen sie die Vorgaben.
- **Grenze,** geprüft von ESLint (`no-restricted-imports` in
  [`web/eslint.config.js`](../web/eslint.config.js)):
  - Ein Skin importiert nur aus seinem Ordner, Leaflet und
    `heroic-map-renderer/skin-api`, diese nur mit `import type`; den Namen
    kennt `paths` in `web/tsconfig.json`. Seine Tests dürfen dazu
    Playwright, Node und `web/tests/kamera.ts`.
  - Die Grundkarte importiert keinen Skin, und `virtual:skin` nur per
    `import()`.
- **Ordner** wie ein Paket: `web/skins/<name>/` mit `package.json`,
  `index.ts`, Stylesheet und Tests. Leaflet nimmt ein Skin aus `web/`
  (`resolve.dedupe`), auch wenn er ausserhalb liegt. Den Nachweis führt
  `web/skins/tablett/tests/auslagern.spec.ts`.
- **Bilder** nimmt ein Skin mit
  `import.meta.glob('./bilder/*.webp', { query: '?url&no-inline', … })`:
  Vite legt jedes als eigene Datei ab, und die Content-Security-Policy
  erlaubt sie über `default-src 'self'`. Als `data:`, was Vite bei kleinen
  Bildern sonst täte, verböte sie sie.
- **Skripte,** die einem Skin Bilder machen, liegen in seinem Ordner
  `werkzeug/` und laufen von Hand, nicht im Build; beim Tablett Python mit
  numpy und Pillow, siehe [Tablett](tablett.md), „Bilder aus der Vorlage“.
- **Texte** kommen aus der Build-Konfiguration: `titel` aus `SITE_TITLE`,
  dazu je `SKIN_TEXT_<NAME>` ein Eintrag `<name>`. Was nicht ins Repository
  gehört, etwa eine Domain, erreicht einen Skin nur so.
- **Tests:** Playwright baut dreimal: ohne Skin für das Projekt `grund` auf
  Port 4173, mit `SKIN=./skins/tablett` nach `web/dist-skin` für das
  Projekt `skin` auf 4175 und mit `SKIN=./skins/tablett/voll` nach
  `web/dist-tablett` für das Projekt `tablett` auf 4176, das ganze, vertagte
  Tablett ([0079](entscheidungen/0079-tablett-vertagt-nur-marmor.md)); die
  Ports lassen sich mit `PW_PORT` verschieben, siehe
  [Tests](entwicklung/tests.md), „Laufen lassen“. Die
  Smoke-Tests laufen ohne Skin und mit `skins/tablett`, die Tests eines
  Skins nur mit ihm, `karte.spec.ts` nur mit dem ganzen Tablett, Tests mit
  dem Tag `@ohne-skin` nur ohne.

## Ausliefern

`web/dist` ist die ganze Seite; statisch ausliefern reicht. Die Kacheln
liegen als `tiles/` daneben, oder `?tiles=` nennt ihren Pfad.

- **Selbst ausliefern** kann der Renderer: `--serve` mit der Wurzel der
  Kacheln und `--web` mit `web/dist`, samt den Headern unten, siehe
  [Server](benutzung/server.md).
- **Header:** Die Karte läuft unter einer strengen Content-Security-Policy
  ohne Ausnahmen für Inline-Skripte, Inline-Styles oder fremde Quellen. Die
  Header stehen an einer Stelle, in [`web/headers.json`](../web/headers.json),
  einem flachen JSON-Objekt Name → Wert. `preview.headers` in
  [`web/vite.config.ts`](../web/vite.config.ts) liest die Datei, und die
  Tests prüfen den Build darunter; der Server des Renderers (#151) nimmt sie
  per `include_str!`. Ein anderer Server setzt sie so oder strenger. Liegen die Kacheln auf einer anderen
  Domain als die Seite, brauchen `img-src` und `connect-src` diese Domain.
- **Abgebrochene Kacheln:** Beim Zoomen bricht Leaflet Kacheln ab, die noch
  laden, und setzt dafür ein GIF als `data:` in `src`. Das verletzte die
  CSP, bei jedem Zoomen viele Male. Die Karte nimmt darum eine Unterklasse
  `Kacheln` in [`web/src/main.ts`](../web/src/main.ts): Sie entfernt `src`,
  das bricht die Anfrage genauso ab und lädt nichts. `L.Util.emptyImageUrl`
  umzusetzen reicht nicht, Leaflet liest die Adresse aus einer Variable
  seines Moduls. Die drei Methoden folgen Leaflet 1.9.4; ein neues Leaflet
  braucht einen Blick auf sie.
- **Cache:** Ein neuer Lauf tauscht Kacheln unter derselben URL. Damit der
  Browser danach bald den neuen Stand zeigt, ohne je Besuch jede Kachel neu
  zu erfragen, nach [0125](entscheidungen/0125-kacheln-eine-minute-im-cache.md):
  - **Kacheln** (`*.webp` eines Baums): `Cache-Control: max-age=60` mit
    `ETag` oder `Last-Modified`. Eine Minute nimmt der Browser sie ohne
    Nachfrage aus dem Cache, danach fragt er nach, und für eine unveränderte
    kommt ein kurzes 304. So setzt es `--serve`; in nginx etwa
    `location ~ ^/tiles/(?!layers/).*\.webp$ { add_header Cache-Control "max-age=60"; }`, ohne die Bilder der Ebenen unter `layers/`.
    Mit `no-cache` kostete jede Kachel bei jedem Besuch einen Umlauf.
  - **Alles andere unter `tiles/`**, `map.json`, `trees.json`,
    `layers.json`, die Ebenen samt ihren Bildern und die Höhen, bleibt bei
    `Cache-Control: no-cache`.
  - **Ohne den Header** schätzt der Browser die Frische selbst, üblich 10 %
    der Zeit seit `Last-Modified` (RFC 9111, 4.2.2). Eine Kachel, die 30
    Tage unverändert war, zeigt er nach einem neuen Lauf bis etwa 3 Tage
    lang alt.
  - **Vite** liefert im Dev-Server und mit `npm run preview` schon so aus:
    `no-cache` mit `ETag`.
  - **`map.json`, `trees.json` und die Höhen** holt das Frontend selbst mit
    `cache: 'no-cache'`, gleich welche Header der Server setzt.
  - **Eine offene Seite** zeigt Kacheln, die sie schon geladen hat, bis zum
    Neuladen; der Browser fragt ein Bild der Seite nicht noch einmal nach.
- **Adresse, Titel, Beschreibung, Bild:** Der Betreiber setzt sie beim
  Build, etwa
  `SITE_URL=https://example.org/karte/ SITE_TITLE="Karte von …" npm run build`.

  | Variable | ohne Angabe | wofür |
  |---|---|---|
  | `SITE_URL` | keine Adresse | `canonical`, `og:url`, `og:image` als absolute Adresse und der Pfad in `robots.txt` |
  | `SITE_TITLE` | `Heroic Map Renderer` | `<title>`, `og:title`, die Überschrift für Screenreader |
  | `SITE_DESCRIPTION` | `Isometrische Karte einer Minecraft-Welt.` | `description`, `og:description` |
  | `SITE_IMAGE` | `vorschau.jpg` | Vorschau beim Teilen, relativ zu `SITE_URL` oder absolut |

  Leere Werte zählen wie keine. Ohne `SITE_URL` fehlen `canonical`,
  `og:url` und das Vorschaubild; Titel,
  Beschreibung und Icon bleiben. Die Adresse steht nie im Repository. Warum
  beim Build: [0048](entscheidungen/0048-seite-beim-build.md). Wie die
  Werte in die Seite kommen, auch zur Laufzeit: „Seitenangaben“.
- **Vorschaubild:** `public/vorschau.jpg`, 1200 × 630, ist ein Ausschnitt
  aus `docs/bilder/welt.webp`, der Testwelt; wie es entsteht, steht im
  Skill [`doku-bilder-rendern`](../skills/doku-bilder-rendern/SKILL.md). Wer seine Welt zeigen will,
  legt ein eigenes Bild neben die Seite und nennt es in `SITE_IMAGE`.
- **Icon:** `public/favicon.png` und `public/apple-touch-icon.png` sind die
  Ebene „Insel“ aus `docs/bilder/quellen/banner.aseprite`, ebenso aus dem
  Skill.
- **`robots.txt`** schreibt der Build: alles erlaubt ausser `tiles/`, damit
  Suchmaschinen die Seite finden, aber nicht jede Kachel abrufen.
  Erlaubt bleiben `tiles/trees.json`, `tiles/*/map.json` und für einen
  Baum ohne Liste `tiles/map.json`: Ohne sie rendert eine Suchmaschine nur
  die Meldung, dass die Karte nicht lädt. Die längere Regel gewinnt, `*`
  steht für beliebige Zeichen (RFC 9309). `robots.txt` wirkt nur im
  Wurzelverzeichnis einer Domain; der Pfad zählt deshalb ab dort, mit
  `SITE_URL=https://example.org/karte/` also etwa
  `Allow: /karte/tiles/trees.json` und `Disallow: /karte/tiles/`.

## Seitenangaben

Alle Tags der Seite stehen in [`web/index.html`](../web/index.html), mit
Markern. Der Build füllt sie aus `SITE_*` (siehe „Ausliefern“), der Server
des Renderers zur Laufzeit aus `--site-*`
([0085](entscheidungen/0085-seitenangaben-zur-laufzeit.md), #151).

- **Marker:** `%TITEL%`, `%BESCHREIBUNG%`, `%URL%` (absolut, mit `/` am
  Ende) und `%BILD%` (absolut). Ersetzt wird in einem Gang, die Werte
  HTML-maskiert; ein Marker in einem Wert bleibt stehen.
- **Blöcke:** `<!--mit-url-->…<!--/mit-url-->` mit `canonical` und
  `og:url`, darin `<!--mit-bild-->…<!--/mit-bild-->` mit `og:image`,
  `og:image:alt` und `twitter:card`. Ohne Wert fällt ein Block ganz weg, mit
  Wert nur seine beiden Kommentare.
- **Was der Build ablegt:** `index.html` gefüllt; `seite.html`, dieselbe
  Seite ungefüllt, mit den Namen der Dateien unter `assets/`; `robots.txt`
  und `robots.vorlage.txt` mit `%PFAD%`, dem Pfad von `%URL%`, ohne
  Adresse `/`. Das Plugin `seite` in
  [`web/vite.config.ts`](../web/vite.config.ts) füllt mit `fuelle`, im
  Devserver ebenso.
- **Der Server** füllt `seite.html` nur mit `--site-url`, `--site-title`
  und `--site-description` zusammen; `--site-image` ist frei, ohne fällt
  bei ihm der Bild-Block weg. Der Build nimmt ohne `SITE_IMAGE`
  `vorschau.jpg`.
- **Test:** `web/tests/seite.spec.ts` baut die Regel unabhängig vom Build
  nach und prüft, dass die gefüllte Vorlage `index.html` und `robots.txt`
  Byte für Byte gleicht, ohne und mit `SITE_URL`.

## Prüfen

```bash
cd web
npm run check     # tsc --noEmit
npm run lint      # ESLint
npm test          # Playwright, baut vorher und prüft den Build
```

ESLint prüft dazu mit einer eigenen Regel in
[`web/eslint.config.js`](../web/eslint.config.js), `eigen/jsdoc-doppelt`,
dass nie zwei JSDoc-Blöcke ohne Leerzeile aufeinander folgen: Der erste hinge
an nichts, etwa wenn eine Konstante zwischen ein JSDoc und seine Funktion
rutscht.

Die Tests: [Tests](entwicklung/tests.md). Lighthouse in der CI und lokal:
[CI](entwicklung/ci.md), „Lighthouse“.

## Was bleibt eine Näherung

- **Zellen aus 4 × 4 Spalten.** Die Höhenkarte kennt je Zelle nur den
  oberen Median ihrer 16 Spalten. An Hängen, Kanten und einzelnen Bäumen
  hält der Strahl deshalb zu früh oder zu spät, meist um wenige Blöcke. Wie
  oft: [2026-09-28, Höhen](messungen/2026-09-28-hoehen.md), „Auflösung“.
- **Überhänge.** Je Zelle gibt es nur eine Höhe. Läuft der Strahl unter
  einem Überhang hindurch, etwa unter dem Rand einer Baumkrone, hält er
  schon dort, obwohl das Bild den Boden dahinter zeigt. Drei Würfel sind
  etwa ein Block in jeder Achse; X und Z liegen dann zu gross. Wie oft, bei
  einer Höhe je Spalte:
  [2026-09-28, Höhen](messungen/2026-09-28-hoehen.md), „Überhänge“.
- **Nicht volle Blöcke** zählen wie ein voller Würfel. Wer knapp neben eine
  Blume zeigt, bekommt die Blume.
- **Was die Karte nicht zeigt, zählt mit.** Die Höhenkarte des Spiels
  zählt jeden Block ausser Luft: auch Barriere, Licht und Strukturleere,
  die unsichtbar sind, und Blöcke, die der Renderer leer lässt, etwa das
  End-Portal, siehe [Blockentities](renderer/blockentities.md), „Was
  fehlt“. Das ist selten.

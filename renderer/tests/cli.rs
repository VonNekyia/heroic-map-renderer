//! Prüft den CLI-Einstieg selbst, nicht nur die Bibliothek.
//!
//! Die Bibliothekstests setzen das Bildrechteck direkt. Der Weg dorthin
//! führt aber über `--center`, und der ist eine eigene Fehlerquelle.

mod common;

use std::collections::{BTreeMap, HashMap};
use std::ffi::OsStr;
use std::io::Read;
use std::path::{Path, PathBuf};
use std::process::{Command, Output, Stdio};
use std::time::{Duration, SystemTime};

use heroic_map_renderer::assets::{Assets, DimensionType};
use heroic_map_renderer::render::heights::{self, EMPTY, Heights};
use heroic_map_renderer::render::look::LOOK;
use heroic_map_renderer::render::rasterizer::{Light, Lightmap};
use heroic_map_renderer::render::stand::{ALTE_BUILDS, ZEICHENSTAND_1};
use heroic_map_renderer::render::{
    BLEND_DEFAULT, BiomeTable, ChunkCache, Kamera, Packen, Projection, SpriteSet, TILE, TileId,
    Verkleinern, encode_webp, pyramid, render_area, render_area_with, streifenbreite, survey,
};
use heroic_map_renderer::world::World;
use image::RgbaImage;
use rayon::prelude::*;
use tempfile::TempDir;

fn assets() -> PathBuf {
    PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("tests/fixtures/assets-base")
}

fn tempdir() -> TempDir {
    tempfile::tempdir().expect("Temporärverzeichnis")
}

/// Ein Baum in einer eigenen Wurzel, wie `--tiles` ihn anlegt. Die Tests
/// rechnen mit [`Baum::path`], dem Ordner des Baums; `export` gibt
/// `--tiles` die Wurzel darüber und prüft, dass der Lauf genau diesen Ordner
/// beschreibt.
struct Baum {
    wurzel: TempDir,
    pfad: PathBuf,
}

impl Baum {
    fn path(&self) -> &Path {
        &self.pfad
    }

    fn wurzel(&self) -> &Path {
        self.wurzel.path()
    }
}

/// Der Baum `name`, etwa `2x1-se`, in einer neuen Wurzel.
fn neuer_baum(name: &str) -> Baum {
    let wurzel = tempdir();
    let pfad = wurzel.path().join(name);
    Baum { wurzel, pfad }
}

/// Der Ordner, den ein Lauf mit diesen Schaltern unter der Wurzel
/// beschreibt: `<kamera>-<richtung>` mit `x` statt `:`, mit
/// `--cinematic` dahinter `-cinematic`; mit `--flat` `top-north-s-flat`.
fn baum_name(extra: &[&str]) -> String {
    if extra.contains(&"--flat") {
        return "top-north-s-flat".to_string();
    }
    let wert = |schalter: &str| {
        extra
            .iter()
            .position(|&a| a == schalter)
            .map(|i| extra[i + 1].to_string())
    };
    // Gekürzt wie im Renderer: 8:6 schreibt nach 4x3-se.
    let kamera = wert("--camera").map_or(Kamera::ZWEI_ZU_EINS, |k| Kamera::parse(&k).unwrap());
    let richtung = wert("--direction")
        .unwrap_or_else(|| (if kamera.genordet() { "s" } else { "se" }).to_string());
    let look = if extra.contains(&"--cinematic") {
        "-cinematic"
    } else {
        ""
    };
    format!("{}-{richtung}{look}", kamera.to_string().replace(':', "x"))
}

/// Ruft die Binärdatei auf.
fn cli(args: &[&OsStr]) -> Output {
    Command::new(env!("CARGO_BIN_EXE_heroic-map-renderer"))
        .args(args)
        .output()
        .expect("heroic-map-renderer starten")
}

/// Kachelexport über die Binärdatei, genau mit diesen Schaltern, in den
/// Baum `out`: `--tiles` bekommt die Wurzel darüber.
fn export(welt: &Path, out: &Path, extra: &[&str]) -> Output {
    let wurzel = wurzel_von(out, extra);
    let mut args: Vec<&OsStr> = vec![
        OsStr::new("--world"),
        welt.as_ref(),
        OsStr::new("--assets"),
        assets_ref(),
        OsStr::new("--tiles"),
        wurzel.as_ref(),
    ];
    args.extend(extra.iter().map(OsStr::new));
    cli(&args)
}

/// Die Wurzel über dem Baum `out`; der Ordner muss zu Kamera und Richtung
/// in `extra` passen, sonst schriebe der Lauf woandershin.
fn wurzel_von<'a>(out: &'a Path, extra: &[&str]) -> &'a Path {
    let name = baum_name(extra);
    assert_eq!(
        out.file_name().and_then(|n| n.to_str()),
        Some(name.as_str()),
        "der Lauf schreibt nach {name}, der Test liest {}",
        out.display()
    );
    out.parent().expect("ein Baum liegt in einer Wurzel")
}

/// Kachelexport über die Binärdatei. Ohne eigenes `--native-levels` mit
/// allen nativen Stufen, die der scale hergibt: bei 16 zwei, bei 12 keine.
/// So prüfen die Tests beide Wege, den nativen und das Verkleinern.
fn tiles(welt: &Path, out: &Path, extra: &[&str]) -> Output {
    if extra.contains(&"--native-levels") || extra.contains(&"--flat") {
        return export(welt, out, extra);
    }
    let mut mit = vec!["--native-levels", "9"];
    mit.extend(extra);
    export(welt, out, &mit)
}

/// `assets()` als geliehener Pfad — die Binärdatei bekommt ihn mehrfach.
fn assets_ref() -> &'static OsStr {
    use std::sync::OnceLock;
    static PFAD: OnceLock<PathBuf> = OnceLock::new();
    PFAD.get_or_init(assets).as_os_str()
}

fn gelungen(out: &Output) -> &Output {
    assert!(
        out.status.success(),
        "Lauf fehlgeschlagen:\n{}\n{}",
        String::from_utf8_lossy(&out.stdout),
        String::from_utf8_lossy(&out.stderr)
    );
    out
}

/// Alle geschriebenen Kacheln als `<z>/<x>/<y>.webp`, sortiert.
fn dateien(dir: &Path) -> Vec<String> {
    let mut out = Vec::new();
    let mut stapel = vec![(dir.to_path_buf(), String::new())];
    while let Some((pfad, prefix)) = stapel.pop() {
        for eintrag in std::fs::read_dir(&pfad).into_iter().flatten().flatten() {
            let name = eintrag.file_name().to_string_lossy().into_owned();
            let rel = if prefix.is_empty() {
                name
            } else {
                format!("{prefix}/{name}")
            };
            if eintrag.path().is_dir() {
                stapel.push((eintrag.path(), rel));
            } else if rel.ends_with(".webp") {
                out.push(rel);
            }
        }
    }
    out.sort();
    out
}

/// Die feinste Zoomstufe, wie `map.json` sie nennt.
fn max_zoom(dir: &Path) -> u32 {
    let text = std::fs::read_to_string(dir.join("map.json")).expect("map.json lesen");
    let info: serde_json::Value = serde_json::from_str(&text).expect("map.json auswerten");
    info["maxZoom"].as_u64().expect("maxZoom") as u32
}

/// Alle Ausgabedateien mit Inhalt, `map.json` und die Höhen eingeschlossen.
fn schnappschuss(dir: &Path) -> BTreeMap<String, Vec<u8>> {
    dateien(dir)
        .into_iter()
        .chain(std::iter::once("map.json".to_string()))
        .chain(hoehen(dir))
        .filter(|rel| dir.join(rel).is_file())
        .map(|rel| {
            let inhalt = std::fs::read(dir.join(&rel)).expect("Ausgabedatei lesen");
            (rel, inhalt)
        })
        .collect()
}

/// Wo die Höhen eines Baums liegen, relativ zu ihm: unter der Wurzel
/// `../heights`, in einem Baum der alten Ablage `heights`.
fn hoehen_ordner(dir: &Path) -> &'static str {
    if dir.join("heights").is_dir() {
        "heights"
    } else {
        "../heights"
    }
}

/// Die Dateien der Höhen als `../heights/<x>.<z>.bin`, in einem Baum der
/// alten Ablage `heights/<x>.<z>.bin`, sortiert.
fn hoehen(dir: &Path) -> Vec<String> {
    let ordner = hoehen_ordner(dir);
    let mut namen: Vec<String> = std::fs::read_dir(dir.join(ordner))
        .into_iter()
        .flatten()
        .flatten()
        .map(|eintrag| format!("{ordner}/{}", eintrag.file_name().to_string_lossy()))
        .collect();
    namen.sort();
    namen
}

/// Die Höhen der Region (rx, rz) des Baums.
fn hoehen_von(dir: &Path, rx: i32, rz: i32) -> Heights {
    let pfad = dir
        .join(hoehen_ordner(dir))
        .join(heights::path_of(rx, rz).trim_start_matches("heights/"));
    let daten = std::fs::read(&pfad).unwrap_or_else(|e| panic!("{} lesen: {e}", pfad.display()));
    Heights::decode(&daten, heights::CELL).unwrap()
}

/// Eine Kopie des Baums samt Höhen in einer neuen Wurzel.
fn kopie(dir: &Path) -> Baum {
    let ziel = neuer_baum(dir.file_name().unwrap().to_str().unwrap());
    for (rel, inhalt) in schnappschuss(dir) {
        let pfad = ziel.path().join(rel);
        std::fs::create_dir_all(pfad.parent().unwrap()).unwrap();
        std::fs::write(pfad, inhalt).unwrap();
    }
    ziel
}

/// Die Kacheln einer Zoomstufe.
fn kacheln(dir: &Path, z: u32) -> BTreeMap<TileId, PathBuf> {
    let mut out = BTreeMap::new();
    let vorsatz = format!("{z}/");
    for rel in dateien(dir) {
        let Some(rest) = rel.strip_prefix(&vorsatz) else {
            continue;
        };
        let (x, y) = rest.split_once('/').expect("<x>/<y>.webp");
        let tile = TileId {
            x: x.parse().expect("Kachel-x"),
            y: y.trim_end_matches(".webp").parse().expect("Kachel-y"),
        };
        out.insert(tile, dir.join(&rel));
    }
    out
}

fn bild(path: &Path) -> RgbaImage {
    image::open(path)
        .unwrap_or_else(|e| panic!("{} lesen: {e}", path.display()))
        .into_rgba8()
}

/// Eine Treppenlandschaft über mehrere Chunks. Der entfernte Chunk
/// bekommt einen eigenen Block: fehlt dessen Sprite in der Tabelle,
/// verschwindet er lautlos statt einen Fehler zu werfen.
fn gelaende(x: i32, y: i32, z: i32) -> &'static str {
    let hoehe = 3 + x.rem_euclid(16) / 4 + z.rem_euclid(16) / 4;
    if y >= hoehe {
        "minecraft:air"
    } else if x >= 32 {
        "minecraft:stone"
    } else if y < 3 {
        "minecraft:einfarbig"
    } else {
        "minecraft:blauwuerfel"
    }
}

/// Baut eine kleine Szene um `anker` und rendert sie über die echte
/// Binärdatei. Zurück kommen die Pixel.
fn render(anker: i32) -> Vec<u8> {
    let dir = tempfile::tempdir().expect("Temporärverzeichnis");
    let chunk = anker >> 4;
    common::write_world(dir.path(), &[(chunk, chunk)], |x, y, z| {
        match (x - anker, y, z - anker) {
            (8, 4, 8) => "minecraft:einfarbig",
            (9, 4, 8) => "minecraft:blauwuerfel",
            (8, 4, 9) => "minecraft:stone",
            _ => "minecraft:air",
        }
    });

    let bild = dir.path().join("karte.png");
    let mitte = (anker + 8).to_string();
    let ausgabe = Command::new(env!("CARGO_BIN_EXE_heroic-map-renderer"))
        .arg("--world")
        .arg(dir.path())
        .arg("--assets")
        .arg(assets())
        .arg("--render")
        .arg(&bild)
        .arg("--center")
        .arg(&mitte)
        .arg(&mitte)
        .args(["--size", "128", "--scale", "32"])
        .output()
        .expect("heroic-map-renderer starten");
    assert!(
        ausgabe.status.success(),
        "Renderlauf fehlgeschlagen:\n{}",
        String::from_utf8_lossy(&ausgabe.stderr)
    );

    image::open(&bild)
        .expect("gerendertes PNG lesen")
        .into_rgba8()
        .into_raw()
}

/// Dieselbe Szene weit draussen muss dasselbe Bild ergeben. `--center`
/// nimmt Weltkoordinaten entgegen; ab 2^24 kann f32 benachbarte Blöcke
/// nicht mehr unterscheiden, und die Bildmitte rutscht auf den Nachbarn.
///
/// Der Anker ist ungerade gewählt: jenseits von 2^24 liegen die
/// darstellbaren f32-Werte zwei auseinander, gerade Koordinaten kämen also
/// zufällig heil durch.
#[test]
fn center_verliert_weit_draussen_keine_praezision() {
    assert_eq!(render(0), render((1 << 24) + 1));
}

/// Eine Kachel aus einem begrenzten Export muss Byte für Byte der
/// gleichnamigen Kachel aus dem Vollexport gleichen.
///
/// Der Vorlauf bekommt einen Ausschnitt, ausgegeben werden aber immer ganze
/// Kacheln. Wer den Vorlauf nicht auf die Kachelgrenzen aufrundet, lässt
/// Chunks weg, die in derselben Kachel liegen — und deren Blöcke fehlen
/// dann im Bild, ohne dass ein Fehler auftaucht.
///
/// Der Aufbau ist mit Absicht so gewählt: Chunk (2, 2) liegt bei scale 16
/// rund 190 Pixel unter Chunk (0, 0) — weit ausserhalb des vier Pixel
/// breiten Ausschnitts, aber in derselben 256er Kachel. Und er besteht aus
/// einem Block, den der nahe Chunk nicht hat.
#[test]
fn ausschnitt_liefert_dieselben_kacheln_wie_der_vollexport() {
    let welt = tempdir();
    common::write_world(welt.path(), &[(0, 0), (2, 2)], gelaende);

    let ganz = neuer_baum("2x1-se");
    let teil = neuer_baum("2x1-se");
    gelungen(&tiles(welt.path(), ganz.path(), &["--scale", "16"]));
    gelungen(&tiles(
        welt.path(),
        teil.path(),
        &["--scale", "16", "--center", "4", "8", "--size", "4"],
    ));

    // Die Zoomnummern müssen übereinstimmen: sie hängen an der Welt, nicht
    // am Ausschnitt.
    let basis = max_zoom(ganz.path());
    assert_eq!(max_zoom(teil.path()), basis, "Ausschnitt nummeriert anders");

    let vorsatz = format!("{basis}/");
    let geschrieben: Vec<String> = dateien(teil.path())
        .into_iter()
        .filter(|rel| rel.starts_with(&vorsatz))
        .collect();
    assert!(
        !geschrieben.is_empty(),
        "der Ausschnitt schrieb keine Basis"
    );
    for rel in geschrieben {
        let aus_teil = std::fs::read(teil.path().join(&rel)).unwrap();
        let aus_ganz = std::fs::read(ganz.path().join(&rel))
            .unwrap_or_else(|_| panic!("{rel} fehlt im Vollexport"));
        assert_eq!(
            aus_teil, aus_ganz,
            "{rel} unterscheidet sich zwischen Ausschnitt und Vollexport"
        );
    }
}

/// Ein zweiter Lauf in dasselbe Verzeichnis darf keine Kachel stehen
/// lassen, die inzwischen leer ist.
#[test]
fn zweiter_lauf_raeumt_leer_gewordene_kacheln_weg() {
    let out = neuer_baum("2x1-se");

    let voll = tempdir();
    common::write_world(voll.path(), &[(0, 0)], |x, y, z| {
        if (x, y, z) == (8, 4, 8) {
            "minecraft:einfarbig"
        } else {
            "minecraft:air"
        }
    });
    gelungen(&tiles(voll.path(), out.path(), &["--scale", "16"]));
    assert!(
        !dateien(out.path()).is_empty(),
        "erster Lauf schrieb nichts"
    );

    // Derselbe Block, aber vollständig durchsichtig: die Kachel wird leer.
    let leer = tempdir();
    common::write_world(leer.path(), &[(0, 0)], |x, y, z| {
        if (x, y, z) == (8, 4, 8) {
            "minecraft:durchsichtig"
        } else {
            "minecraft:air"
        }
    });
    gelungen(&tiles(leer.path(), out.path(), &["--scale", "16"]));
    assert_eq!(
        dateien(out.path()),
        Vec::<String>::new(),
        "die alten Kacheln stehen noch da"
    );
}

/// Verschwindet ein Chunk aus der Welt, etwa weil ein Editor ihn
/// zurückgesetzt hat, sieht der Vorlauf ihn nicht mehr. Mit --prune müssen
/// seine alten Kacheln trotzdem weg, auf jeder Stufe: danach gleicht der
/// Baum einem frischen Export. Bei scale 16 mit nativen Stufen, bei 12
/// ohne; dort stapelt die Pyramide direkt auf der Basis, während die
/// veralteten Kacheln noch dastehen.
#[test]
fn verschwundener_chunk_verschwindet_auf_jeder_stufe() {
    let alt = tempdir();
    common::write_world(alt.path(), &[(0, 0), (6, 6)], zwei_bloecke);
    let neu = tempdir();
    common::write_world(neu.path(), &[(0, 0)], zwei_bloecke);

    for scale in ["16", "12"] {
        let baum = neuer_baum("2x1-se");
        gelungen(&tiles(alt.path(), baum.path(), &["--scale", scale]));
        let vorher = dateien(baum.path());
        let ausgabe = tiles(neu.path(), baum.path(), &["--scale", scale, "--prune"]);
        let text = String::from_utf8_lossy(&gelungen(&ausgabe).stdout).into_owned();
        // Angesagt wird vor der Basis: bis zum Ende bleibt Zeit für Strg+C.
        let ansage = text.find("Aufräumen:").expect("keine Ansage");
        assert!(ansage < text.find("Kacheln:").unwrap(), "{text}");
        let voll = neuer_baum("2x1-se");
        gelungen(&tiles(neu.path(), voll.path(), &["--scale", scale]));

        let soll = schnappschuss(voll.path());
        assert!(
            vorher.len() > soll.len(),
            "scale {scale}: der Chunk hatte keine eigenen Kacheln: {vorher:?}"
        );
        assert_eq!(schnappschuss(baum.path()), soll, "scale {scale}");
    }
}

fn zwei_bloecke(x: i32, y: i32, z: i32) -> &'static str {
    match (x, y, z) {
        (8, 4, 8) => "minecraft:einfarbig",
        (104, 4, 104) => "minecraft:blauwuerfel",
        _ => "minecraft:air",
    }
}

/// Ohne --prune bleiben Kacheln stehen, die kein Chunk mehr berührt: einer
/// Teilkopie der Welt fehlt vieles, und der Lauf leerte sonst den Baum. Er
/// zählt sie, sagt, wie sie weggehen, und dass das nur mit der
/// vollständigen Welt geht: bei einer Teilkopie zerstörte der Schalter.
#[test]
fn ohne_prune_bleiben_kacheln_ohne_chunk_stehen() {
    let alt = tempdir();
    common::write_world(alt.path(), &[(0, 0), (6, 6)], zwei_bloecke);
    let neu = tempdir();
    common::write_world(neu.path(), &[(0, 0)], zwei_bloecke);

    let baum = neuer_baum("2x1-se");
    gelungen(&tiles(alt.path(), baum.path(), &["--scale", "16"]));
    let basis = kacheln(baum.path(), max_zoom(baum.path()));
    let ausgabe = tiles(neu.path(), baum.path(), &["--scale", "16"]);
    let text = String::from_utf8_lossy(&gelungen(&ausgabe).stdout);
    assert!(
        text.contains(
            "2 von 4 Basiskacheln berührt kein Chunk dieser Welt mehr; sie bleiben stehen"
        ),
        "{text}"
    );
    assert!(
        text.contains("--prune entfernt sie, aber nur mit der vollständigen Welt"),
        "{text}"
    );
    assert_eq!(kacheln(baum.path(), max_zoom(baum.path())), basis);
}

/// Bricht ein Lauf mit --prune erst beim Entfernen ab, stehen Kacheln ohne
/// Chunk noch da: entfernt wird von der gröbsten Stufe bis zur Basis. Ihre
/// Eltern sind dann schon fort. Der nächste Lauf baut sie nach, auch einer
/// ohne --prune, und einer mit ihm räumt auf. Früher fand nach einem
/// solchen Abbruch kein Lauf mehr ihre Eltern.
///
/// Der Stein bei (200, 4, 8) liegt weit rechts vom ersten Block: seine
/// Eltern teilt er zwei Stufen lang mit niemandem. Er liegt auf der Grenze
/// zweier Basiskacheln. Den Abbruch erzwingt ein Verzeichnis an der Stelle
/// der ersten, die zweite steht danach ohne Eltern da.
#[test]
fn abgebrochenes_aufraeumen_heilt_im_naechsten_lauf() {
    let block = |x, y, z| match (x, y, z) {
        (8, 4, 8) => "minecraft:einfarbig",
        (200, 4, 8) => "minecraft:blauwuerfel",
        _ => "minecraft:air",
    };
    let alt = tempdir();
    common::write_world(alt.path(), &[(0, 0), (12, 0)], block);
    let neu = tempdir();
    common::write_world(neu.path(), &[(0, 0)], block);
    let voll = neuer_baum("2x1-se");
    gelungen(&tiles(neu.path(), voll.path(), &["--scale", "16"]));

    let baum = neuer_baum("2x1-se");
    gelungen(&tiles(alt.path(), baum.path(), &["--scale", "16"]));
    let z = max_zoom(baum.path());
    let soll = kacheln(voll.path(), z);
    let stein: Vec<PathBuf> = kacheln(baum.path(), z)
        .into_iter()
        .filter(|(tile, _)| !soll.contains_key(tile))
        .map(|(_, pfad)| pfad)
        .collect();
    assert_eq!(stein.len(), 2, "{stein:?}");
    std::fs::remove_file(&stein[0]).unwrap();
    std::fs::create_dir(&stein[0]).unwrap();

    let ausgabe = tiles(neu.path(), baum.path(), &["--scale", "16", "--prune"]);
    assert!(
        !ausgabe.status.success(),
        "der Lauf hätte an {} scheitern müssen",
        stein[0].display()
    );
    std::fs::remove_dir(&stein[0]).unwrap();
    assert!(stein[1].is_file());
    assert_eq!(waisen(baum.path()), [format!("{z}/6/3")]);
    gelungen(&tiles(neu.path(), baum.path(), &["--scale", "16"]));
    assert_eq!(waisen(baum.path()), Vec::<String>::new());
    gelungen(&tiles(
        neu.path(),
        baum.path(),
        &["--scale", "16", "--prune"],
    ));
    assert_eq!(schnappschuss(baum.path()), schnappschuss(voll.path()));
}

/// Auch ein Ausschnitt baut fehlende Eltern nach, bei einer groben Kachel,
/// die er nur anschneidet. So steht der Baum nach einem Ausschnitt mit
/// --prune, der beim Aufräumen abbrach: die Elternkachel über dem alten
/// Block links ist fort, der Block noch da; der Test entfernt sie von Hand.
/// Der Ausschnitt reicht über den alten Block und den neuen rechts daneben,
/// die Kachel über dem alten beginnt links ausserhalb. Bei scale 12 ist
/// jede Stufe über der Basis verkleinert.
#[test]
fn ausschnitt_heilt_auch_angeschnittene_waisen() {
    let block = |x, y, z| match (x, y, z) {
        (85, 4, -60) => "minecraft:blauwuerfel",
        (115, 4, -85) => "minecraft:einfarbig",
        _ => "minecraft:air",
    };
    let alt = tempdir();
    common::write_world(alt.path(), &[(5, -4), (7, -6)], block);
    let neu = tempdir();
    common::write_world(neu.path(), &[(7, -6)], block);
    let voll = neuer_baum("2x1-se");
    gelungen(&tiles(neu.path(), voll.path(), &["--scale", "12"]));
    let baum = neuer_baum("2x1-se");
    gelungen(&tiles(alt.path(), baum.path(), &["--scale", "12"]));
    let z = max_zoom(baum.path());
    let basis: Vec<TileId> = kacheln(baum.path(), z).into_keys().collect();
    assert_eq!(basis, [TileId { x: 3, y: 0 }, TileId { x: 4, y: 0 }]);
    std::fs::remove_file(baum.path().join(format!("{}/0/0.webp", z - 2))).unwrap();
    assert_eq!(waisen(baum.path()), [format!("{}/1/0", z - 1)]);

    let ausschnitt = ["--scale", "12", "--center", "107", "-64", "--size", "16"];
    gelungen(&tiles(neu.path(), baum.path(), &ausschnitt));
    assert_eq!(waisen(baum.path()), Vec::<String>::new());
    let mut mit = ausschnitt.to_vec();
    mit.push("--prune");
    gelungen(&tiles(neu.path(), baum.path(), &mit));
    assert_eq!(schnappschuss(baum.path()), schnappschuss(voll.path()));
}

/// Auch einer Waise auf einer nativen Stufe baut der nächste Lauf die
/// Elternkachel nach, aus der Welt. So steht der Baum, wenn ein Lauf mit
/// --prune beim Aufräumen zwischen zwei Stufen abbrach: entfernt wird von
/// der gröbsten an. Der Test entfernt die Kachel zwei Stufen über dem
/// Stein von Hand, den der Lauf danach nicht mehr in der Welt findet. Bei
/// scale 16 sind beide Stufen über der Basis nativ.
#[test]
fn waise_auf_nativer_stufe_bekommt_eltern() {
    let block = |x, y, z| match (x, y, z) {
        (8, 4, 8) => "minecraft:einfarbig",
        (200, 4, 8) => "minecraft:blauwuerfel",
        _ => "minecraft:air",
    };
    let alt = tempdir();
    common::write_world(alt.path(), &[(0, 0), (12, 0)], block);
    let neu = tempdir();
    common::write_world(neu.path(), &[(0, 0)], block);
    let baum = neuer_baum("2x1-se");
    gelungen(&tiles(alt.path(), baum.path(), &["--scale", "16"]));
    let z = max_zoom(baum.path());
    std::fs::remove_file(baum.path().join(format!("{}/1/0.webp", z - 2))).unwrap();
    assert_eq!(
        waisen(baum.path()),
        [format!("{}/2/1", z - 1), format!("{}/3/1", z - 1)]
    );
    gelungen(&tiles(neu.path(), baum.path(), &["--scale", "16"]));
    assert_eq!(waisen(baum.path()), Vec::<String>::new());
}

/// Auch über einer Fläche ohne Chunk baut ein Lauf ohne --prune fehlende
/// Eltern nach. So steht der Baum, wenn ein Lauf mit --prune dort beim
/// Aufräumen abbrach; der Test entfernt die Stufe über dem Stein von Hand.
/// Früher brach der Lauf vorher mit „keine Kachel enthält etwas“ ab. Mit
/// nativen Stufen rundet der Ausschnitt auf ihr Raster auf und heilt beide
/// Waisen, ohne sie nur die in seiner eigenen Kachel.
#[test]
fn leerer_ausschnitt_heilt_waisen() {
    let block = |x, y, z| match (x, y, z) {
        (8, 4, 8) => "minecraft:einfarbig",
        (200, 4, 8) => "minecraft:blauwuerfel",
        _ => "minecraft:air",
    };
    let alt = tempdir();
    common::write_world(alt.path(), &[(0, 0), (12, 0)], block);
    let neu = tempdir();
    common::write_world(neu.path(), &[(0, 0)], block);
    for native in ["9", "0"] {
        let schalter = ["--scale", "16", "--native-levels", native];
        let baum = neuer_baum("2x1-se");
        gelungen(&tiles(alt.path(), baum.path(), &schalter));
        let z = max_zoom(baum.path());
        for x in [2, 3] {
            std::fs::remove_file(baum.path().join(format!("{}/{x}/1.webp", z - 1))).unwrap();
        }
        assert_eq!(
            waisen(baum.path()),
            [format!("{z}/5/3"), format!("{z}/6/3")]
        );

        let ausschnitt = [&schalter[..], &["--center", "200", "8", "--size", "1"]].concat();
        let ausgabe = tiles(neu.path(), baum.path(), &ausschnitt);
        let text = String::from_utf8_lossy(&gelungen(&ausgabe).stdout).into_owned();
        assert!(text.contains("sie bleiben stehen"), "{text}");
        let bleiben = match native {
            "0" => vec![format!("{z}/5/3")],
            _ => Vec::new(),
        };
        assert_eq!(waisen(baum.path()), bleiben, "--native-levels {native}");
    }
}

/// Ein Ausschnitt heilt nur Waisen, die er berührt; eine direkt daneben
/// bleibt, wie sie ist. Er liegt links vom Bildursprung, bei Pixel -1024
/// bis 0. Dort rundet `div_euclid` anders als eine Division, die zur Null
/// hin kürzt, und die nähme die Spalte rechts daneben mit. In ihr steht der
/// zweite Block, seiner Basiskachel fehlt die Elternkachel. Nähme der
/// Ausschnitt sie mit, renderte er die Elternkachel mit einer
/// Sprite-Tabelle ohne diesen Block, und sie zeigte nichts. Bei scale 16
/// mit nativen Stufen.
#[test]
fn ausschnitt_laesst_waisen_daneben_stehen() {
    let welt = tempdir();
    common::write_world(welt.path(), &[(0, 4), (2, 1)], |x, y, z| match (x, y, z) {
        (0, 4, 64) => "minecraft:einfarbig",
        (40, 4, 24) => "minecraft:blauwuerfel",
        _ => "minecraft:air",
    });
    let baum = neuer_baum("2x1-se");
    gelungen(&tiles(welt.path(), baum.path(), &["--scale", "16"]));
    let z = max_zoom(baum.path());
    std::fs::remove_file(baum.path().join(format!("{}/0/0.webp", z - 1))).unwrap();
    assert_eq!(waisen(baum.path()), [format!("{z}/0/0")]);
    let vorher = schnappschuss(baum.path());

    let ausschnitt = ["--scale", "16", "--center", "0", "64", "--size", "16"];
    let ausgabe = tiles(welt.path(), baum.path(), &ausschnitt);
    let text = String::from_utf8_lossy(&gelungen(&ausgabe).stdout).into_owned();
    assert!(!text.contains("berührt kein Chunk"), "{text}");
    assert_eq!(schnappschuss(baum.path()), vorher);
}

/// Ohne --prune bleiben Kacheln ohne Chunk stehen, und mit ihnen ihre
/// Eltern. Rendert eine native Elternkachel leer, weil der Rest der Welt
/// dort nichts mehr hat, bleibt sie durchsichtig stehen. Früher verschwand
/// sie, und die Kachel darunter stand ohne Eltern. Hier ist der Stein aus
/// Chunk (1, -1) fort, bei scale 16 in Basiskachel (1, -1), bei 32 in
/// (2, -1). Seine Elternkachel teilt er mit Vorlaufkacheln des ersten
/// Chunks, die leer rendern: bei 16 auf der ersten nativen Stufe, bei 32
/// auf der zweiten. Ohne native Stufen verkleinert der Lauf auch den Stein.
#[test]
fn ohne_prune_bleibt_keine_kachel_ohne_eltern() {
    let block = |x, y, z| match (x, y, z) {
        (8, 4, 8) => "minecraft:einfarbig",
        (24, 12, -10) => "minecraft:blauwuerfel",
        _ => "minecraft:air",
    };
    let alt = tempdir();
    common::write_world(alt.path(), &[(0, 0)], block);
    common::write_world(alt.path(), &[(1, -1)], block);
    let neu = tempdir();
    common::write_world(neu.path(), &[(0, 0)], block);
    for (scale, stein) in [
        ("16", TileId { x: 1, y: -1 }),
        ("32", TileId { x: 2, y: -1 }),
    ] {
        for native in ["9", "0"] {
            let schalter = ["--scale", scale, "--native-levels", native];
            let fall = format!("scale {scale}, --native-levels {native}");
            let baum = neuer_baum("2x1-se");
            gelungen(&tiles(alt.path(), baum.path(), &schalter));
            let z = max_zoom(baum.path());
            assert!(kacheln(baum.path(), z).contains_key(&stein), "{fall}");
            gelungen(&tiles(neu.path(), baum.path(), &schalter));
            assert!(kacheln(baum.path(), z).contains_key(&stein), "{fall}");
            assert_eq!(waisen(baum.path()), Vec::<String>::new(), "{fall}");
        }
    }
}

/// Eine Kachel, die leer geworden ist, verschwindet erst am Ende des Laufs,
/// zeigt aber schon ab dem Rendern nichts mehr: ein späterer Ausschnitt
/// nähme sonst ihren alten Inhalt in die Elternkachel. Nach einem Abbruch
/// ist deshalb jede leer gewordene Kachel entweder durchsichtig, weil schon
/// gerendert, oder unverändert alt, weil nicht erreicht. Der nächste Lauf
/// heilt beides. Der zweite Block bei (0, 4, 0) reicht in die Kacheln
/// (-1, -1) und (0, -1) der Basis und der Stufe darüber, der erste nicht,
/// auch wenn der Vorlauf sie nennt. Den Abbruch erzwingt ein Verzeichnis an
/// der Stelle einer Kachel des ersten Blocks zwei Stufen über der Basis.
/// Bei scale 16 sind beide Stufen darüber nativ, bei 12 verkleinert.
/// Auf einem Thread prüft der Test die strenge Form, alle durchsichtig:
/// Dort ist bis zum Abbruch alles darunter erreicht, denn die Basis rendert
/// (0, 0) zuletzt, und die vier Kacheln der gröbsten nativen Stufe liegen
/// in einem Band, das die feinere Stufe vor der gröberen rendert. Auf vier
/// Threads hat jeder sein eigenes Stück, bei scale 16 ein Band je Kachel.
/// Bricht einer ab, bevor ein anderer begonnen hat, fängt der nicht mehr an
/// (`verteile`), und dessen Kacheln bleiben unverändert alt.
#[test]
fn leer_gewordene_kachel_zeigt_nach_abbruch_nichts() {
    let alt = tempdir();
    common::write_world(alt.path(), &[(0, 0)], |x, y, z| match (x, y, z) {
        (8, 4, 8) => "minecraft:einfarbig",
        (0, 4, 0) => "minecraft:blauwuerfel",
        _ => "minecraft:air",
    });
    let neu = tempdir();
    common::write_world(neu.path(), &[(0, 0)], |x, y, z| match (x, y, z) {
        (8, 4, 8) => "minecraft:einfarbig",
        _ => "minecraft:air",
    });
    let leer_geworden = [TileId { x: -1, y: -1 }, TileId { x: 0, y: -1 }];
    for scale in ["16", "12"] {
        let voll = neuer_baum("2x1-se");
        gelungen(&tiles(neu.path(), voll.path(), &["--scale", scale]));
        for threads in [1, 4] {
            let fall = format!("scale {scale}, {threads} Threads");
            let baum = neuer_baum("2x1-se");
            gelungen(&tiles(alt.path(), baum.path(), &["--scale", scale]));
            let z = max_zoom(baum.path());
            let stufen = [z, z - 1];
            let mut vorher = BTreeMap::new();
            for (stufe, tile) in stufen.iter().flat_map(|&s| leer_geworden.map(|t| (s, t))) {
                let pfad = kacheln(baum.path(), stufe)[&tile].clone();
                assert!(
                    bild(&pfad).pixels().any(|p| p.0[3] > 0),
                    "{fall}: {stufe} {tile:?}"
                );
                assert!(!kacheln(voll.path(), stufe).contains_key(&tile), "{fall}");
                vorher.insert((stufe, tile), (std::fs::read(&pfad).unwrap(), pfad));
            }
            let sperre = baum.path().join(format!("{}/0/0.webp", z - 2));
            std::fs::remove_file(&sperre).unwrap();
            std::fs::create_dir(&sperre).unwrap();
            let schalter = ["--native-levels", "9", "--scale", scale];
            let ausgabe = export_auf(threads, neu.path(), baum.path(), &schalter);
            assert!(!ausgabe.status.success(), "{fall}: kein Abbruch");
            for ((stufe, tile), (bytes, pfad)) in &vorher {
                let durchsichtig = bild(pfad).pixels().all(|p| p.0[3] == 0);
                let unberuehrt = threads > 1 && std::fs::read(pfad).unwrap() == *bytes;
                assert!(
                    durchsichtig || unberuehrt,
                    "{fall}: {stufe} {tile:?} zeigt noch den alten Inhalt"
                );
            }
            std::fs::remove_dir(&sperre).unwrap();
            gelungen(&tiles(neu.path(), baum.path(), &["--scale", scale]));
            assert_eq!(
                schnappschuss(baum.path()),
                schnappschuss(voll.path()),
                "{fall}"
            );
        }
    }
}

/// Die Ansage mit --prune steht vor der ersten Kachel: bricht der Lauf
/// schon beim Schreiben der Basis ab, ist sie gesagt. Dazu liegt ein
/// Verzeichnis an der Stelle einer Basiskachel, die der Lauf schreibt.
#[test]
fn ansage_kommt_vor_der_ersten_kachel() {
    let alt = tempdir();
    common::write_world(alt.path(), &[(0, 0), (6, 6)], zwei_bloecke);
    let neu = tempdir();
    common::write_world(neu.path(), &[(0, 0)], zwei_bloecke);
    let voll = neuer_baum("2x1-se");
    gelungen(&tiles(neu.path(), voll.path(), &["--scale", "16"]));
    let baum = neuer_baum("2x1-se");
    gelungen(&tiles(alt.path(), baum.path(), &["--scale", "16"]));
    let z = max_zoom(baum.path());
    let soll = kacheln(voll.path(), z);
    let (_, pfad) = kacheln(baum.path(), z)
        .into_iter()
        .find(|(tile, _)| soll.contains_key(tile))
        .expect("der erste Block hat eine Basiskachel");
    std::fs::remove_file(&pfad).unwrap();
    std::fs::create_dir(&pfad).unwrap();
    let ausgabe = tiles(neu.path(), baum.path(), &["--scale", "16", "--prune"]);
    assert!(!ausgabe.status.success(), "kein Abbruch");
    let text = String::from_utf8_lossy(&ausgabe.stdout);
    assert!(
        text.contains("sie verschwinden am Ende des Laufs"),
        "{text}"
    );
    assert!(!text.contains("Kacheln:"), "{text}");
}

/// Kacheln, deren Elternkachel fehlt, als `<z>/<x>/<y>`.
fn waisen(dir: &Path) -> Vec<String> {
    let mut out = Vec::new();
    for z in 1..=max_zoom(dir) {
        let oben = kacheln(dir, z - 1);
        for tile in kacheln(dir, z).keys() {
            if !oben.contains_key(&tile.parent()) {
                out.push(format!("{z}/{}/{}", tile.x, tile.y));
            }
        }
    }
    out
}

/// Ein Lauf mit --prune läuft bis zum Ende der Pyramide wie einer ohne den
/// Schalter und räumt erst dann auf. Bricht er in ihr ab, steht jede Datei
/// noch da, der Baum ist derselbe wie nach dem Abbruch eines Laufs ohne
/// den Schalter, und ein Lauf ohne ihn ergibt danach denselben Baum wie
/// ohne den Abbruch davor, bis aufs Byte. Einer mit ihm heilt den Baum.
/// Früher wurden die Stufen über den Kacheln ohne Chunk vorher schon
/// durchsichtig, und kein Lauf ohne --prune stellte sie wieder her; noch
/// früher verschwanden sie sofort. Bei scale 16 mit nativen Stufen, bei 12
/// ohne. Der dritte Block liegt neben dem ersten: bei scale 12 teilen sich
/// ihre Basiskacheln eine Elternkachel, und die setzte die Pyramide früher
/// schon ohne ihn zusammen.
///
/// Den Abbruch erzwingt ein Verzeichnis an der Stelle einer Kachel der
/// Stufe 0, die die Pyramide neu schreibt: dort liegt der erste Block.
#[test]
fn abbruch_in_der_pyramide_entfernt_nichts() {
    let block = |x, y, z| match (x, y, z) {
        (8, 4, 8) => "minecraft:einfarbig",
        (200, 4, 8) | (64, 4, 0) => "minecraft:blauwuerfel",
        _ => "minecraft:air",
    };
    let alt = tempdir();
    common::write_world(alt.path(), &[(0, 0), (12, 0), (4, 0)], block);
    let neu = tempdir();
    common::write_world(neu.path(), &[(0, 0)], block);

    for scale in ["16", "12"] {
        let voll = neuer_baum("2x1-se");
        gelungen(&tiles(neu.path(), voll.path(), &["--scale", scale]));
        let baum = neuer_baum("2x1-se");
        gelungen(&tiles(alt.path(), baum.path(), &["--scale", scale]));
        assert!(max_zoom(baum.path()) > 2, "scale {scale}: zu wenig Stufen");
        let vorher = dateien(baum.path());
        let ohne = kopie(baum.path());
        gelungen(&tiles(neu.path(), ohne.path(), &["--scale", scale]));

        let (_, pfad) = kacheln(baum.path(), 0)
            .into_iter()
            .find(|(tile, _)| kacheln(voll.path(), 0).contains_key(tile))
            .expect("der erste Block hat eine Kachel auf Stufe 0");
        std::fs::remove_file(&pfad).unwrap();
        std::fs::create_dir(&pfad).unwrap();
        let ohne_schalter = kopie(baum.path());
        std::fs::create_dir_all(
            ohne_schalter
                .path()
                .join(pfad.strip_prefix(baum.path()).unwrap()),
        )
        .unwrap();
        let ausgabe = tiles(neu.path(), ohne_schalter.path(), &["--scale", scale]);
        assert!(!ausgabe.status.success(), "scale {scale}: kein Abbruch");
        let ausgabe = tiles(neu.path(), baum.path(), &["--scale", scale, "--prune"]);
        assert!(!ausgabe.status.success(), "scale {scale}: kein Abbruch");
        let fehlt: Vec<&String> = vorher
            .iter()
            .filter(|rel| !baum.path().join(rel).is_file() && baum.path().join(rel) != pfad)
            .collect();
        assert!(fehlt.is_empty(), "scale {scale}: entfernt {fehlt:?}");
        // Auf Stufe 0 bricht der Lauf ab; was dort daneben schon
        // geschrieben ist, hängt an der Reihenfolge der Threads.
        let bis_zum_abbruch = |dir: &Path| {
            let mut stand = schnappschuss(dir);
            stand.retain(|rel, _| !rel.starts_with("0/"));
            stand
        };
        assert_eq!(
            bis_zum_abbruch(baum.path()),
            bis_zum_abbruch(ohne_schalter.path()),
            "scale {scale}: mit --prune anders als ohne"
        );

        std::fs::remove_dir(&pfad).unwrap();
        gelungen(&tiles(neu.path(), baum.path(), &["--scale", scale]));
        assert_eq!(waisen(baum.path()), Vec::<String>::new(), "scale {scale}");
        assert_eq!(
            schnappschuss(baum.path()),
            schnappschuss(ohne.path()),
            "scale {scale}: der Abbruch hat etwas verändert"
        );
        gelungen(&tiles(
            neu.path(),
            baum.path(),
            &["--scale", scale, "--prune"],
        ));
        assert_eq!(
            schnappschuss(baum.path()),
            schnappschuss(voll.path()),
            "scale {scale}"
        );
    }
}

/// Ein Ausschnitt mit --prune über einer ganz zurückgesetzten Fläche: der
/// Vorlauf findet dort nichts mehr, aufzuräumen gibt es trotzdem. Früher
/// brach der Lauf vorher mit „keine Kachel enthält etwas“ ab, und die
/// alten Kacheln blieben stehen.
#[test]
fn prune_raeumt_auch_ueber_leerer_flaeche_auf() {
    let block = |x, y, z| match (x, y, z) {
        (8, 4, 8) => "minecraft:einfarbig",
        (200, 4, 8) => "minecraft:blauwuerfel",
        _ => "minecraft:air",
    };
    let alt = tempdir();
    common::write_world(alt.path(), &[(0, 0), (12, 0)], block);
    let neu = tempdir();
    common::write_world(neu.path(), &[(0, 0)], block);
    let voll = neuer_baum("2x1-se");
    gelungen(&tiles(neu.path(), voll.path(), &["--scale", "16"]));

    let baum = neuer_baum("2x1-se");
    gelungen(&tiles(alt.path(), baum.path(), &["--scale", "16"]));
    let ausschnitt = ["--scale", "16", "--center", "200", "8", "--size", "1"];
    let ohne = tiles(neu.path(), baum.path(), &ausschnitt);
    let text = String::from_utf8_lossy(&ohne.stderr);
    assert!(!ohne.status.success());
    assert!(text.contains("--prune entfernt sie"), "{text}");

    let mut mit = ausschnitt.to_vec();
    mit.push("--prune");
    gelungen(&tiles(neu.path(), baum.path(), &mit));
    assert_eq!(schnappschuss(baum.path()), schnappschuss(voll.path()));
    // Noch einmal: dort ist schon aufgeräumt, das ist kein falscher
    // Ausschnitt.
    gelungen(&tiles(neu.path(), baum.path(), &mit));
    assert_eq!(schnappschuss(baum.path()), schnappschuss(voll.path()));
}

/// Nach der Pyramide setzt ein Lauf mit --prune die Stufen über den
/// Kacheln ohne Chunk ohne sie neu zusammen, erst dann entfernt er. Bricht
/// er dazwischen ab, ist nichts entfernt, die Basis unverändert, und keine
/// Kachel ist durchsichtig geworden. Hier ergibt ein Lauf über die ganze
/// Welt ohne den Schalter danach denselben Baum wie ohne den Abbruch: unter
/// der Kachel auf Stufe 0 liegt noch ein Chunk, und die Pyramide setzt sie
/// neu zusammen. Einer mit dem Schalter räumt zu Ende. Der Ausschnitt liegt
/// über dem verschwundenen Chunk, sein Vorlauf findet nichts; die Kachel auf
/// Stufe 0 über beiden Blöcken schreibt dann nur `ohne_veraltete`, an ihrer
/// Stelle liegt ein Verzeichnis. Dass der Lauf erst nach der Pyramide
/// abbricht, zeigt ihre Zeile in der Ausgabe. Bei scale 16 mit nativen
/// Stufen, bei 12 ohne; dort wird die Kachel über dem verschwundenen Block
/// leer.
#[test]
fn abbruch_in_ohne_veraltete_entfernt_nichts() {
    let block = |x, y, z| match (x, y, z) {
        (8, 4, 8) => "minecraft:einfarbig",
        (200, 4, 8) => "minecraft:blauwuerfel",
        _ => "minecraft:air",
    };
    let alt = tempdir();
    common::write_world(alt.path(), &[(0, 0), (12, 0)], block);
    let neu = tempdir();
    common::write_world(neu.path(), &[(0, 0)], block);
    let sichtbar = |inhalt: &[u8]| {
        image::load_from_memory(inhalt)
            .unwrap()
            .into_rgba8()
            .pixels()
            .any(|p| p.0[3] > 0)
    };

    for scale in ["16", "12"] {
        let voll = neuer_baum("2x1-se");
        gelungen(&tiles(neu.path(), voll.path(), &["--scale", scale]));
        let baum = neuer_baum("2x1-se");
        gelungen(&tiles(alt.path(), baum.path(), &["--scale", scale]));
        let vorher = schnappschuss(baum.path());
        let ohne = kopie(baum.path());
        gelungen(&tiles(neu.path(), ohne.path(), &["--scale", scale]));

        let pfad = kacheln(baum.path(), 0)
            .into_iter()
            .find(|(tile, pfad)| {
                kacheln(voll.path(), 0).get(tile).is_some_and(|soll| {
                    std::fs::read(soll).unwrap() != std::fs::read(pfad).unwrap()
                })
            })
            .map(|(_, pfad)| pfad)
            .expect("eine Kachel auf Stufe 0 über beiden Blöcken");
        std::fs::remove_file(&pfad).unwrap();
        std::fs::create_dir(&pfad).unwrap();
        let ausschnitt = [
            "--scale", scale, "--center", "200", "8", "--size", "1", "--prune",
        ];
        let ausgabe = tiles(neu.path(), baum.path(), &ausschnitt);
        assert!(!ausgabe.status.success(), "scale {scale}: kein Abbruch");
        assert!(
            String::from_utf8_lossy(&ausgabe.stdout).contains("Pyramide:"),
            "scale {scale}: Abbruch vor dem Ende der Pyramide"
        );

        let nachher = schnappschuss(baum.path());
        let basis = format!("{}/", max_zoom(baum.path()));
        for (rel, inhalt) in &vorher {
            if baum.path().join(rel) == pfad || !rel.ends_with(".webp") {
                continue;
            }
            let jetzt = nachher
                .get(rel)
                .unwrap_or_else(|| panic!("scale {scale}: {rel} entfernt"));
            if rel.starts_with(&basis) {
                assert_eq!(jetzt, inhalt, "scale {scale}: {rel} an der Basis verändert");
            }
            if sichtbar(inhalt) {
                assert!(sichtbar(jetzt), "scale {scale}: {rel} durchsichtig");
            }
        }

        std::fs::remove_dir(&pfad).unwrap();
        let ganz = kopie(baum.path());
        gelungen(&tiles(neu.path(), ganz.path(), &["--scale", scale]));
        assert_eq!(
            schnappschuss(ganz.path()),
            schnappschuss(ohne.path()),
            "scale {scale}: die ganze Welt ohne --prune"
        );
        gelungen(&tiles(neu.path(), baum.path(), &ausschnitt));
        assert_eq!(
            schnappschuss(baum.path()),
            schnappschuss(voll.path()),
            "scale {scale}: --prune räumt zu Ende"
        );
    }
}

/// Ohne --tiles gibt es nichts aufzuräumen und keine Stufe nativ zu
/// rendern; still übergangen hiesse ein Schalter etwas, das er nicht tut.
#[test]
fn prune_braucht_tiles() {
    let welt = tempdir();
    common::write_world(welt.path(), &[(0, 0)], zwei_bloecke);
    for schalter in [&["--prune"][..], &["--native-levels", "1"]] {
        let mut args = vec![
            OsStr::new("--world"),
            welt.path().as_os_str(),
            OsStr::new("--scan"),
        ];
        args.extend(schalter.iter().map(OsStr::new));
        let ausgabe = cli(&args);
        assert!(!ausgabe.status.success(), "{schalter:?}");
        let text = String::from_utf8_lossy(&ausgabe.stderr);
        assert!(text.contains("--tiles"), "{schalter:?}: {text}");
    }
}

/// Eine `map.json`, die dasteht, aber sich nicht lesen lässt, ist kein
/// neuer Baum: Der Lauf bricht ab und lässt den Baum, wie er ist.
#[test]
fn unlesbare_map_json_bricht_ab() {
    let welt = tempdir();
    common::write_world(welt.path(), &[(0, 0)], zwei_bloecke);
    for was in ["Ordner", "kein UTF-8"] {
        let out = neuer_baum("2x1-se");
        gelungen(&tiles(welt.path(), out.path(), &["--scale", "16"]));
        let map_json = out.path().join("map.json");
        std::fs::remove_file(&map_json).unwrap();
        if was == "Ordner" {
            std::fs::create_dir(&map_json).unwrap();
        } else {
            std::fs::write(&map_json, b"{\xff}").unwrap();
        }
        let vorher = schnappschuss(out.path());

        let lauf = tiles(welt.path(), out.path(), &["--scale", "16", "--update"]);
        let text = String::from_utf8_lossy(&lauf.stderr);
        assert!(!lauf.status.success(), "{was}: lief weiter");
        assert!(text.contains("map.json lesen"), "{was}: {text}");
        assert_eq!(schnappschuss(out.path()), vorher, "{was}");
        assert_eq!(map_json.is_dir(), was == "Ordner", "{was}");
    }
}

/// Ein Ausschnitt darf nicht an einem Block scheitern, der weit ausserhalb
/// liegt und gar nicht gezeichnet wird.
#[test]
fn ausschnitt_braucht_keine_assets_fuer_ferne_bloecke() {
    let welt = tempdir();
    common::write_world(welt.path(), &[(0, 0), (31, 31)], |x, y, z| {
        match (x, y, z) {
            (8, 4, 8) => "minecraft:einfarbig",
            (500, 4, 500) => "minecraft:gibt_es_nicht",
            _ => "minecraft:air",
        }
    });

    let out = neuer_baum("2x1-se");
    gelungen(&tiles(
        welt.path(),
        out.path(),
        &["--scale", "16", "--center", "8", "8", "--size", "4"],
    ));

    // Gegenprobe: der Vollexport braucht das fehlende Asset sehr wohl, und
    // muss das auch sagen.
    let alles = neuer_baum("2x1-se");
    let ausgabe = tiles(welt.path(), alles.path(), &["--scale", "16"]);
    assert!(
        !ausgabe.status.success(),
        "der Vollexport hätte am fehlenden Asset scheitern müssen"
    );
    let meldung = String::from_utf8_lossy(&ausgabe.stderr);
    assert!(meldung.contains("gibt_es_nicht"), "Meldung: {meldung}");
}

/// Jede gröbere Zoomstufe ist entweder nativ aus der Welt gerendert —
/// so viele Stufen, wie `--native-levels` verlangt, und nur solange ein
/// Block auf ganzen Pixeln liegt, also bis scale 4 — oder genau die
/// Verkleinerung ihrer vier Kinder. Und keine Kachel darf fehlen.
/// Über der Karte, über Cinematic und von oben schräg (`top`) gemittelt, bei
/// `top-north` je 2 × 2 der nächste Pixel, und `map.json` nennt das.
#[test]
fn pyramide_passt_auf_jeder_stufe_zu_ihren_kindern() {
    let welt = tempdir();
    common::write_world(welt.path(), &[(0, 0), (2, 2)], gelaende);
    let faelle = [
        ("2x1-se", None, Kamera::ZWEI_ZU_EINS, Verkleinern::Mitteln),
        (
            "2x1-se-cinematic",
            Some(LOOK),
            Kamera::ZWEI_ZU_EINS,
            Verkleinern::Mitteln,
        ),
        ("top-north-s", None, Kamera::ObenNord, Verkleinern::Pixel),
        ("top-se", None, Kamera::Oben, Verkleinern::Mitteln),
    ];
    for (name, look, kamera, verkleinern) in faelle {
        let out = neuer_baum(name);
        // scale 8 mit einer nativen Stufe (4), dann Verkleinerungen — beide Wege.
        let kamera_text = kamera.to_string();
        let mut args = vec![
            "--quality",
            "maximal",
            "--scale",
            "8",
            "--native-levels",
            "1",
            "--camera",
            &kamera_text,
        ];
        if look.is_some() {
            args.push("--cinematic");
        }
        gelungen(&tiles(welt.path(), out.path(), &args));

        let basis = max_zoom(out.path());
        assert!(basis > 1, "kein Stapel zu prüfen");
        assert!(!kacheln(out.path(), basis).is_empty());
        let text = std::fs::read_to_string(out.path().join("map.json")).unwrap();
        let info: serde_json::Value = serde_json::from_str(&text).unwrap();
        let pixel = verkleinern == Verkleinern::Pixel;
        assert_eq!(
            info.get("downscale").and_then(|d| d.as_str()),
            pixel.then_some("nearest"),
            "{name}"
        );

        let world = World::open(welt.path()).unwrap();
        let states = survey(&world, Projection::mit_kamera(8, kamera), (0, 15), None)
            .unwrap()
            .states;
        let mut nativ = 0;
        let mut verkleinert = 0;

        for z in (0..basis).rev() {
            let eltern = kacheln(out.path(), z);
            let kinder = kacheln(out.path(), z + 1);
            assert!(!eltern.is_empty(), "Zoom {z} ist leer");

            // Nativ nur, solange ein Block auf ganzen Pixeln liegt: scale 4 ja,
            // scale 2 nicht mehr.
            let scale = 8 >> (basis - z);
            let sprites = (scale >= 4).then(|| {
                let mut assets = Assets::open(vec![assets()]).unwrap();
                let projection = Projection::mit_kamera(scale, kamera);
                SpriteSet::build_mit_licht(&mut assets, &states, projection, None, look).unwrap()
            });

            for (parent, pfad) in &eltern {
                if let Some(sprites) = &sprites {
                    let soll = render_area(&world, sprites, parent.rect(), (0, 15)).unwrap();
                    assert_eq!(
                        bild(pfad).as_raw(),
                        soll.as_raw(),
                        "Zoom {z}, {parent:?} ist nicht nativ bei scale {scale} gerendert"
                    );
                    nativ += 1;
                    continue;
                }
                let teile: Vec<(TileId, RgbaImage)> = parent
                    .children()
                    .into_iter()
                    .filter(|kind| kinder.contains_key(kind))
                    .map(|kind| (kind, bild(&kinder[&kind])))
                    .collect();
                assert!(!teile.is_empty(), "Zoom {z}, {parent:?} ohne Kinder");
                // Tiefe über der gröbsten nativen Stufe, eine unter der Basis.
                let tiefe = basis - 1 - z;
                assert_eq!(
                    bild(pfad).as_raw(),
                    pyramid::merge(*parent, &teile, verkleinern, tiefe).as_raw(),
                    "{name}: Zoom {z}, {parent:?} ist nicht die Verkleinerung seiner Kinder"
                );
                verkleinert += 1;
            }

            // Gegenrichtung: kein Kind ohne Elternkachel.
            for kind in kinder.keys() {
                assert!(
                    eltern.contains_key(&kind.parent()),
                    "{kind:?} auf Zoom {} hat keine Elternkachel",
                    z + 1
                );
            }
        }
        assert!(
            nativ > 0 && verkleinert > 0,
            "{nativ} nativ, {verkleinert} verkleinert"
        );
    }
}

/// `--pyramid` über dem Baum in diesem Verzeichnis, ohne Welt und Assets.
fn pyramide(dir: &Path) -> Output {
    cli(&[OsStr::new("--pyramid"), dir.as_ref()])
}

/// Setzt jede Kachel des Baums auf dieselbe Zeit eine Stunde zurück, als
/// wäre er lange vor dem nächsten `--pyramid` entstanden. Eine Kachel aus
/// den zwei Sekunden vor einem Aufruf baut der nächste noch einmal ein.
fn altern(dir: &Path) {
    let damals = SystemTime::now() - Duration::from_secs(3600);
    for z in 0..=max_zoom(dir) {
        for pfad in kacheln(dir, z).values() {
            setze_zeit(pfad, damals);
        }
    }
}

/// Was ein Stromausfall aus einer Kachel machen kann: in voller Länge, mit
/// gutem Kopf und Nullen in der zweiten Hälfte.
fn zerreisse(pfad: &Path) {
    let mut bytes = std::fs::read(pfad).unwrap();
    let haelfte = bytes.len() / 2;
    bytes[haelfte..].fill(0);
    std::fs::write(pfad, bytes).unwrap();
}

/// Wann die Datei zuletzt geschrieben wurde.
fn zeit_von(pfad: &Path) -> SystemTime {
    std::fs::metadata(pfad).unwrap().modified().unwrap()
}

fn setze_zeit(pfad: &Path, zeit: SystemTime) {
    let datei = std::fs::File::options().write(true).open(pfad).unwrap();
    datei.set_modified(zeit).unwrap();
}

fn kachel_pfad(dir: &Path, z: u32, tile: TileId) -> PathBuf {
    dir.join(format!("{z}/{}/{}.webp", tile.x, tile.y))
}

/// Schreibt eine Kachel mit diesem Bild, jetzt.
fn setze(dir: &Path, z: u32, tile: TileId, bild: &RgbaImage) {
    let pfad = kachel_pfad(dir, z, tile);
    std::fs::create_dir_all(pfad.parent().unwrap()).unwrap();
    std::fs::write(pfad, encode_webp(bild, Packen::Schnell).unwrap()).unwrap();
}

/// Was `--pyramid` aus der Basis dieses Baums, seiner `map.json` und
/// seinen Höhen von Grund auf baut.
fn von_grund_auf(dir: &Path) -> BTreeMap<String, Vec<u8>> {
    von_der_platte(dir, max_zoom(dir))
}

/// Was `--pyramid` über den Stufen ab `ab` dieses Baums baut, samt seiner
/// `map.json` und seinen Höhen; mit seinen Gebieten und seinem Stand, aus
/// denen es die Stufen der Kacheln kennt. Jede Stufe ist eine Minute
/// jünger als die darunter, so nimmt es native Stufen, wie sie sind.
fn von_der_platte(dir: &Path, ab: u32) -> BTreeMap<String, Vec<u8>> {
    let basis = max_zoom(dir);
    // Ein Baum mit eigener Wurzel: die Höhen liegen über ihm.
    let frisch = neuer_baum(dir.file_name().unwrap().to_str().unwrap());
    let damals = SystemTime::now() - Duration::from_secs(3600);
    for (rel, inhalt) in schnappschuss(dir) {
        let stufe = rel.split_once('/').and_then(|(z, _)| z.parse::<u32>().ok());
        if stufe.is_some_and(|z| z < ab) {
            continue;
        }
        let pfad = frisch.path().join(&rel);
        std::fs::create_dir_all(pfad.parent().unwrap()).unwrap();
        std::fs::write(&pfad, inhalt).unwrap();
        if let Some(z) = stufe {
            setze_zeit(
                &pfad,
                damals + Duration::from_secs(60 * u64::from(basis - z)),
            );
        }
    }
    for name in ["gebiete.json", "stand.bin"] {
        if dir.join(name).exists() {
            std::fs::copy(dir.join(name), frisch.path().join(name)).unwrap();
        }
    }
    if let Ok(regionen) = std::fs::read_dir(dir.join("stand")) {
        std::fs::create_dir_all(frisch.path().join("stand")).unwrap();
        for region in regionen.flatten() {
            std::fs::copy(
                region.path(),
                frisch.path().join("stand").join(region.file_name()),
            )
            .unwrap();
        }
    }
    gelungen(&pyramide(frisch.path()));
    schnappschuss(frisch.path())
}

/// Wie [`export`], auf so vielen Threads.
fn export_auf(threads: usize, welt: &Path, out: &Path, extra: &[&str]) -> Output {
    Command::new(env!("CARGO_BIN_EXE_heroic-map-renderer"))
        .arg("--world")
        .arg(welt)
        .arg("--assets")
        .arg(assets_ref())
        .arg("--tiles")
        .arg(wurzel_von(out, extra))
        .args(extra)
        .env("RAYON_NUM_THREADS", threads.to_string())
        .output()
        .expect("heroic-map-renderer starten")
}

/// Eine Welt mit so vielen Basiskacheln bei scale 32, dass ein Thread sie
/// in Streifen von vier Spalten rendert und die feinen Stufen der
/// Pyramide im Speicher entstehen.
fn weite_welt() -> TempDir {
    let welt = tempdir();
    let chunks: Vec<(i32, i32)> = (0..6).flat_map(|x| (0..6).map(move |z| (x, z))).collect();
    common::write_world(welt.path(), &chunks, gelaende);
    welt
}

/// So meldet ein Export, dass Eltern im Speicher entstanden sind.
const IM_SPEICHER: &str = "davon schon während des Renderns";

/// Die Basis dieser Welt bei scale 32 in der Reihenfolge, in der `rendere`
/// sie auf so vielen Threads verteilt: in Streifen so breit, wie
/// `breite_der_streifen` in `cli.rs` sie schneidet, jeder Zeile für Zeile.
fn reihe_wie_gerendert(welt: &Path, threads: usize) -> Vec<TileId> {
    let world = World::open(welt).unwrap();
    let mut reihe = survey(&world, Projection::new(32), (-64, 319), None)
        .unwrap()
        .tiles;
    let je_thread = (reihe.len() / threads) as f64;
    let stufen = (je_thread / 10.0).sqrt().log2().round().max(0.0) as u32;
    let breite = (1 << stufen).min(streifenbreite(32)) as i32;
    reihe.sort_by_key(|tile| (tile.x.div_euclid(breite), tile.y, tile.x));
    reihe
}

/// Die feinen Stufen entstehen im Speicher, während die Basis rendert, und
/// sind Byte für Byte, was `--pyramid` von der Platte baut: auf einem
/// Thread; auf dreien, deren Stücke Eltern zerschneiden; über der
/// gröbsten nativen Stufe; und für einen Ausschnitt in einem bestehenden
/// Baum, an dessen Rand die Eltern von der Platte kommen. Mit zwei
/// nativen Stufen ist die gröbste zu klein für Streifen, und nichts
/// entsteht im Speicher, auch nicht über der feineren.
#[test]
fn feine_stufen_im_speicher_wie_von_der_platte() {
    let welt = weite_welt();
    // Drei Threads teilen die Reihe in Drittel (`verteile`), und am ersten
    // Schnitt liegen Geschwister auf beiden Seiten. Das hängt nicht am
    // Stehlen. Bei zweien fiele er auf den Rand eines Streifens.
    let reihe = reihe_wie_gerendert(welt.path(), 3);
    let schnitt = reihe.len() / 3;
    assert_eq!(
        reihe[schnitt - 1].parent(),
        reihe[schnitt].parent(),
        "der erste Schnitt zwischen drei Threads trennt keine Geschwister"
    );
    for stufe in ["good", "maximal_compact"] {
        feine_stufen_im_speicher_mit(welt.path(), stufe);
    }
}

/// [`feine_stufen_im_speicher_wie_von_der_platte`] mit dieser Stufe.
fn feine_stufen_im_speicher_mit(welt: &Path, stufe: &str) {
    let mit = |args: &[&'static str]| -> Vec<&str> {
        args.iter().copied().chain(["--quality", stufe]).collect()
    };
    let ganz = mit(&["--scale", "32", "--native-levels", "0"]);
    let nativ = mit(&["--scale", "32", "--native-levels", "1"]);
    let zwei = mit(&["--scale", "32", "--native-levels", "2"]);
    for (threads, args, stufen) in [(1, &ganz, 0), (3, &ganz, 0), (1, &nativ, 1), (1, &zwei, 2)] {
        let fall = format!("{stufe}, {threads} Threads, {args:?}");
        let out = neuer_baum("2x1-se");
        let ausgabe = export_auf(threads, welt, out.path(), args);
        let meldung = String::from_utf8_lossy(&gelungen(&ausgabe).stdout).into_owned();
        assert_eq!(
            meldung.contains(IM_SPEICHER),
            stufen < 2,
            "{fall}: {meldung}"
        );
        let ab = max_zoom(out.path()) - stufen;
        assert!(ab > 1, "{fall}: keine Pyramide zu prüfen");
        // Je Stufe zählt jede Kachel einmal, ob aus dem Speicher oder von
        // der Platte.
        for z in 0..ab {
            let zeile = format!(
                "Zoom {z:>2}:     {} Kacheln\n",
                kacheln(out.path(), z).len()
            );
            assert!(meldung.contains(&zeile), "{fall}: {zeile}{meldung}");
        }
        assert_eq!(
            schnappschuss(out.path()),
            von_der_platte(out.path(), ab),
            "{fall}"
        );
    }

    let out = neuer_baum("2x1-se");
    gelungen(&export_auf(1, welt, out.path(), &ganz));
    let soll = schnappschuss(out.path());
    let ausschnitt = [&ganz[..], &["--center", "48", "48", "--size", "1536"]].concat();
    let ausgabe = export_auf(1, welt, out.path(), &ausschnitt);
    let meldung = String::from_utf8_lossy(&gelungen(&ausgabe).stdout).into_owned();
    assert!(
        meldung.contains(IM_SPEICHER),
        "{stufe}, Ausschnitt: {meldung}"
    );
    assert_eq!(schnappschuss(out.path()), soll, "{stufe}, Ausschnitt");
}

/// Die nativen Stufen laufen in Bändern und teilen Chunks und Licht über
/// die Stufen (`render_coarser`). Jede ihrer Kacheln ist trotzdem Byte für
/// Byte, was der Weg je Stufe zeichnet: ein Cache je scale ohne Vorrat, mit
/// der Tabelle des scale und dem Licht der Basis. Mit drei Stufen auf
/// einem Thread und mit Karte, mit zwei auf drei Threads und mit einer.
/// Die Welt ist ein Streifen aus der Szene aus `common::szene` entlang
/// einer Spalte der Kacheln, mit Licht, Wasser, Lava und zwei Biomen, dazu
/// Ackerboden, dessen Raster bei scale 4 kippt, siehe
/// `licht_unbekannter_bloecke_haengt_nicht_am_scale` in `tests/licht.rs`.
/// Bei scale 4 reicht sie für drei Bänder, bei 8 für mehr: Dann fällt auch,
/// was ein Band nicht mehr braucht, aus dem Vorrat. Eine einzelne Stufe
/// läuft ohne Bänder, und das Log nennt keine. Dazu Cinematic mit zwei
/// Stufen auf zwei Threads. Die fünf Läufe sind eigene Prozesse und laufen
/// nebeneinander, geprüft wird danach der Reihe nach.
#[test]
fn native_stufen_wie_der_weg_je_stufe() {
    let welt = tempdir();
    let chunks: Vec<(i32, i32)> = (1..31)
        .flat_map(|x| (x - 1..=x + 1).map(move |z| (x, z)))
        .collect();
    let szene = |x: i32, y: i32, z: i32| common::szene(x.rem_euclid(32), y, z.rem_euclid(32));
    let biom = |cx: i32, _: i32| {
        Some(if cx.rem_euclid(2) == 0 {
            "minecraft:plains"
        } else {
            "minecraft:frozen"
        })
    };
    common::write_world_sections(welt.path(), &chunks, -1..=2, szene, biom);

    // Der Weg je Stufe, wie die Binärdatei ihn ohne Bänder ginge.
    let world = World::open(welt.path()).unwrap();
    let survey = survey(&world, Projection::new(32), (-64, 319), None).unwrap();
    let mut assets = Assets::open(vec![assets()]).unwrap();
    let basis = SpriteSet::build_in(&mut assets, &survey.states, Projection::new(32)).unwrap();
    let deckend = basis.licht_deckend(&survey.states);
    let biomes = BiomeTable::new(assets.colors()).with(BLEND_DEFAULT, world.seed().unwrap());
    let tabellen: BTreeMap<(u32, bool), SpriteSet> = [16, 8, 4]
        .into_iter()
        .flat_map(|scale| [(scale, false), (scale, true)])
        .map(|(scale, kino)| {
            let mut sprites = SpriteSet::build_mit_licht(
                &mut assets,
                &survey.states,
                Projection::new(scale),
                Some(deckend.clone()),
                kino.then_some(LOOK),
            )
            .unwrap();
            sprites.add_entities(&mut assets, &survey.entities).unwrap();
            sprites.set_biomes(biomes.clone());
            ((scale, kino), sprites)
        })
        .collect();
    let mut caches: BTreeMap<(u32, bool), ChunkCache> = tabellen
        .iter()
        .map(|(art, sprites)| (*art, ChunkCache::new(&world, sprites)))
        .collect();
    let mut soll: BTreeMap<(u32, bool, TileId), RgbaImage> = BTreeMap::new();

    let faelle = [
        (1, 32, 3, "off", false),
        (3, 32, 3, "on", false),
        (3, 32, 2, "off", false),
        (1, 8, 1, "off", false),
        (2, 32, 2, "off", true),
    ];
    let laeufe: Vec<(Baum, Output)> = faelle
        .par_iter()
        .map(|&(threads, scale, stufen, gpu, kino)| {
            let out = neuer_baum(if kino { "2x1-se-cinematic" } else { "2x1-se" });
            let (scale, stufen) = (scale.to_string(), stufen.to_string());
            let mut args = vec![
                "--quality",
                "maximal",
                "--scale",
                &scale,
                "--native-levels",
                &stufen,
                "--gpu",
                gpu,
            ];
            if kino {
                args.push("--cinematic");
            }
            let lauf = export_auf(threads, welt.path(), out.path(), &args);
            (out, lauf)
        })
        .collect();
    for ((threads, scale, stufen, gpu, kino), (out, lauf)) in faelle.into_iter().zip(laeufe) {
        let fall = format!(
            "{threads} Threads, scale {scale}, {stufen} Stufen, --gpu {gpu}, Cinematic {kino}"
        );
        if gpu == "on" {
            if !lauf.status.success()
                && String::from_utf8_lossy(&lauf.stderr).contains("keine Grafikkarte gefunden")
            {
                common::ohne_gpu();
                continue;
            }
            assert_eq!(ganz_auf_der_karte(&lauf), stufen as usize, "{fall}");
        }
        gelungen(&lauf);
        // Bänder nennt das Log erst ab zwei Stufen.
        let ausgabe = String::from_utf8_lossy(&lauf.stdout);
        assert_eq!(
            ausgabe.contains("in Bändern aus"),
            stufen > 1,
            "{fall}:\n{ausgabe}"
        );
        let oben = max_zoom(out.path());
        // Drei Bänder aus vier Kacheln bei scale 4, mehr bei 8.
        let mindestens = [1, 13, 9][stufen as usize - 1];
        let grob = kacheln(out.path(), oben - stufen).len();
        assert!(
            grob >= mindestens,
            "{fall}: {grob} Kacheln auf der gröbsten Stufe"
        );
        for k in 1..=stufen {
            let s = scale >> k;
            let ist = kacheln(out.path(), oben - k);
            assert!(!ist.is_empty(), "{fall}: scale {s} ohne Kacheln");
            for (tile, pfad) in ist {
                let soll = soll.entry((s, kino, tile)).or_insert_with(|| {
                    let cache = caches.get_mut(&(s, kino)).unwrap();
                    render_area_with(cache, tile.rect(), (-64, 319)).unwrap()
                });
                assert!(
                    bild(&pfad).as_raw() == soll.as_raw(),
                    "{fall}: scale {s}, {tile:?} ist nicht, was der Weg je Stufe zeichnet"
                );
            }
        }
    }
}

/// Bricht ein Export mitten in der Basis ab, steht über ihr keine
/// Elternkachel, der ein Kind fehlt: Was im Speicher entstand, ist schon
/// die Kachel des ganzen Laufs. Ein `--resume` danach baut denselben Baum
/// wie ein Lauf in einem Stück, die Eltern über neu gerenderten Kindern im
/// Speicher, die über stehen gebliebenen von der Platte. Den Abbruch
/// erzwingt ein Verzeichnis an der Stelle einer Basiskachel.
#[test]
fn abgebrochener_export_setzt_sich_fort_wie_in_einem_stueck() {
    let welt = weite_welt();
    let args = ["--scale", "32", "--native-levels", "0"];
    let ganz = neuer_baum("2x1-se");
    gelungen(&export_auf(1, welt.path(), ganz.path(), &args));
    let soll = schnappschuss(ganz.path());
    let basis = max_zoom(ganz.path());

    // In der Reihenfolge, in der ein Thread die Basis in Streifen von vier
    // Spalten rendert.
    let mut reihe: Vec<TileId> = kacheln(ganz.path(), basis).into_keys().collect();
    reihe.sort_by_key(|tile| (tile.x.div_euclid(4), tile.y, tile.x));
    let out = neuer_baum("2x1-se");
    let sperre = kachel_pfad(out.path(), basis, reihe[reihe.len() / 2]);
    std::fs::create_dir_all(&sperre).unwrap();
    let ausgabe = export_auf(1, welt.path(), out.path(), &args);
    assert!(!ausgabe.status.success(), "kein Abbruch");
    std::fs::remove_dir(&sperre).unwrap();

    let mut eltern = 0;
    for z in 0..basis {
        for (tile, pfad) in kacheln(out.path(), z) {
            let rel = format!("{z}/{}/{}.webp", tile.x, tile.y);
            assert_eq!(
                std::fs::read(&pfad).ok(),
                soll.get(&rel).cloned(),
                "{rel} ist nicht die Kachel des ganzen Laufs"
            );
            for kind in tile.children() {
                let rel = format!("{}/{}/{}.webp", z + 1, kind.x, kind.y);
                assert!(
                    !soll.contains_key(&rel) || out.path().join(&rel).is_file(),
                    "{rel} fehlt unter einer Elternkachel"
                );
            }
            eltern += 1;
        }
    }
    assert!(eltern > 0, "vor dem Abbruch entstand keine Elternkachel");

    // Alles ist alt, bis auf die letzte Basiskachel vor dem Abbruch: Nur
    // sie und die fehlenden rendert das Fortsetzen neu.
    let damals = SystemTime::now() - Duration::from_secs(3600);
    for z in 0..=basis {
        for pfad in kacheln(out.path(), z).values() {
            setze_zeit(pfad, damals);
        }
    }
    let zuletzt = reihe[..reihe.len() / 2]
        .iter()
        .rev()
        .map(|tile| kachel_pfad(out.path(), basis, *tile))
        .find(|pfad| pfad.is_file())
        .expect("eine Basiskachel vor dem Abbruch");
    setze_zeit(&zuletzt, damals + Duration::from_secs(600));
    let fortsetzen = [&args[..], &["--resume"]].concat();
    let ausgabe = export_auf(1, welt.path(), out.path(), &fortsetzen);
    let meldung = String::from_utf8_lossy(&gelungen(&ausgabe).stdout).into_owned();
    assert!(meldung.contains(IM_SPEICHER), "{meldung}");
    assert!(
        meldung.contains("vorhandene Kacheln übersprungen"),
        "{meldung}"
    );
    assert_eq!(schnappschuss(out.path()), soll);
}

/// `--pyramid` baut aus den Basiskacheln auf der Platte dieselben
/// Zoomstufen und dieselbe `map.json` wie ein Export ohne native Stufen,
/// ohne Welt und ohne Assets. Beim zweiten Mal baut es nichts mehr.
/// `map.json` bleibt liegen: Basisstufe, scale und das Salz der Kennung
/// stehen nur dort.
#[test]
fn pyramide_laesst_sich_aus_den_kacheln_nachbauen() {
    let welt = tempdir();
    common::write_world(welt.path(), &[(0, 0), (2, 2)], gelaende);
    let out = neuer_baum("2x1-se");
    gelungen(&tiles(
        welt.path(),
        out.path(),
        &["--scale", "8", "--native-levels", "0"],
    ));
    let soll = schnappschuss(out.path());
    let basis = max_zoom(out.path());
    assert!(basis > 0);

    for z in 0..basis {
        std::fs::remove_dir_all(out.path().join(z.to_string())).unwrap();
    }
    altern(out.path());
    gelungen(&pyramide(out.path()));
    assert_eq!(schnappschuss(out.path()), soll);

    let ausgabe = pyramide(out.path());
    let meldung = String::from_utf8_lossy(&gelungen(&ausgabe).stdout);
    assert!(
        meldung.contains("Pyramide:   0 Kacheln neu, 0 entfernt"),
        "Meldung: {meldung}"
    );
    assert_eq!(schnappschuss(out.path()), soll);
}

/// `--pyramid` holt nach, was sich unter einer Kachel geändert hat, auf
/// jeder Stufe: eine neu geschriebene Basiskachel; eine Stufe, die ein
/// abgebrochener Aufruf schon neu geschrieben hat, ihre Eltern aber nicht
/// mehr; Kinder, die alle verschwunden sind. Das Ergebnis ist jedes Mal
/// dasselbe wie von Grund auf. Was der Aufruf schreibt, `map.json`
/// eingeschlossen, trägt eine Zeit vor seinem Beginn: ein Kind, das ein
/// Render währenddessen fertigstellt, ist danach jünger als seine
/// Elternkachel. Über einer unlesbaren Kachel versucht es jeder Aufruf
/// wieder.
#[test]
fn pyramide_holt_jede_aenderung_nach() {
    let welt = tempdir();
    let chunks: Vec<(i32, i32)> = (0..4)
        .flat_map(|x| (0..4).map(move |z| (x * 3, z * 3)))
        .collect();
    common::write_world(welt.path(), &chunks, gelaende);
    let out = neuer_baum("2x1-se");
    gelungen(&tiles(
        welt.path(),
        out.path(),
        &[
            "--quality",
            "maximal",
            "--scale",
            "8",
            "--native-levels",
            "0",
        ],
    ));
    let basis = max_zoom(out.path());
    assert!(basis > 2, "zu wenig Stufen");
    altern(out.path());
    // Die Kachel über der Basis, die gleich ihre Kinder verliert, hat ein
    // Geschwister: dann bleibt ihre Elternkachel stehen und muss neu.
    let mitte = kacheln(out.path(), basis - 1);
    let oben = *mitte
        .keys()
        .find(|p| mitte.keys().filter(|q| q.parent() == p.parent()).count() > 1)
        .expect("keine Geschwister über der Basis");
    let unten = kacheln(out.path(), basis);
    let (&eine, _) = unten.iter().find(|(k, _)| k.parent() == oben).unwrap();
    let (&andere, _) = unten.iter().find(|(k, _)| k.parent() != oben).unwrap();
    let vorlage = bild(&unten[&andere]);

    let pruefe = |fall: &str| {
        let vorher = SystemTime::now();
        let ausgabe = pyramide(out.path());
        let meldung = String::from_utf8_lossy(&gelungen(&ausgabe).stdout).into_owned();
        assert_eq!(
            schnappschuss(out.path()),
            von_grund_auf(out.path()),
            "{fall}: {meldung}"
        );
        for z in 0..basis {
            for (tile, pfad) in kacheln(out.path(), z) {
                assert!(
                    zeit_von(&pfad) < vorher,
                    "{fall}: Zoom {z}, {tile:?} trägt die Uhrzeit"
                );
            }
        }
        assert!(
            zeit_von(&out.path().join("map.json")) < vorher,
            "{fall}: map.json trägt die Uhrzeit"
        );
        meldung
    };

    // Eine Basiskachel bekommt den Inhalt einer anderen: neu sind genau
    // ihre Vorfahren, einer je Stufe.
    setze(out.path(), basis, eine, &vorlage);
    let meldung = pruefe("neue Basiskachel");
    assert!(
        meldung.contains(&format!("Pyramide:   {basis} Kacheln neu, 0 entfernt")),
        "{meldung}"
    );

    // Ein Aufruf brach nach der ersten Stufe ab: die zeigt schon die
    // geänderte Basiskachel, die Stufen darüber noch die alte.
    let mut blass = vorlage.clone();
    for pixel in blass.pixels_mut() {
        pixel.0[3] /= 2;
    }
    setze(out.path(), basis, eine, &blass);
    let kinder: Vec<(TileId, RgbaImage)> = kacheln(out.path(), basis)
        .into_iter()
        .filter(|(kind, _)| kind.parent() == oben)
        .map(|(kind, pfad)| (kind, bild(&pfad)))
        .collect();
    setze(
        out.path(),
        basis - 1,
        oben,
        &pyramid::merge(oben, &kinder, Verkleinern::Mitteln, 1),
    );
    pruefe("abgebrochener Aufruf");

    // Alle Kinder einer Kachel verschwinden, und mit ihnen die Kachel.
    for (kind, pfad) in kacheln(out.path(), basis) {
        if kind.parent() == oben {
            std::fs::remove_file(pfad).unwrap();
        }
    }
    let meldung = pruefe("verschwundene Kinder");
    assert!(
        !kacheln(out.path(), basis - 1).contains_key(&oben),
        "{meldung}"
    );

    // Eine Kachel ist abgeschnitten, etwa von einem Absturz beim Schreiben:
    // der Aufruf lässt sie aus und sagt es, statt abzubrechen. Sie ist eine
    // Minute jünger als ihre Elternkachel, lange vor dem Aufruf.
    let kaputt = &unten[&andere];
    let geschrieben =
        zeit_von(&kachel_pfad(out.path(), basis - 1, andere.parent())) + Duration::from_secs(60);
    std::fs::write(kaputt, b"RIFF").unwrap();
    setze_zeit(kaputt, geschrieben);
    let meldung = pruefe("abgeschnittene Kachel");
    assert!(
        meldung.contains("1 Kacheln nicht lesbar, übergangen"),
        "{meldung}"
    );

    // Die Elternkachel trägt eine Zeit vor der Kachel. Kommt sie heil
    // zurück, mit derselben Zeit, holt der nächste Aufruf sie ein.
    std::fs::write(kaputt, encode_webp(&vorlage, Packen::Schnell).unwrap()).unwrap();
    setze_zeit(kaputt, geschrieben);
    let meldung = pruefe("heile Kachel mit alter Zeit");
    assert!(!meldung.contains("nicht lesbar"), "{meldung}");
}

/// Eine Kachel oder `map.json` mit einer Zeit in der Zukunft stammt von
/// einer Uhr, die vorging, nicht von einem Render daneben. `--pyramid`
/// behandelt sie wie jede andere: Über einer geänderten Basiskachel baut es
/// eine solche Kachel direkt darüber neu, obwohl die Basiskachel älter ist
/// als ihre Zeit, und ebenso eine zwei Stufen höher; `map.json` bekommt die
/// richtigen Grenzen. Früher blieb all das stehen, auch als die Uhr es
/// eingeholt hatte.
/// Was wirklich fremd ist, prüft `cli::tests::fremd_nur_auf_nativen_stufen`
/// im Binär, dort lässt sich der Beginn von aussen setzen.
#[test]
fn zukunft_ist_nicht_fremd() {
    let welt = tempdir();
    let chunks: Vec<(i32, i32)> = (0..4)
        .flat_map(|x| (0..4).map(move |z| (x * 3, z * 3)))
        .collect();
    common::write_world(welt.path(), &chunks, gelaende);
    let out = neuer_baum("2x1-se");
    gelungen(&tiles(
        welt.path(),
        out.path(),
        &["--scale", "8", "--native-levels", "0"],
    ));
    let basis = max_zoom(out.path());
    assert!(basis > 2, "zu wenig Stufen");
    altern(out.path());

    let unten = kacheln(out.path(), basis);
    let (&eine, _) = unten.iter().next().unwrap();
    setze(
        out.path(),
        basis,
        eine,
        &bild(unten.values().nth(1).unwrap()),
    );
    let oben = eine.parent().parent();
    let rot = RgbaImage::from_pixel(256, 256, image::Rgba([200, 0, 0, 255]));
    setze(out.path(), basis - 1, eine.parent(), &rot);
    setze(out.path(), basis - 2, oben, &rot);
    let karte = out.path().join("map.json");
    let mut info: serde_json::Value =
        serde_json::from_str(&std::fs::read_to_string(&karte).unwrap()).unwrap();
    info["bounds"] = serde_json::json!([0, 0, 256, 256]);
    std::fs::write(&karte, serde_json::to_string_pretty(&info).unwrap()).unwrap();
    let spaeter = SystemTime::now() + Duration::from_secs(3600);
    setze_zeit(&kachel_pfad(out.path(), basis - 1, eine.parent()), spaeter);
    setze_zeit(&kachel_pfad(out.path(), basis - 2, oben), spaeter);
    setze_zeit(&karte, spaeter);

    let ausgabe = pyramide(out.path());
    let meldung = String::from_utf8_lossy(&gelungen(&ausgabe).stdout).into_owned();
    assert_eq!(
        schnappschuss(out.path()),
        von_grund_auf(out.path()),
        "{meldung}"
    );
}

/// `--pyramid` braucht nur das Verzeichnis, aber eines mit Baum. Ohne
/// `map.json`, oder wenn auf deren Basisstufe keine Kachel liegt, ändert
/// es nichts; ein vergessenes `--scale` kann es so gar nicht geben.
/// Jeden weiteren Schalter lehnt es ab, auch Welt und Assets, die es nur
/// laden würde.
#[test]
fn pyramide_braucht_einen_baum() {
    let leer = tempdir();
    let ausgabe = pyramide(leer.path());
    let meldung = String::from_utf8_lossy(&ausgabe.stderr);
    assert!(
        !ausgabe.status.success() && meldung.contains("map.json fehlt"),
        "{meldung}"
    );
    assert!(std::fs::read_dir(leer.path()).unwrap().next().is_none());

    let welt = tempdir();
    common::write_world(welt.path(), &[(0, 0)], gelaende);
    let out = neuer_baum("2x1-se");
    gelungen(&tiles(welt.path(), out.path(), &["--scale", "8"]));
    let karte = out.path().join("map.json");
    let mut info: serde_json::Value =
        serde_json::from_str(&std::fs::read_to_string(&karte).unwrap()).unwrap();
    info["maxZoom"] = (max_zoom(out.path()) + 1).into();
    std::fs::write(&karte, serde_json::to_string_pretty(&info).unwrap()).unwrap();
    let vorher = schnappschuss(out.path());
    let ausgabe = pyramide(out.path());
    let meldung = String::from_utf8_lossy(&ausgabe.stderr);
    assert!(
        !ausgabe.status.success() && meldung.contains("dort liegt aber keine Kachel"),
        "{meldung}"
    );
    assert_eq!(schnappschuss(out.path()), vorher);

    for schalter in [
        &["--size", "2048"][..],
        &["--center", "0", "0"],
        &["--scale", "16"],
        &["--native-levels", "1"],
        &["--tiles", "anderswo"],
        &["--prune"],
        &["--world", "anderswo"],
        &["--assets", "anderswo"],
        &["--data", "anderswo"],
    ] {
        let mut args = vec![OsStr::new("--pyramid"), out.path().as_os_str()];
        args.extend(schalter.iter().map(OsStr::new));
        let ausgabe = cli(&args);
        let meldung = String::from_utf8_lossy(&ausgabe.stderr);
        assert!(
            !ausgabe.status.success() && meldung.contains("cannot be used with"),
            "{schalter:?}: {meldung}"
        );
    }
}

/// Die Zahl der nativen Stufen gehört zum Baum wie der scale, `map.json`
/// hält sie fest. Ein Nachrendern ohne `--native-levels` nimmt sie von
/// dort und ändert an einer unveränderten Welt keine Datei; eines mit
/// einer anderen Zahl bricht ab, bevor es etwas schreibt. Mehr, als der
/// scale hergibt, heisst alle. Ein neuer Baum rendert ohne den Schalter
/// keine Stufe nativ. Einer aus einem älteren Stand ohne das Feld braucht
/// den Schalter einmal, ohne ihn bricht der Lauf ab, bevor er etwas
/// schreibt; danach steht die Zahl in `map.json`.
#[test]
fn native_stufen_gehoeren_zum_baum() {
    let welt = tempdir();
    common::write_world(welt.path(), &[(0, 0), (2, 2)], gelaende);
    let baum = neuer_baum("2x1-se");
    gelungen(&export(
        welt.path(),
        baum.path(),
        &["--scale", "16", "--native-levels", "2"],
    ));
    assert_eq!(native_in(baum.path()), Some(2));
    let vorher = schnappschuss(baum.path());

    let ausschnitt = ["--scale", "16", "--center", "8", "8", "--size", "4"];
    gelungen(&export(welt.path(), baum.path(), &ausschnitt));
    assert!(
        schnappschuss(baum.path()) == vorher,
        "ohne Schalter nicht mehr nativ"
    );

    let anders = [&ausschnitt[..], &["--native-levels", "1"]].concat();
    let ausgabe = export(welt.path(), baum.path(), &anders);
    let meldung = String::from_utf8_lossy(&ausgabe.stderr);
    assert!(
        !ausgabe.status.success() && meldung.contains("Mit --native-levels 2 weiterrendern"),
        "{meldung}"
    );
    assert!(schnappschuss(baum.path()) == vorher);

    let alle = [&ausschnitt[..], &["--native-levels", "9"]].concat();
    gelungen(&export(welt.path(), baum.path(), &alle));
    assert!(schnappschuss(baum.path()) == vorher);

    let neu = neuer_baum("2x1-se");
    let ausgabe = export(welt.path(), neu.path(), &["--scale", "16"]);
    let meldung = String::from_utf8_lossy(&gelungen(&ausgabe).stdout);
    assert!(!meldung.contains("nativ bei scale"), "{meldung}");
    assert_eq!(native_in(neu.path()), Some(0));

    let karte = neu.path().join("map.json");
    let mut info: serde_json::Value =
        serde_json::from_str(&std::fs::read_to_string(&karte).unwrap()).unwrap();
    info.as_object_mut().unwrap().remove("nativeLevels");
    std::fs::write(&karte, serde_json::to_string_pretty(&info).unwrap()).unwrap();
    let vorher = schnappschuss(neu.path());
    let ausgabe = export(welt.path(), neu.path(), &["--scale", "16"]);
    let meldung = String::from_utf8_lossy(&ausgabe.stderr);
    assert!(
        !ausgabe.status.success() && meldung.contains("nennt keine Zahl nativer Stufen"),
        "{meldung}"
    );
    assert!(schnappschuss(neu.path()) == vorher);
    gelungen(&export(
        welt.path(),
        neu.path(),
        &["--scale", "16", "--native-levels", "1"],
    ));
    assert_eq!(native_in(neu.path()), Some(1));
    gelungen(&export(welt.path(), neu.path(), &["--scale", "16"]));
    assert_eq!(native_in(neu.path()), Some(1));

    // Bei scale 12 gibt es keine native Stufe, also nichts zu fragen.
    let zwoelf = neuer_baum("2x1-se");
    gelungen(&export(welt.path(), zwoelf.path(), &["--scale", "12"]));
    let karte = zwoelf.path().join("map.json");
    let mut info: serde_json::Value =
        serde_json::from_str(&std::fs::read_to_string(&karte).unwrap()).unwrap();
    info.as_object_mut().unwrap().remove("nativeLevels");
    std::fs::write(&karte, serde_json::to_string_pretty(&info).unwrap()).unwrap();
    gelungen(&export(welt.path(), zwoelf.path(), &["--scale", "12"]));
    assert_eq!(native_in(zwoelf.path()), Some(0));
}

/// Der Radius der Mischung gehört zum Baum wie die nativen Stufen: Ein
/// Nachrendern ohne `--biome-blend` nimmt ihn aus `map.json` und ändert an
/// einer unveränderten Welt keine Datei, eines mit einem anderen bricht ab,
/// bevor es etwas schreibt, und `--pyramid` behält ihn. Ein neuer Baum
/// bekommt die Vorgabe 2. Einer aus einem älteren Stand ohne das Feld nimmt
/// den Schalter oder die Vorgabe, sagt es und trägt den Radius ein.
#[test]
fn mischung_gehoert_zum_baum() {
    let welt = tempdir();
    common::write_world(welt.path(), &[(0, 0), (2, 2)], gelaende);
    let baum = neuer_baum("2x1-se");
    gelungen(&export(
        welt.path(),
        baum.path(),
        &["--scale", "16", "--biome-blend", "3"],
    ));
    assert_eq!(mischung_in(baum.path()), Some(3));
    let vorher = schnappschuss(baum.path());

    let ausschnitt = ["--scale", "16", "--center", "8", "8", "--size", "4"];
    gelungen(&export(welt.path(), baum.path(), &ausschnitt));
    assert!(
        schnappschuss(baum.path()) == vorher,
        "ohne Schalter anders gemischt"
    );

    let anders = [&ausschnitt[..], &["--biome-blend", "1"]].concat();
    let ausgabe = export(welt.path(), baum.path(), &anders);
    let meldung = String::from_utf8_lossy(&ausgabe.stderr);
    assert!(
        !ausgabe.status.success() && meldung.contains("Mit --biome-blend 3 weiterrendern"),
        "{meldung}"
    );
    assert!(schnappschuss(baum.path()) == vorher);

    gelungen(&cli(&[OsStr::new("--pyramid"), baum.path().as_os_str()]));
    assert_eq!(mischung_in(baum.path()), Some(3), "--pyramid");

    let neu = neuer_baum("2x1-se");
    gelungen(&export(welt.path(), neu.path(), &["--scale", "16"]));
    assert_eq!(mischung_in(neu.path()), Some(2));

    let karte = neu.path().join("map.json");
    let mut info: serde_json::Value =
        serde_json::from_str(&std::fs::read_to_string(&karte).unwrap()).unwrap();
    info.as_object_mut().unwrap().remove("biomeBlend");
    std::fs::write(&karte, serde_json::to_string_pretty(&info).unwrap()).unwrap();
    let ausgabe = export(
        welt.path(),
        neu.path(),
        &["--scale", "16", "--biome-blend", "0"],
    );
    let meldung = String::from_utf8_lossy(&gelungen(&ausgabe).stdout);
    assert!(
        meldung.contains("nennt keinen Radius der Mischung"),
        "{meldung}"
    );
    assert_eq!(mischung_in(neu.path()), Some(0));
}

/// `--area` zeichnet nur sein Rechteck, nach aussen auf ganze Chunks
/// gerundet, mit den Ecken in beliebiger Reihenfolge: Der Baum gleicht dem
/// über eine Welt ohne die Chunks ausserhalb. Das Rechteck gehört zum Baum
/// wie der Radius der Mischung: Ein Nachrendern ohne `--area` nimmt es aus
/// `map.json` und ändert an einer unveränderten Welt keine Datei, eines mit
/// einem anderen bricht ab, ebenso `--area` auf einem Baum ohne. Ohne
/// `--area` nennt `map.json` die Hülle der fertig erzeugten Chunks.
#[test]
fn rechteck_gehoert_zum_baum() {
    let welt = tempdir();
    common::write_world(welt.path(), &[(0, 0), (1, 0), (2, 0), (0, 1)], gelaende);
    let innen = tempdir();
    common::write_world(innen.path(), &[(0, 0), (1, 0)], gelaende);
    let rechteck = ["--scale", "16", "--area", "0", "0", "20", "5"];
    let baum = neuer_baum("2x1-se");
    gelungen(&export(welt.path(), baum.path(), &rechteck));
    assert_eq!(
        rechteck_in(baum.path()),
        (Some(vec![0, 0, 32, 16]), Some(true))
    );
    let ohne = neuer_baum("2x1-se");
    gelungen(&export(innen.path(), ohne.path(), &rechteck));
    assert!(
        schnappschuss(baum.path()) == schnappschuss(ohne.path()),
        "ohne die Chunks ausserhalb"
    );
    let gedreht = neuer_baum("2x1-se");
    gelungen(&export(
        welt.path(),
        gedreht.path(),
        &["--scale", "16", "--area", "20", "5", "0", "0"],
    ));
    assert!(
        schnappschuss(baum.path()) == schnappschuss(gedreht.path()),
        "Ecken vertauscht"
    );

    let vorher = schnappschuss(baum.path());
    let ausschnitt = ["--scale", "16", "--center", "8", "8", "--size", "4"];
    gelungen(&export(welt.path(), baum.path(), &ausschnitt));
    assert!(
        schnappschuss(baum.path()) == vorher,
        "ohne Schalter ein anderes Rechteck"
    );
    let ausgabe = export(
        welt.path(),
        baum.path(),
        &["--scale", "16", "--area", "0", "0", "40", "5"],
    );
    let meldung = String::from_utf8_lossy(&ausgabe.stderr);
    assert!(
        !ausgabe.status.success() && meldung.contains("Mit --area 0 0 31 15 weiterrendern"),
        "{meldung}"
    );
    assert!(schnappschuss(baum.path()) == vorher);

    let voll = neuer_baum("2x1-se");
    gelungen(&export(welt.path(), voll.path(), &["--scale", "16"]));
    assert_eq!(rechteck_in(voll.path()), (Some(vec![0, 0, 48, 32]), None));
    let ausgabe = export(welt.path(), voll.path(), &rechteck);
    let meldung = String::from_utf8_lossy(&ausgabe.stderr);
    assert!(
        !ausgabe.status.success() && meldung.contains("gehört zu einem Baum ohne --area"),
        "{meldung}"
    );
}

/// Die Version der weichen Beleuchtung kommt aus der Datenversion in
/// `level.dat` und gehört zum Baum: Eine Welt aus 26.2 trägt `26.2` ein,
/// nach dem Wechsel auf 26.3 bricht ein Lauf in denselben Baum ab und lässt
/// ihn, wie er ist. Ein Baum aus einem älteren Stand ohne das Feld bekommt
/// die Version der Welt.
#[test]
fn version_der_weichen_beleuchtung_gehoert_zum_baum() {
    let welt = tempdir();
    common::write_world(welt.path(), &[(0, 0)], gelaende);
    common::write_wurzel(welt.path(), 1);
    let baum = neuer_baum("2x1-se");
    let lauf = ["--scale", "16"];
    let ausgabe = gelungen(&export(welt.path(), baum.path(), &lauf))
        .stdout
        .clone();
    assert!(
        String::from_utf8_lossy(&ausgabe)
            .contains("Datenversion 4903 aus level.dat, weiche Beleuchtung wie 26.2"),
        "{}",
        String::from_utf8_lossy(&ausgabe)
    );
    let version = |dir: &Path| -> Option<String> {
        let text = std::fs::read_to_string(dir.join("map.json")).expect("map.json lesen");
        let info: serde_json::Value = serde_json::from_str(&text).expect("map.json auswerten");
        info["ambientOcclusion"].as_str().map(str::to_string)
    };
    assert_eq!(version(baum.path()).as_deref(), Some("26.2"));

    let vorher = schnappschuss(baum.path());
    common::write_level_dat_mit(welt.path(), 5023);
    let ausgabe = export(welt.path(), baum.path(), &lauf);
    let meldung = String::from_utf8_lossy(&ausgabe.stderr);
    assert!(
        !ausgabe.status.success()
            && meldung.contains("weichen Beleuchtung von 26.2, die Welt ist 26.3"),
        "{meldung}"
    );
    assert!(schnappschuss(baum.path()) == vorher);

    let karte = baum.path().join("map.json");
    let mut info: serde_json::Value =
        serde_json::from_str(&std::fs::read_to_string(&karte).unwrap()).unwrap();
    info.as_object_mut().unwrap().remove("ambientOcclusion");
    std::fs::write(&karte, serde_json::to_string(&info).unwrap()).unwrap();
    let ausgabe = gelungen(&export(welt.path(), baum.path(), &lauf))
        .stdout
        .clone();
    assert!(
        String::from_utf8_lossy(&ausgabe).contains("nennt keine Version der weichen Beleuchtung")
    );
    assert_eq!(version(baum.path()).as_deref(), Some("26.3"));
}

/// Das Rechteck und `areaFixed`, wie `map.json` sie nennt.
fn rechteck_in(dir: &Path) -> (Option<Vec<i64>>, Option<bool>) {
    let text = std::fs::read_to_string(dir.join("map.json")).expect("map.json lesen");
    let info: serde_json::Value = serde_json::from_str(&text).expect("map.json auswerten");
    let area = info["area"]
        .as_array()
        .map(|werte| werte.iter().map(|w| w.as_i64().unwrap()).collect());
    (area, info["areaFixed"].as_bool())
}

/// `map.json` trägt den Wasserspiegel der Dimension aus ihrem Generator in
/// `world_gen_settings.dat`: Noise Settings des Spiels per ID, eigene mit
/// ihrem `sea_level`, flach −63; unbekannte Noise Settings und eine Welt
/// ohne die Datei `null`. Eine gesetzte Weltgrenze nennt der Lauf als
/// `--area`, ohne sie anzuwenden; die Vorgabe des Spiels nennt er nicht.
#[test]
fn wasserspiegel_und_weltgrenze() {
    use fastnbt::Value;
    let generator = |art: &str, settings: Option<Value>| {
        let mut eintrag = HashMap::from([("type".to_string(), Value::String(art.to_string()))]);
        if let Some(settings) = settings {
            eintrag.insert("settings".to_string(), settings);
        }
        Value::Compound(eintrag)
    };
    let id = |id: &str| Some(Value::String(id.to_string()));
    let eigene = Value::Compound(HashMap::from([("sea_level".to_string(), Value::Int(40))]));
    let faelle = [
        (
            Some(generator("minecraft:noise", id("minecraft:overworld"))),
            Some(63),
        ),
        (Some(generator("minecraft:noise", Some(eigene))), Some(40)),
        (Some(generator("minecraft:flat", None)), Some(-63)),
        (Some(generator("minecraft:noise", id("pack:eigene"))), None),
        (None, None),
    ];
    for (generator, soll) in faelle {
        let welt = tempdir();
        common::write_world(welt.path(), &[(0, 0)], gelaende);
        common::write_level_dat(welt.path());
        if let Some(generator) = generator.clone() {
            common::write_gen_settings_mit(welt.path(), 1, generator);
        }
        let baum = neuer_baum("2x1-se");
        gelungen(&export(welt.path(), baum.path(), &["--scale", "16"]));
        let text = std::fs::read_to_string(baum.path().join("map.json")).unwrap();
        let info: serde_json::Value = serde_json::from_str(&text).unwrap();
        assert!(info.get("seaLevel").is_some(), "{generator:?}");
        assert_eq!(info["seaLevel"].as_i64(), soll, "{generator:?}");
    }

    for (size, nennt) in [(100.0, true), (59_999_968.0, false)] {
        let welt = tempdir();
        common::write_world(welt.path(), &[(0, 0)], gelaende);
        common::write_level_dat(welt.path());
        common::write_grenze(welt.path(), [8.0, 8.0], size);
        let baum = neuer_baum("2x1-se");
        let ausgabe = export(welt.path(), baum.path(), &["--scale", "16"]);
        let log = String::from_utf8_lossy(&gelungen(&ausgabe).stdout).into_owned();
        assert_eq!(
            log.contains("nur sie zeichnet --area -48 -48 63 63"),
            nennt,
            "{log}"
        );
        assert_eq!(rechteck_in(baum.path()).1, None, "nur genannt");
    }
}

/// Der Radius der Mischung, wie `map.json` ihn nennt.
fn mischung_in(dir: &Path) -> Option<u64> {
    let text = std::fs::read_to_string(dir.join("map.json")).expect("map.json lesen");
    let info: serde_json::Value = serde_json::from_str(&text).expect("map.json auswerten");
    info["biomeBlend"].as_u64()
}

/// Die Zahl der nativen Stufen, wie `map.json` sie nennt.
fn native_in(dir: &Path) -> Option<u64> {
    let text = std::fs::read_to_string(dir.join("map.json")).expect("map.json lesen");
    let info: serde_json::Value = serde_json::from_str(&text).expect("map.json auswerten");
    info["nativeLevels"].as_u64()
}

/// `--resume` rendert auf der Basis nur, was fehlt: vorhandene Kacheln
/// bleiben unangetastet, gelöschte kommen wieder, ebenso die jüngste, die
/// ein Stromausfall zerrissen hat: mit gutem Kopf, in voller Länge und mit
/// Nullen in der zweiten Hälfte. Die nativen Stufen rendert es ganz neu,
/// denn dort kann `--pyramid` eine Kachel verkleinert haben, bevor die
/// Basis darunter fertig war: hier aus den Kindern ohne das gelöschte. Am
/// Ende steht Byte für Byte dasselbe da wie nach einem Lauf in einem Stück.
/// Rate und Grösse zählen nur, was der Lauf gerendert hat.
#[test]
fn resume_rendert_nur_was_fehlt() {
    let welt = tempdir();
    // Östlich vom Ursprung, damit Kacheln sich eine Elternkachel teilen: am
    // Ursprung trennt die Pyramide Spalte -1 von Spalte 0.
    let chunks: Vec<(i32, i32)> = (4..8).map(|x| (x, 0)).collect();
    common::write_world(welt.path(), &chunks, gelaende);
    let out = neuer_baum("2x1-se");
    gelungen(&tiles(welt.path(), out.path(), &["--scale", "8"]));
    let soll = schnappschuss(out.path());
    let z = max_zoom(out.path());
    let basis = kacheln(out.path(), z);
    let nativ = kacheln(out.path(), z - 1);
    // Eine Basiskachel mit Geschwistern: ohne sie zeigt die Elternkachel
    // noch etwas.
    let kind = *basis
        .keys()
        .find(|tile| {
            let eltern = tile.parent();
            basis.keys().filter(|t| t.parent() == eltern).count() > 1
        })
        .expect("Geschwister auf der Basis");
    let (weg, weg_nativ) = (basis[&kind].clone(), nativ[&kind.parent()].clone());
    let mut andere = basis
        .iter()
        .filter(|(t, _)| **t != kind)
        .map(|(_, p)| p.clone());
    let (bleibt, zerrissen) = (
        andere.next().unwrap(),
        andere.next().expect("drei Basiskacheln"),
    );
    let groesse = |pfad: &Path| std::fs::metadata(pfad).unwrap().len();
    let neu = groesse(&weg) + groesse(&zerrissen);
    for pfad in [&weg, &weg_nativ] {
        std::fs::remove_file(pfad).unwrap();
    }
    gelungen(&pyramide(out.path()));
    let verkleinert = std::fs::read(&weg_nativ).expect("--pyramid baut die native Kachel");
    let eltern = kind.parent();
    assert_ne!(
        verkleinert,
        soll[&format!("{}/{}/{}.webp", z - 1, eltern.x, eltern.y)]
    );
    // Der Lauf brach vor einer Stunde ab. Zuletzt schrieb er diese Kachel,
    // und der Strom fiel aus, bevor ihre zweite Hälfte auf der Platte stand.
    zerreisse(&zerrissen);
    let damals = SystemTime::now() - Duration::from_secs(3600);
    for pfad in basis.values().filter(|pfad| pfad.is_file()) {
        setze_zeit(pfad, damals);
    }
    setze_zeit(&zerrissen, damals + Duration::from_secs(600));
    let vorher = zeit_von(&bleibt);
    // Mit nativen Stufen baut der Lauf die ganze Pyramide darüber neu.
    let oben: Vec<PathBuf> = (0..z - 1)
        .flat_map(|stufe| kacheln(out.path(), stufe).into_values())
        .collect();
    assert!(!oben.is_empty(), "keine Pyramide über der nativen Stufe");
    for pfad in &oben {
        setze_zeit(pfad, damals);
    }

    let ausgabe = tiles(welt.path(), out.path(), &["--scale", "8", "--resume"]);
    let meldung = String::from_utf8_lossy(&gelungen(&ausgabe).stdout);
    for erwartet in [
        "Kacheln:    2 geschrieben".to_string(),
        format!("{} vorhandene Kacheln übersprungen", basis.len() - 2),
        format!("{:.0} kB je Kachel", neu as f64 / 2.0 / 1024.0),
        // Mit Karte steht dahinter noch " + GPU".
        format!("{} Kacheln nativ bei scale 4", nativ.len()),
    ] {
        assert!(
            meldung.contains(&erwartet),
            "{erwartet} fehlt in: {meldung}"
        );
    }
    assert!(weg.is_file(), "die gelöschte Basiskachel fehlt weiterhin");
    assert_eq!(
        zeit_von(&bleibt),
        vorher,
        "vorhandene Basiskachel neu gerendert"
    );
    for pfad in &oben {
        assert_ne!(
            zeit_von(pfad),
            damals,
            "{} nicht neu gebaut",
            pfad.display()
        );
    }
    assert_eq!(schnappschuss(out.path()), soll);
}

/// Ohne native Stufen baut `--resume` die ganze Pyramide neu, wie jeder
/// Lauf: auch über Basiskacheln, die es nicht neu rendert, und auch eine
/// Elternkachel, die ein Stromausfall zerrissen hat und dieselbe Zeit trägt
/// wie alle anderen. Die zerrissene schreibt es neu; jede andere hat schon
/// dieselben Bytes und bleibt mit ihrer Zeit liegen. Am Ende steht derselbe
/// Baum da wie nach einem Lauf in einem Stück.
#[test]
fn resume_ohne_native_stufen_baut_die_pyramide_neu() {
    let welt = tempdir();
    let chunks: Vec<(i32, i32)> = (0..4)
        .flat_map(|x| (0..4).map(move |z| (x * 3, z * 3)))
        .collect();
    common::write_world(welt.path(), &chunks, gelaende);
    let out = neuer_baum("2x1-se");
    let args = ["--scale", "8", "--native-levels", "0"];
    gelungen(&tiles(welt.path(), out.path(), &args));
    let soll = schnappschuss(out.path());
    let basis = max_zoom(out.path());
    assert!(basis > 1, "keine Pyramide zu prüfen");

    let damals = SystemTime::now() - Duration::from_secs(3600);
    let unten = kacheln(out.path(), basis);
    for pfad in unten.values() {
        setze_zeit(pfad, damals);
    }
    let mut reihe = unten.values();
    let (weg, frisch, bleibt) = (
        reihe.next().unwrap(),
        reihe.next().unwrap(),
        reihe.next().expect("drei Basiskacheln"),
    );
    std::fs::remove_file(weg).unwrap();
    let zuletzt = damals + Duration::from_secs(600);
    setze_zeit(frisch, zuletzt);
    let oben: Vec<PathBuf> = (0..basis)
        .flat_map(|z| kacheln(out.path(), z).into_values())
        .collect();
    for pfad in &oben {
        setze_zeit(pfad, damals);
    }
    let zerrissen = &oben[oben.len() / 2];
    zerreisse(zerrissen);
    setze_zeit(zerrissen, damals);

    let fortsetzen = [&args[..], &["--resume"]].concat();
    gelungen(&tiles(welt.path(), out.path(), &fortsetzen));
    assert_eq!(
        zeit_von(bleibt),
        damals,
        "vorhandene Basiskachel neu gerendert"
    );
    assert_ne!(
        zeit_von(frisch),
        zuletzt,
        "frische Basiskachel nicht neu gerendert"
    );
    for pfad in &oben {
        if pfad == zerrissen {
            assert_ne!(
                zeit_von(pfad),
                damals,
                "zerrissene Elternkachel nicht neu geschrieben"
            );
        } else {
            assert_eq!(
                zeit_von(pfad),
                damals,
                "{} trotz gleicher Bytes neu geschrieben",
                pfad.display()
            );
        }
    }
    assert_eq!(schnappschuss(out.path()), soll);
}

/// Ein voller Lauf über einen bestehenden Baum lässt jede Kachel und jede
/// Datei der Höhen liegen, die schon dieselben Bytes hat, mit ihrer Zeit,
/// und schreibt jede geänderte neu. Am Ende stehen dieselben Bytes da wie
/// nach einem Lauf in einen leeren Baum, und das Protokoll für `--resume`
/// ist weg.
#[test]
fn voller_lauf_laesst_gleiche_dateien_liegen() {
    let welt = tempdir();
    let chunks: Vec<(i32, i32)> = (0..4)
        .flat_map(|x| (0..4).map(move |z| (x * 3, z * 3)))
        .collect();
    common::write_world(welt.path(), &chunks, gelaende);
    let out = neuer_baum("2x1-se");
    let args = ["--scale", "8", "--native-levels", "0"];
    gelungen(&tiles(welt.path(), out.path(), &args));
    let vorher = schnappschuss(out.path());
    let damals = SystemTime::now() - Duration::from_secs(3600);
    for rel in vorher.keys() {
        setze_zeit(&out.path().join(rel), damals);
    }

    // Im Chunk (0, 0) wird der Boden zu Stein.
    common::write_world(welt.path(), &chunks, |x, y, z| match (x, y, z) {
        (0..16, 2, 0..16) => "minecraft:stone",
        _ => gelaende(x, y, z),
    });
    let ausgabe = tiles(welt.path(), out.path(), &args);
    let meldung = String::from_utf8_lossy(&gelungen(&ausgabe).stdout).into_owned();
    let nachher = schnappschuss(out.path());
    let leer = neuer_baum("2x1-se");
    gelungen(&tiles(welt.path(), leer.path(), &args));
    let ohne_karte = |mut dateien: BTreeMap<String, Vec<u8>>| {
        // Das Salz der Kennung ist je Baum ein anderes.
        dateien.remove("map.json");
        dateien
    };
    assert_eq!(
        ohne_karte(nachher.clone()),
        ohne_karte(schnappschuss(leer.path()))
    );

    let basis = format!("{}/", max_zoom(out.path()));
    let (mut gleich, mut anders, mut gleich_in_der_basis) = (0, 0, 0);
    for (rel, bytes) in ohne_karte(nachher) {
        let zeit = zeit_von(&out.path().join(&rel));
        if vorher.get(&rel) == Some(&bytes) {
            assert_eq!(zeit, damals, "{rel} trotz gleicher Bytes neu geschrieben");
            gleich += 1;
            gleich_in_der_basis += usize::from(rel.starts_with(&basis));
        } else {
            assert_ne!(zeit, damals, "{rel} geändert, aber nicht neu geschrieben");
            anders += 1;
        }
    }
    assert!(gleich > 0 && anders > 0, "{gleich} gleich, {anders} anders");
    let zeile = format!(", {gleich_in_der_basis} gleich geblieben,");
    assert!(meldung.contains(&zeile), "{zeile} fehlt in: {meldung}");
    assert!(!out.path().join("stand-neu-liegen.bin").exists());
}

/// Ein Lauf über einen bestehenden Baum desselben Renderers kodiert keine
/// Kachel, die schon dieselben Pixel zeigt, auf keiner Stufe; jede bleibt
/// mit ihrer Zeit liegen. Eine Kachel, die jemand anders schrieb, kodiert
/// er neu, auch wenn ihre Pixel im Hash stehen. Ein Update nach einem
/// geänderten Block kodiert im Gebiet nur, was neue Pixel hat. Am Ende
/// stehen jedes Mal dieselben Bytes da wie nach einem Lauf in einen leeren
/// Baum. Ohne native Stufen entstehen die Eltern im Speicher, mit einer von
/// der Platte.
/// Siehe docs/benutzung/updates.md, „Gleiche Pixel“.
#[test]
fn gleiche_pixel_werden_nicht_kodiert() {
    let ohne_karte = |mut dateien: BTreeMap<String, Vec<u8>>| {
        // Das Salz der Kennung ist je Baum ein anderes.
        dateien.remove("map.json");
        dateien
    };
    let zeiten = |dir: &Path| -> BTreeMap<String, SystemTime> {
        dateien(dir)
            .into_iter()
            .map(|rel| {
                let zeit = zeit_von(&dir.join(&rel));
                (rel, zeit)
            })
            .collect()
    };
    let nicht_kodiert = |ausgabe: &Output| -> usize {
        let log = String::from_utf8_lossy(&gelungen(ausgabe).stdout).into_owned();
        log.lines()
            .find_map(|zeile| {
                zeile
                    .strip_prefix("Pixel:")?
                    .split_whitespace()
                    .next()?
                    .parse()
                    .ok()
            })
            .unwrap_or_else(|| panic!("keine Zeile Pixel: {log}"))
    };
    for stufen in ["0", "1"] {
        let welt = tempdir();
        let chunks: Vec<(i32, i32)> = (0..4)
            .flat_map(|x| (0..4).map(move |z| (x * 3, z * 3)))
            .collect();
        common::write_world(welt.path(), &chunks, gelaende);
        let args = ["--scale", "8", "--native-levels", stufen];
        let out = neuer_baum("2x1-se");
        gelungen(&tiles(welt.path(), out.path(), &args));
        let vorher = ohne_karte(schnappschuss(out.path()));
        let damals = zeiten(out.path());

        let noch_einmal = tiles(welt.path(), out.path(), &args);
        assert_eq!(nicht_kodiert(&noch_einmal), damals.len(), "{stufen}");
        assert_eq!(zeiten(out.path()), damals, "{stufen}");
        assert_eq!(ohne_karte(schnappschuss(out.path())), vorher, "{stufen}");

        // Jemand anders legt die Bytes einer anderen Kachel an ihre Stelle.
        let basis = kacheln(out.path(), max_zoom(out.path()));
        let mut pfade = basis.values();
        let (fremd, quelle) = (pfade.next().unwrap(), pfade.next().unwrap());
        std::fs::write(fremd, std::fs::read(quelle).unwrap()).unwrap();
        let danach = tiles(welt.path(), out.path(), &args);
        assert_eq!(nicht_kodiert(&danach), damals.len() - 1, "{stufen}");
        assert_eq!(
            ohne_karte(schnappschuss(out.path())),
            vorher,
            "{stufen}: fremde Kachel"
        );

        // Ein Block an der Oberfläche bekommt eine andere Farbe.
        common::write_world(welt.path(), &chunks, |x, y, z| match (x, y, z) {
            (1, 2, 1) => "minecraft:blauwuerfel",
            _ => gelaende(x, y, z),
        });
        common::setze_stempel(welt.path(), 0, 0, 2);
        let update: Vec<&str> = args.iter().copied().chain(["--update"]).collect();
        let gespart = nicht_kodiert(&tiles(welt.path(), out.path(), &update));
        let leer = neuer_baum("2x1-se");
        gelungen(&tiles(welt.path(), leer.path(), &args));
        let soll = ohne_karte(schnappschuss(leer.path()));
        assert_eq!(
            ohne_karte(schnappschuss(out.path())),
            soll,
            "{stufen}: Update"
        );
        let neu = soll
            .iter()
            .filter(|(rel, bytes)| vorher.get(*rel) != Some(*bytes))
            .count();
        assert!(
            gespart > 0 && neu > 0,
            "{stufen}: {gespart} nicht kodiert, {neu} neu"
        );
    }
}

/// Mit `--compact` packt ein neuer Baum kompakt und merkt es sich in
/// `map.json`. Jeder spätere Lauf auf ihm packt so, auch ohne den Schalter,
/// und `--pyramid` baut seine Eltern ebenso. Die Pixel sind dieselben wie
/// schnell gepackt, die Bytes weniger. Ein bestehender schneller Baum
/// bleibt mit `--compact` schnell und sagt es.
/// Siehe docs/entscheidungen/0092-kompakt-ohne-vorhersage.md.
#[test]
fn kompakt_bleibt_beim_baum() {
    let welt = tempdir();
    let chunks: Vec<(i32, i32)> = (0..4)
        .flat_map(|x| (0..4).map(move |z| (x * 3, z * 3)))
        .collect();
    common::write_world(welt.path(), &chunks, gelaende);
    let args = ["--scale", "8", "--native-levels", "0"];
    // Angelegt verlustfrei schnell; jeder Lauf danach packt mit der Stufe des Baums.
    let erst: Vec<&str> = args
        .iter()
        .copied()
        .chain(["--quality", "maximal"])
        .collect();
    let mit: Vec<&str> = args.iter().copied().chain(["--compact"]).collect();
    let ohne_karte = |mut dateien: BTreeMap<String, Vec<u8>>| {
        dateien.remove("map.json");
        dateien
    };
    let karte = |dir: &Path| -> serde_json::Value {
        serde_json::from_str(&std::fs::read_to_string(dir.join("map.json")).unwrap()).unwrap()
    };
    let meldung =
        |ausgabe: &Output| String::from_utf8_lossy(&gelungen(ausgabe).stdout).into_owned();

    let schnell = neuer_baum("2x1-se");
    gelungen(&tiles(welt.path(), schnell.path(), &erst));
    assert_eq!(karte(schnell.path()).get("compact"), None);
    let kompakt = neuer_baum("2x1-se");
    let erster = meldung(&tiles(welt.path(), kompakt.path(), &mit));
    assert!(erster.contains("Packen:     kompakt"), "{erster}");
    assert_eq!(karte(kompakt.path())["compact"], true);

    // Dieselben Pixel, weniger Bytes.
    let kacheln = dateien(schnell.path());
    assert_eq!(kacheln, dateien(kompakt.path()));
    let (mut a, mut b) = (0, 0);
    for rel in &kacheln {
        let (pa, pb) = (schnell.path().join(rel), kompakt.path().join(rel));
        assert_eq!(bild(&pa), bild(&pb), "{rel}");
        a += std::fs::metadata(&pa).unwrap().len();
        b += std::fs::metadata(&pb).unwrap().len();
    }
    assert!(b < a, "kompakt {b} Bytes, schnell {a}");

    // Ohne den Schalter packt ein Lauf weiter kompakt.
    let vorher = ohne_karte(schnappschuss(kompakt.path()));
    let basis = max_zoom(kompakt.path());
    let weg = kacheln
        .iter()
        .find(|rel| rel.starts_with(&format!("{basis}/")))
        .unwrap();
    std::fs::remove_file(kompakt.path().join(weg)).unwrap();
    gelungen(&tiles(welt.path(), kompakt.path(), &args));
    assert_eq!(ohne_karte(schnappschuss(kompakt.path())), vorher);
    assert_eq!(karte(kompakt.path())["compact"], true);

    // `--pyramid` baut eine Elternkachel kompakt nach.
    let eltern = kacheln
        .iter()
        .find(|rel| rel.starts_with(&format!("{}/", basis - 1)))
        .unwrap();
    std::fs::remove_file(kompakt.path().join(eltern)).unwrap();
    gelungen(&pyramide(kompakt.path()));
    assert_eq!(
        std::fs::read(kompakt.path().join(eltern)).unwrap(),
        vorher[eltern]
    );

    // Ein bestehender schneller Baum bleibt schnell.
    let vorher = ohne_karte(schnappschuss(schnell.path()));
    let zweiter = meldung(&tiles(welt.path(), schnell.path(), &mit));
    assert!(
        zweiter.contains("--compact gilt nur für einen neuen Baum"),
        "{zweiter}"
    );
    assert_eq!(karte(schnell.path()).get("compact"), None);
    assert_eq!(ohne_karte(schnappschuss(schnell.path())), vorher);
}

/// `--compact-tree` macht einen schnellen Baum mit einer nativen Stufe
/// kompakt. Danach hat jede Kachel dieselben Bytes wie nach einem Lauf mit
/// `--compact` in einen leeren Baum und dieselbe Zeit wie vorher, und
/// `map.json` trägt `"compact": true`. Mit `--manifest` passt das Manifest
/// zu den neuen Grössen. Ein zweiter Aufruf packt nichts neu, auch ohne die
/// Hashes, und ein Lauf danach packt kompakt.
/// Siehe docs/entscheidungen/0093-nachverdichten.md.
#[test]
fn nachverdichten_wie_kompakt() {
    let welt = tempdir();
    let chunks: Vec<(i32, i32)> = (0..4)
        .flat_map(|x| (0..4).map(move |z| (x * 3, z * 3)))
        .collect();
    common::write_world(welt.path(), &chunks, gelaende);
    let args = ["--scale", "8", "--native-levels", "1"];
    // Angelegt verlustfrei schnell; jeder Lauf danach packt mit der Stufe des Baums.
    let erst: Vec<&str> = args
        .iter()
        .copied()
        .chain(["--quality", "maximal"])
        .collect();
    let ohne_karte = |mut dateien: BTreeMap<String, Vec<u8>>| {
        dateien.remove("map.json");
        dateien
    };
    let zeiten = |dir: &Path| -> BTreeMap<String, SystemTime> {
        dateien(dir)
            .into_iter()
            .map(|rel| {
                let zeit = zeit_von(&dir.join(&rel));
                (rel, zeit)
            })
            .collect()
    };
    let baum = neuer_baum("2x1-se");
    gelungen(&tiles(welt.path(), baum.path(), &erst));
    let damals = zeiten(baum.path());
    let verdichte = |extra: &[&str]| -> String {
        let mut schalter = vec![OsStr::new("--compact-tree"), baum.path().as_os_str()];
        schalter.extend(extra.iter().map(OsStr::new));
        String::from_utf8_lossy(&gelungen(&cli(&schalter)).stdout).into_owned()
    };

    let erster = verdichte(&["--manifest"]);
    assert!(
        erster.contains(&format!("Verdichtet: {} Kacheln", damals.len())),
        "{erster}"
    );
    let soll = neuer_baum("2x1-se");
    let mit: Vec<&str> = args.iter().copied().chain(["--compact"]).collect();
    gelungen(&tiles(welt.path(), soll.path(), &mit));
    assert_eq!(
        ohne_karte(schnappschuss(baum.path())),
        ohne_karte(schnappschuss(soll.path()))
    );
    assert_eq!(zeiten(baum.path()), damals);
    let karte: serde_json::Value =
        serde_json::from_str(&std::fs::read_to_string(baum.path().join("map.json")).unwrap())
            .unwrap();
    assert_eq!(karte["compact"], true);
    assert_eq!(manifest(baum.path()), manifest_soll(baum.path()));

    let zweiter = verdichte(&[]);
    assert!(zweiter.contains("Verdichtet: 0 Kacheln"), "{zweiter}");
    std::fs::remove_dir_all(baum.path().join("pixel")).unwrap();
    let dritter = verdichte(&[]);
    assert!(dritter.contains("Verdichtet: 0 Kacheln"), "{dritter}");

    let basis = max_zoom(baum.path());
    let weg = damals
        .keys()
        .find(|rel| rel.starts_with(&format!("{basis}/")))
        .unwrap();
    std::fs::remove_file(baum.path().join(weg)).unwrap();
    gelungen(&tiles(welt.path(), baum.path(), &args));
    assert_eq!(
        ohne_karte(schnappschuss(baum.path())),
        ohne_karte(schnappschuss(soll.path()))
    );
}

/// Auch Schicht und Rest des Reliefs packt `--compact-tree` kompakt nach,
/// mit ihren alten Zeiten; mit `--manifest` stimmen alle drei Manifeste.
/// Siehe docs/entscheidungen/0093-nachverdichten.md.
#[test]
fn nachverdichten_mit_der_schicht() {
    let welt = tempdir();
    baue_update_welt(welt.path(), hell_am_hang, &[], 1);
    let args = ["--camera", "top-north", "--scale", "8", "--relief", "slope"];
    // Angelegt verlustfrei schnell; jeder Lauf danach packt mit der Stufe des Baums.
    let erst: Vec<&str> = args
        .iter()
        .copied()
        .chain(["--quality", "maximal"])
        .collect();
    let zeiten = |dir: &Path| -> BTreeMap<String, SystemTime> {
        dateien(dir)
            .into_iter()
            .map(|rel| {
                let zeit = zeit_von(&dir.join(&rel));
                (rel, zeit)
            })
            .collect()
    };
    let baum = neuer_baum("top-north-s");
    gelungen(&export(welt.path(), baum.path(), &erst));
    let damals = zeiten(baum.path());
    assert!(
        damals.keys().any(|rel| rel.starts_with("relief/rest/")),
        "kein Rest"
    );
    gelungen(&cli(&[
        OsStr::new("--compact-tree"),
        baum.path().as_os_str(),
        OsStr::new("--manifest"),
    ]));

    let soll = neuer_baum("top-north-s");
    gelungen(&export(
        welt.path(),
        soll.path(),
        &[&args[..], &["--compact"]].concat(),
    ));
    let ohne_karte = |mut dateien: BTreeMap<String, Vec<u8>>| {
        dateien.remove("map.json");
        dateien
    };
    assert_eq!(
        ohne_karte(schnappschuss(baum.path())),
        ohne_karte(schnappschuss(soll.path()))
    );
    assert_eq!(zeiten(baum.path()), damals);
    for ordner in ["", "relief", "relief/rest"] {
        let dir = baum.path().join(ordner);
        assert_eq!(manifest(&dir), manifest_soll(&dir), "{ordner}");
    }
}

/// Nach einem Update, das vor der Pyramide abbrach, legt `--compact-tree`
/// keine Hashes ab. Sonst sähe das nächste Update ohne `--resume` Treffer
/// für die neuen Basiskacheln und liesse ihre Eltern von der Platte
/// veraltet. Danach gleicht der Baum einem vollen kompakten Lauf, auf jeder
/// Stufe, mit nativen Stufen und ohne. Ein Thread, damit der Abbruch immer
/// dieselben Kacheln trifft.
/// Siehe docs/entscheidungen/0124-pyramide-nur-ueber-neuen-kindern.md.
#[test]
fn nachverdichten_nach_abbruch_ohne_hashes() {
    for native in ["0", "9"] {
        let welt = tempdir();
        baue_gelaende(welt.path());
        let baum = neuer_baum("2x1-se");
        let extra = ["--scale", "16", "--native-levels", native];
        // Angelegt verlustfrei schnell; jeder Lauf danach packt mit der Stufe des Baums.
        let erst: Vec<&str> = extra
            .iter()
            .copied()
            .chain(["--quality", "maximal"])
            .collect();
        gelungen(&export(welt.path(), baum.path(), &erst));
        baue_aenderungen(welt.path());
        let update = [&extra[..], &["--update", "--threads", "1"]].concat();
        let abbruch = update_mit_abbruch(welt.path(), baum.path(), &update, "vor-pyramide");
        assert!(!abbruch.status.success(), "{native}");
        let verdichtet = gelungen(&cli(&[
            OsStr::new("--compact-tree"),
            baum.path().as_os_str(),
        ]))
        .stdout
        .clone();
        let text = String::from_utf8_lossy(&verdichtet);
        assert!(text.contains("Hashes:     keine neuen"), "{native}: {text}");
        gelungen(&export(welt.path(), baum.path(), &update));

        let voll = neuer_baum("2x1-se");
        gelungen(&export(
            welt.path(),
            voll.path(),
            &[&extra[..], &["--compact"]].concat(),
        ));
        let ohne_karte = |dir: &Path| {
            let mut dateien = schnappschuss(dir);
            dateien.remove("map.json");
            dateien
        };
        let (ist, soll) = (ohne_karte(baum.path()), ohne_karte(voll.path()));
        let anders: Vec<&String> = ist
            .keys()
            .chain(soll.keys())
            .filter(|k| ist.get(*k) != soll.get(*k))
            .collect();
        assert!(anders.is_empty(), "--native-levels {native}: {anders:?}");
    }
}

/// Auch die Eltern, die im Speicher entstehen, kodiert ein zweiter Lauf
/// nicht, wenn sie schon dieselben Pixel zeigen. Auf einem Thread, damit
/// die Streifen breit genug für sie sind.
#[test]
fn gleiche_pixel_auch_im_speicher() {
    let welt = weite_welt();
    let args = ["--scale", "32", "--native-levels", "0"];
    let out = neuer_baum("2x1-se");
    let erster = export_auf(1, welt.path(), out.path(), &args);
    let meldung = String::from_utf8_lossy(&gelungen(&erster).stdout).into_owned();
    assert!(meldung.contains(IM_SPEICHER), "{meldung}");
    let alle = dateien(out.path()).len();
    let zweiter = export_auf(1, welt.path(), out.path(), &args);
    let meldung = String::from_utf8_lossy(&gelungen(&zweiter).stdout).into_owned();
    let zeile = format!("Pixel:      {alle} Kacheln mit gleichen Pixeln nicht kodiert");
    assert!(meldung.contains(&zeile), "{zeile} fehlt in: {meldung}");
}

/// Bricht ein voller Lauf über einen bestehenden Baum ab, nimmt `--resume`
/// die Kacheln, die er liegen liess, als fertig, obwohl ihre Zeit alt ist:
/// Er rendert sie nicht noch einmal. Nur die jüngste Kachel des Baums zählt
/// als frisch und kommt wieder. Die Zeiten der Kacheln liegen je 10 min
/// auseinander, damit keine andere in ihre zwei Minuten fällt. Der erste
/// Lauf rendert auf einem Thread und endet hart, sobald er drei Kacheln
/// liegen liess. Am Ende steht derselbe Baum da wie vorher.
#[test]
fn resume_nimmt_liegen_gelassene_als_fertig() {
    let welt = tempdir();
    let chunks: Vec<(i32, i32)> = (0..4)
        .flat_map(|x| (0..4).map(move |z| (x * 3, z * 3)))
        .collect();
    common::write_world(welt.path(), &chunks, gelaende);
    let out = neuer_baum("2x1-se");
    let args = ["--scale", "8", "--native-levels", "0"];
    gelungen(&tiles(welt.path(), out.path(), &args));
    let soll = schnappschuss(out.path());
    let basis = kacheln(out.path(), max_zoom(out.path()));
    let damals = SystemTime::now() - Duration::from_secs(3600);
    for (i, pfad) in basis.values().enumerate() {
        setze_zeit(pfad, damals - Duration::from_secs(600 * i as u64));
    }
    let zeiten: BTreeMap<&PathBuf, SystemTime> =
        basis.values().map(|pfad| (pfad, zeit_von(pfad))).collect();

    let protokoll = out.path().join("stand-neu-liegen.bin");
    let mut erstes = Command::new(env!("CARGO_BIN_EXE_heroic-map-renderer"))
        .arg("--world")
        .arg(welt.path())
        .arg("--assets")
        .arg(assets())
        .arg("--tiles")
        .arg(out.wurzel())
        .args(args)
        .env("RAYON_NUM_THREADS", "1")
        .stdout(Stdio::null())
        .spawn()
        .expect("heroic-map-renderer starten");
    let laenge = |pfad: &Path| std::fs::metadata(pfad).map_or(0, |m| m.len());
    loop {
        let geendet = erstes.try_wait().unwrap().is_some();
        if laenge(&protokoll) >= 3 * 12 {
            break;
        }
        assert!(
            !geendet,
            "der Lauf endete, bevor er drei Kacheln liegen liess"
        );
        std::thread::sleep(Duration::from_millis(1));
    }
    erstes.kill().unwrap();
    erstes.wait().unwrap();
    let liegen = (laenge(&protokoll) / 12) as usize;
    assert!(
        liegen < basis.len(),
        "der Lauf liess alle liegen, bevor er endete"
    );
    for (pfad, zeit) in &zeiten {
        assert_eq!(
            zeit_von(pfad),
            *zeit,
            "{} vom Abbruch neu geschrieben",
            pfad.display()
        );
    }

    let fortsetzen = [&args[..], &["--resume"]].concat();
    let ausgabe = tiles(welt.path(), out.path(), &fortsetzen);
    let meldung = String::from_utf8_lossy(&gelungen(&ausgabe).stdout).into_owned();
    let uebersprungen: usize = meldung
        .lines()
        .find_map(|zeile| {
            zeile
                .trim()
                .strip_suffix(" vorhandene Kacheln übersprungen (--resume)")
        })
        .and_then(|zahl| zahl.parse().ok())
        .unwrap_or_else(|| panic!("keine Zahl übersprungener Kacheln in: {meldung}"));
    assert!(
        (liegen - 1..=liegen).contains(&uebersprungen),
        "{uebersprungen} übersprungen, {liegen} lagen"
    );
    assert_eq!(schnappschuss(out.path()), soll);
    assert!(!protokoll.exists(), "das Protokoll blieb nach dem Ende");
}

/// Ein Fortsetzen, das selbst abbricht, lässt keine zerrissene Kachel
/// zurück. Es entfernt die frischen Kacheln, bevor es rendert, und das
/// nächste findet sie als fehlend. Stünden sie noch da, wäre dessen jüngste
/// Kachel eine des abgebrochenen, und die zerrissene läge weit vor ihren
/// zwei Minuten. Das erste Fortsetzen läuft auf einem Thread, damit die
/// zerrissene als letzte drankommt, und endet hart nach seiner ersten
/// Kachel. Kommt der Test erst später zum Zug, hat es sie womöglich schon
/// neu gerendert; zerrissen ist sie dann auch nicht mehr.
#[test]
fn abgebrochenes_fortsetzen_laesst_nichts_zerrissen() {
    let welt = tempdir();
    let chunks: Vec<(i32, i32)> = (0..4).map(|x| (x, 0)).collect();
    common::write_world(welt.path(), &chunks, gelaende);
    let out = neuer_baum("2x1-se");
    let args = ["--scale", "32", "--native-levels", "0"];
    gelungen(&tiles(welt.path(), out.path(), &args));
    let soll = schnappschuss(out.path());

    // In der Reihenfolge, in der ein Lauf die Basis rendert.
    let mut basis: Vec<(TileId, PathBuf)> = kacheln(out.path(), max_zoom(out.path()))
        .into_iter()
        .collect();
    basis.sort_by_key(|(tile, _)| (tile.x >> 4, tile.y >> 4, tile.x, tile.y));
    assert!(
        basis.len() >= 12,
        "{} Basiskacheln sind zu wenige",
        basis.len()
    );
    let damals = SystemTime::now() - Duration::from_secs(3600);
    for (_, pfad) in &basis {
        setze_zeit(pfad, damals);
    }
    let zerrissen = basis.last().unwrap().1.clone();
    zerreisse(&zerrissen);
    let kaputt = std::fs::read(&zerrissen).unwrap();
    setze_zeit(&zerrissen, damals + Duration::from_secs(600));
    let fehlen: Vec<PathBuf> = basis[..basis.len() / 2]
        .iter()
        .map(|(_, pfad)| pfad.clone())
        .collect();
    for pfad in &fehlen {
        std::fs::remove_file(pfad).unwrap();
    }

    let fortsetzen = [&args[..], &["--resume"]].concat();
    let mut erstes = Command::new(env!("CARGO_BIN_EXE_heroic-map-renderer"))
        .arg("--world")
        .arg(welt.path())
        .arg("--assets")
        .arg(assets_ref())
        .arg("--tiles")
        .arg(out.wurzel())
        .args(&fortsetzen)
        .env("RAYON_NUM_THREADS", "1")
        .stdout(Stdio::null())
        .spawn()
        .expect("heroic-map-renderer starten");
    loop {
        // Erst fragen, ob es geendet hat, dann nach Kacheln sehen: endete es
        // dazwischen, hat der Test seine Kacheln trotzdem gesehen.
        let geendet = erstes.try_wait().unwrap().is_some();
        if fehlen.iter().any(|pfad| pfad.exists()) {
            break;
        }
        assert!(
            !geendet,
            "das erste Fortsetzen endete, bevor es eine Kachel schrieb"
        );
        std::thread::sleep(Duration::from_millis(1));
    }
    erstes.kill().unwrap();
    erstes.wait().unwrap();
    assert!(
        !std::fs::read(&zerrissen).is_ok_and(|jetzt| jetzt == kaputt),
        "die zerrissene Kachel steht noch da"
    );

    gelungen(&tiles(welt.path(), out.path(), &fortsetzen));
    assert_eq!(schnappschuss(out.path()), soll);
}

/// Unter Windows nennt der erste Export in ein Verzeichnis die Befehle für
/// eine Ausnahme im Echtzeitschutz, für genau diesen Ordner und absolut,
/// auch wenn `--tiles` ihn relativ angibt; der zweite schweigt, dort steht
/// schon `trees.json`. Für einen Ordner, in dem schon anderes liegt, gibt es
/// ihn nicht, und anderswo als unter Windows nie.
#[test]
fn hinweis_auf_den_echtzeitschutz_nur_beim_ersten_export() {
    let welt = tempdir();
    common::write_world(welt.path(), &[(0, 0)], gelaende);
    let eltern = tempdir();
    let lauf = |ordner: &str| {
        let ausgabe = Command::new(env!("CARGO_BIN_EXE_heroic-map-renderer"))
            .current_dir(eltern.path())
            .arg("--world")
            .arg(welt.path())
            .arg("--assets")
            .arg(assets())
            .args(["--tiles", ordner, "--scale", "8", "--native-levels", "0"])
            .output()
            .expect("heroic-map-renderer starten");
        String::from_utf8_lossy(&gelungen(&ausgabe).stdout).into_owned()
    };
    let (erster, zweiter) = (lauf("karte"), lauf("karte"));
    let ordner = eltern.path().join("karte");
    for befehl in ["Add-MpPreference", "Remove-MpPreference"] {
        let zeile = format!("{befehl} -ExclusionPath '{}'", ordner.display());
        assert_eq!(erster.contains(&zeile), cfg!(windows), "{zeile}: {erster}");
    }
    assert!(!zweiter.contains("-ExclusionPath"), "{zweiter}");

    std::fs::create_dir(eltern.path().join("voll")).unwrap();
    std::fs::write(eltern.path().join("voll").join("notizen.txt"), "x").unwrap();
    let voll = lauf("voll");
    assert!(!voll.contains("-ExclusionPath"), "{voll}");
}

/// Eine Ausnahme im Echtzeitschutz gibt es nur unter Windows; anderswo
/// bricht der Schalter ab, bevor ein Chunk gelesen ist.
#[cfg(not(windows))]
#[test]
fn defender_exclusion_nur_unter_windows() {
    let welt = tempdir();
    common::write_world(welt.path(), &[(0, 0)], gelaende);
    let out = neuer_baum("2x1-se");
    let ausgabe = tiles(welt.path(), out.path(), &["--defender-exclusion"]);
    assert!(!ausgabe.status.success());
    let fehler = String::from_utf8_lossy(&ausgabe.stderr);
    assert!(fehler.contains("nur unter Windows"), "{fehler}");
}

/// `map.json` muss beschreiben, was tatsächlich dasteht.
#[test]
fn map_json_beschreibt_die_kacheln() {
    let welt = tempdir();
    common::write_world(welt.path(), &[(0, 0), (2, 2)], gelaende);
    let out = neuer_baum("2x1-se");
    gelungen(&tiles(welt.path(), out.path(), &["--scale", "8"]));

    let text = std::fs::read_to_string(out.path().join("map.json")).unwrap();
    let info: serde_json::Value = serde_json::from_str(&text).unwrap();
    assert_eq!(info["tileSize"], 256);
    assert_eq!(info["minZoom"], 0);
    assert_eq!(info["scale"], 8);
    assert_eq!(info["tiles"], "{z}/{x}/{y}.webp");
    assert_eq!(info["camera"], "2:1");
    assert_eq!(info["direction"], "se");
    assert_eq!(
        info["projection"],
        serde_json::json!({"azimuth": "diagonal", "u": 4, "v": 2, "y": 4})
    );

    let basis = info["maxZoom"].as_u64().unwrap() as u32;
    assert!(
        !kacheln(out.path(), basis).is_empty(),
        "auf maxZoom liegt nichts"
    );
    assert!(
        kacheln(out.path(), basis + 1).is_empty(),
        "unter maxZoom liegt noch eine Stufe"
    );

    // bounds muss jede Basiskachel umschliessen.
    let grenzen: Vec<i32> = info["bounds"]
        .as_array()
        .unwrap()
        .iter()
        .map(|v| v.as_i64().unwrap() as i32)
        .collect();
    let tile = info["tileSize"].as_i64().unwrap() as i32;
    for kachel in kacheln(out.path(), basis).keys() {
        assert!(kachel.x * tile >= grenzen[0], "{kachel:?} links raus");
        assert!(kachel.y * tile >= grenzen[1], "{kachel:?} oben raus");
        assert!(
            (kachel.x + 1) * tile <= grenzen[2],
            "{kachel:?} rechts raus"
        );
        assert!((kachel.y + 1) * tile <= grenzen[3], "{kachel:?} unten raus");
    }
}

/// Ein Export schreibt je Region die Höhen und nennt sie in `map.json`,
/// samt Zellgrösse und dem Höhenbereich, den der Renderer zeichnet. Je 4×4
/// Spalten zählt der obere Median der obersten Blöcke, die nicht Luft sind,
/// Wasser und Truhen also mit; eine Zelle ohne Block und ein Chunk, den es
/// nicht gibt, sind leer.
#[test]
fn export_schreibt_hoehen() {
    let welt = tempdir();
    common::write_world(welt.path(), &[(0, 0)], |x, y, z| match (x, y, z) {
        (8, 0..=4, 8) => "minecraft:einfarbig",
        (8, 5..=9, 8) => "minecraft:water",
        (9, 7, 8) | (13, 7, 8) => "minecraft:chest",
        (0, 3..=6, 0) => "minecraft:water",
        _ => "minecraft:air",
    });
    let out = neuer_baum("2x1-se");
    gelungen(&tiles(welt.path(), out.path(), &["--scale", "16"]));

    let text = std::fs::read_to_string(out.path().join("map.json")).unwrap();
    let info: serde_json::Value = serde_json::from_str(&text).unwrap();
    assert_eq!(info["heights"], "../heights/{x}.{z}.bin");
    assert_eq!(info["heightsCell"], 4);
    assert_eq!(info["minY"], -64);
    assert_eq!(info["maxY"], 319);
    assert_eq!(hoehen(out.path()), ["../heights/0.0.bin"]);
    let hoehe = hoehen_von(out.path(), 0, 0);
    assert_eq!(hoehe.get(2, 2), 9, "Wasser 9 und Truhe 7, der obere Median");
    assert_eq!(hoehe.get(3, 2), 7, "nur eine Truhe");
    assert_eq!(hoehe.get(0, 0), 6, "nur Wasser");
    assert_eq!(hoehe.get(1, 1), EMPTY, "ohne Block");
    assert_eq!(hoehe.get(10, 10), EMPTY, "Chunk (2, 2) fehlt");

    // Der Boden ohne Laub daneben, je Block, nach einem Lauf über die ganze
    // Welt in map.json. Ohne gespeicherte Heightmap gilt die Oberfläche, je
    // Spalte der obere Median der 3 × 3 um sie.
    assert_eq!(info["ground"], "../ground/{x}.{z}.bin");
    assert_eq!(info["groundCell"], 1);
    let daten = std::fs::read(out.path().join("../ground/0.0.bin")).unwrap();
    let boden = Heights::decode(&daten, heights::GROUND_CELL).unwrap();
    assert_eq!(boden.get(8, 8), 9, "Wasser und Truhe, der obere Median");
    assert_eq!(boden.get(9, 8), 9, "die Truhe neben dem Wasser");
    assert_eq!(boden.get(13, 8), 7, "die Truhe allein");
    assert_eq!(boden.get(10, 8), EMPTY, "ohne Block");
    assert_eq!(boden.get(0, 0), 6);
}

/// Der Boden je Block geht durch den Median 3 × 3: Stämme von 1 × 1 und
/// 2 × 2 auf flachem Boden fallen weg, eine Stufe bleibt an ihrer Kante. Die
/// Welt hat keine gespeicherte Heightmap, der Boden ist also die Oberfläche
/// mit den Stämmen.
#[test]
fn boden_ohne_staemme() {
    let welt = tempdir();
    common::write_world(welt.path(), &[(0, 0)], |x, y, z| match (x, y, z) {
        (8, 5..=9, 8) | (3..=4, 5..=12, 3..=4) => "minecraft:einfarbig",
        (12..=15, 0..=8, _) | (_, 0..=4, _) => "minecraft:einfarbig",
        _ => "minecraft:air",
    });
    let out = neuer_baum("2x1-se");
    gelungen(&tiles(welt.path(), out.path(), &["--scale", "16"]));
    let daten = std::fs::read(out.path().join("../ground/0.0.bin")).unwrap();
    let boden = Heights::decode(&daten, heights::GROUND_CELL).unwrap();
    assert_eq!(boden.get(8, 8), 4, "Stamm 1 × 1");
    for (x, z) in [(3, 3), (4, 3), (3, 4), (4, 4)] {
        assert_eq!(boden.get(x, z), 4, "Stamm 2 × 2 bei ({x}, {z})");
    }
    for z in 0..16 {
        assert_eq!(boden.get(11, z), 4, "unter der Stufe bei z {z}");
        assert_eq!(boden.get(12, z), 8, "auf der Stufe bei z {z}");
    }
}

/// Den Boden nennt `map.json` erst, wenn ein Lauf ihn für jede Region
/// geschrieben hat: nach einem Ausschnitt in einem neuen Baum nicht, obwohl
/// die Datei schon liegt; nach `--heights` schon, und ein Ausschnitt danach
/// behält ihn.
#[test]
fn boden_erst_nach_einem_ganzen_lauf() {
    let welt = tempdir();
    common::write_world(welt.path(), &[(0, 0)], |x, y, z| match (x, y, z) {
        (8, 0..=4, 8) => "minecraft:einfarbig",
        _ => "minecraft:air",
    });
    let out = neuer_baum("2x1-se");
    let ausschnitt = ["--scale", "16", "--center", "8", "8", "--size", "64"];
    gelungen(&tiles(welt.path(), out.path(), &ausschnitt));
    let info = |p: &Path| -> serde_json::Value {
        serde_json::from_str(&std::fs::read_to_string(p.join("map.json")).unwrap()).unwrap()
    };
    assert_eq!(info(out.path())["heights"], "../heights/{x}.{z}.bin");
    assert!(
        info(out.path()).get("ground").is_none(),
        "nach einem Ausschnitt"
    );
    assert!(
        out.path().join("../ground/0.0.bin").is_file(),
        "die Datei liegt schon"
    );

    let ausgabe = Command::new(env!("CARGO_BIN_EXE_heroic-map-renderer"))
        .arg("--world")
        .arg(welt.path())
        .arg("--heights")
        .arg(out.path())
        .output()
        .unwrap();
    gelungen(&ausgabe);
    assert_eq!(
        info(out.path())["ground"],
        "../ground/{x}.{z}.bin",
        "nach --heights"
    );
    assert_eq!(info(out.path())["groundCell"], 1);
    gelungen(&tiles(welt.path(), out.path(), &ausschnitt));
    assert_eq!(
        info(out.path())["ground"],
        "../ground/{x}.{z}.bin",
        "ein Ausschnitt behält ihn"
    );
}

/// Der Export sagt, wie viele Chunks er übergeht, weil sie nicht fertig
/// erzeugt sind, und `--heights` ebenso. `--at` nennt ihren Status und dass
/// der Renderer sie nicht zeichnet, statt sie wie fehlende „nicht generiert“
/// zu nennen. `--scan` dekodiert beide, zählt den unfertigen und sammelt nur
/// die Blockstates des fertigen: Luft und `einfarbig`, nicht `mit_overlay`.
#[test]
fn unfertige_chunks_nennt_der_lauf() {
    let welt = tempdir();
    common::write_world_status(
        welt.path(),
        &[(0, 0), (1, 0)],
        0..=0,
        |x, y, _| match (x, y) {
            (_, 1..) => "minecraft:air",
            (..16, _) => "minecraft:einfarbig",
            _ => "minecraft:mit_overlay",
        },
        |cx, _| {
            if cx == 1 {
                "minecraft:carvers"
            } else {
                common::FULL
            }
        },
    );
    let out = neuer_baum("2x1-se");
    let export = tiles(welt.path(), out.path(), &["--scale", "16"]);
    let text = String::from_utf8_lossy(&gelungen(&export).stdout);
    assert!(
        text.contains("1 Chunks nicht fertig erzeugt, nicht gezeichnet"),
        "{text}"
    );
    let hoehen = cli(&[
        OsStr::new("--world"),
        welt.path().as_os_str(),
        OsStr::new("--heights"),
        out.path().as_os_str(),
    ]);
    let hoehen = String::from_utf8_lossy(&gelungen(&hoehen).stdout).into_owned();
    assert!(
        hoehen.contains("1 Chunks nicht fertig erzeugt, nicht gezeichnet"),
        "{hoehen}"
    );

    let at = |x: &str| {
        let mut args = vec![OsStr::new("--world"), welt.path().as_os_str()];
        args.extend(["--at", x, "0", "8"].map(OsStr::new));
        String::from_utf8_lossy(&gelungen(&cli(&args)).stdout).into_owned()
    };
    let unfertig = at("24");
    assert!(unfertig.contains("status=minecraft:carvers"), "{unfertig}");
    assert!(unfertig.contains("nicht fertig erzeugt"), "{unfertig}");
    let fertig = at("8");
    assert!(fertig.contains("status=minecraft:full"), "{fertig}");
    assert!(!fertig.contains("nicht fertig erzeugt"), "{fertig}");

    let scan = cli(&[
        OsStr::new("--world"),
        welt.path().as_os_str(),
        OsStr::new("--scan"),
    ]);
    let scan = String::from_utf8_lossy(&gelungen(&scan).stdout).into_owned();
    assert!(scan.contains("Scan:       2 Chunks"), "{scan}");
    assert!(scan.contains("davon 1 nicht fertig erzeugt"), "{scan}");
    assert!(scan.contains("2 verschiedene Blockstates"), "{scan}");
}

/// Ein Ausschnitt schreibt die Höhen der Chunks neu, die er liest: die im
/// schrägen Band seiner Kacheln, auch Chunk (4, 4), dessen Block weit unter
/// dem Ausschnitt landet. Chunk (20, 0) liegt ausserhalb des Bands und
/// behält seine. Zwischen den Läufen sind alle Blöcke höher gestiegen.
#[test]
fn ausschnitt_behaelt_die_hoehen_daneben() {
    let welt = |oben: i32| {
        let dir = tempdir();
        let chunks = [(0, 0), (4, 4), (20, 0)];
        common::write_world(dir.path(), &chunks, move |x, y, z| match (x, z) {
            (8, 8) if y == oben => "minecraft:einfarbig",
            (72, 72) | (328, 8) if y == oben => "minecraft:blauwuerfel",
            _ => "minecraft:air",
        });
        dir
    };
    let (alt, neu) = (welt(4), welt(9));
    let schalter = ["--scale", "16", "--native-levels", "0"];
    let baum = neuer_baum("2x1-se");
    gelungen(&tiles(alt.path(), baum.path(), &schalter));
    assert_eq!(hoehen_von(baum.path(), 0, 0).get(82, 2), 4);

    let ausschnitt = [&schalter[..], &["--center", "8", "8", "--size", "4"]].concat();
    gelungen(&tiles(neu.path(), baum.path(), &ausschnitt));
    let hoehe = hoehen_von(baum.path(), 0, 0);
    assert_eq!(hoehe.get(2, 2), 9, "im Ausschnitt neu");
    assert_eq!(hoehe.get(18, 18), 9, "im Band neu");
    assert_eq!(hoehe.get(82, 2), 4, "ausserhalb wie vorher");
}

/// `--heights` schreibt in einen Baum ohne Höhen, etwa aus einem älteren
/// Stand, dieselben Höhen und Felder wie ein Export, ohne eine Kachel
/// anzufassen und ohne Assets. Wie ein Export nur in einen Baum dieser
/// Welt, und nur in einen Baum. Auch in einen Baum einer anderen Kamera:
/// Scale und Kamera kommen aus seiner `map.json`.
#[test]
fn heights_traegt_hoehen_nach() {
    let welt = tempdir();
    common::write_world(welt.path(), &[(0, 0), (2, 2)], gelaende);
    common::write_wurzel(welt.path(), 4_815_162_342);
    let nachtragen = |welt: &Path, dir: &Path| {
        cli(&[
            OsStr::new("--world"),
            welt.as_os_str(),
            OsStr::new("--heights"),
            dir.as_os_str(),
        ])
    };
    let ohne_hoehen = |dir: &Path| {
        std::fs::remove_dir_all(dir.join(hoehen_ordner(dir))).unwrap();
        let karte = dir.join("map.json");
        let mut info: serde_json::Value =
            serde_json::from_str(&std::fs::read_to_string(&karte).unwrap()).unwrap();
        for feld in ["heights", "heightsCell", "minY", "maxY"] {
            info.as_object_mut().unwrap().remove(feld).expect(feld);
        }
        std::fs::write(&karte, serde_json::to_vec_pretty(&info).unwrap()).unwrap();
    };
    for kamera in ["top", "north-45"] {
        let anders = neuer_baum(&baum_name(&["--camera", kamera]));
        gelungen(&tiles(
            welt.path(),
            anders.path(),
            &["--scale", "16", "--camera", kamera],
        ));
        let soll = schnappschuss(anders.path());
        ohne_hoehen(anders.path());
        gelungen(&nachtragen(welt.path(), anders.path()));
        assert_eq!(schnappschuss(anders.path()), soll, "{kamera}");
    }

    let out = neuer_baum("2x1-se");
    gelungen(&tiles(welt.path(), out.path(), &["--scale", "16"]));
    let soll = schnappschuss(out.path());
    ohne_hoehen(out.path());
    gelungen(&nachtragen(welt.path(), out.path()));
    assert_eq!(schnappschuss(out.path()), soll);

    // Auch mit `.` im Ordner des Baums landen die Höhen unter der Wurzel.
    ohne_hoehen(out.path());
    let ausgabe = Command::new(env!("CARGO_BIN_EXE_heroic-map-renderer"))
        .current_dir(out.path())
        .arg("--world")
        .arg(welt.path())
        .args(["--heights", "."])
        .output()
        .expect("heroic-map-renderer starten");
    gelungen(&ausgabe);
    assert!(!out.path().join("heights").exists(), "Höhen im Baum");
    assert_eq!(schnappschuss(out.path()), soll, "mit .");

    // Ein Baum der alten Ablage, ohne Wurzel darüber, bekommt sie in sich
    // selbst.
    let alt = tempdir();
    let allein = alt.path().join("karte");
    for (rel, inhalt) in schnappschuss(out.path()) {
        if rel.starts_with("../") {
            continue;
        }
        let pfad = allein.join(rel);
        std::fs::create_dir_all(pfad.parent().unwrap()).unwrap();
        std::fs::write(pfad, inhalt).unwrap();
    }
    let karte = allein.join("map.json");
    let mut info: serde_json::Value =
        serde_json::from_str(&std::fs::read_to_string(&karte).unwrap()).unwrap();
    for feld in ["heights", "heightsCell", "minY", "maxY"] {
        info.as_object_mut().unwrap().remove(feld).expect(feld);
    }
    std::fs::write(&karte, serde_json::to_vec_pretty(&info).unwrap()).unwrap();
    gelungen(&nachtragen(welt.path(), &allein));
    let info: serde_json::Value =
        serde_json::from_str(&std::fs::read_to_string(&karte).unwrap()).unwrap();
    assert_eq!(info["heights"], "heights/{x}.{z}.bin");
    assert!(allein.join("heights/0.0.bin").is_file(), "Höhen fehlen");
    assert!(!alt.path().join("heights").exists(), "Höhen neben dem Baum");

    let fremd = tempdir();
    common::write_world(fremd.path(), &[(0, 0)], gelaende);
    common::write_wurzel(fremd.path(), 2_718_281_828);
    let ausgabe = nachtragen(fremd.path(), out.path());
    assert!(!ausgabe.status.success(), "die fremde Welt lief durch");
    let meldung = String::from_utf8_lossy(&ausgabe.stderr);
    assert!(meldung.contains("anderen Welt"), "Meldung: {meldung}");
    assert_eq!(schnappschuss(out.path()), soll);

    let leer = tempdir();
    let ausgabe = nachtragen(welt.path(), leer.path());
    assert!(!ausgabe.status.success(), "ohne Baum lief es durch");
    let meldung = String::from_utf8_lossy(&ausgabe.stderr);
    assert!(meldung.contains("nur einen Baum"), "Meldung: {meldung}");
    assert!(schnappschuss(leer.path()).is_empty(), "etwas geschrieben");
}

/// `--heights` braucht die Welt und schreibt nicht neben einem Export in
/// dasselbe Verzeichnis.
#[test]
fn heights_braucht_die_welt() {
    let out = neuer_baum("2x1-se");
    let ausgabe = cli(&[OsStr::new("--heights"), out.path().as_os_str()]);
    assert!(!ausgabe.status.success());
    let meldung = String::from_utf8_lossy(&ausgabe.stderr);
    assert!(meldung.contains("--heights braucht --world"), "{meldung}");

    let welt = tempdir();
    common::write_world(welt.path(), &[(0, 0)], gelaende);
    let pfad = out.path().to_string_lossy().into_owned();
    let ausgabe = export(welt.path(), out.path(), &["--heights", &pfad]);
    assert!(
        !ausgabe.status.success(),
        "--heights neben --tiles lief durch"
    );
    assert!(schnappschuss(out.path()).is_empty(), "etwas geschrieben");

    // Scale, Kamera und Richtung kommen aus map.json; wer sie nennt, irrt
    // sich.
    for schalter in [
        ["--camera", "4:3"],
        ["--scale", "16"],
        ["--direction", "se"],
    ] {
        let ausgabe = cli(&[
            OsStr::new("--world"),
            welt.path().as_os_str(),
            OsStr::new("--heights"),
            out.path().as_os_str(),
            OsStr::new(schalter[0]),
            OsStr::new(schalter[1]),
        ]);
        assert!(!ausgabe.status.success(), "{schalter:?} lief durch");
        let meldung = String::from_utf8_lossy(&ausgabe.stderr);
        assert!(
            meldung.contains("cannot be used with"),
            "{schalter:?}: {meldung}"
        );
    }
}

/// Ein Paar aus Kamera und scale ohne ganze Pixel bricht ab, bevor der Lauf
/// die Welt liest oder etwas schreibt, und nennt die Nachbarn.
#[test]
fn kamera_ohne_ganze_pixel_bricht_vor_der_welt_ab() {
    let leer = tempdir();
    let welt = leer.path().join("fehlt");
    let out = leer.path().join("out");
    let ausgabe = cli(&[
        OsStr::new("--world"),
        welt.as_os_str(),
        OsStr::new("--tiles"),
        out.as_os_str(),
        OsStr::new("--camera"),
        OsStr::new("5:3"),
    ]);
    assert!(!ausgabe.status.success());
    let meldung = String::from_utf8_lossy(&ausgabe.stderr);
    assert!(
        meldung.contains("5:3 geht bei scale 32 nicht (a = 9,6). Nächste gültige: 16:9 (a = 9)"),
        "{meldung}"
    );
    assert!(!out.exists(), "out angelegt");
}

/// Die Höhen einer Region, deren Datei fehlt, entfernt nur --prune, wie die
/// Kacheln ohne Chunk, angesagt vor der ersten Kachel und entfernt am Ende
/// des Laufs, und nur, wenn der Lauf die Region läse. Die übrigen Höhen
/// gleichen danach denen eines frischen Exports.
#[test]
fn prune_entfernt_die_hoehen_ohne_regionsdatei() {
    let block = |x, y, z| match (x, y, z) {
        (8, 4, 8) => "minecraft:einfarbig",
        (-8, 4, 8) => "minecraft:blauwuerfel",
        _ => "minecraft:air",
    };
    let alt = tempdir();
    common::write_world(alt.path(), &[(0, 0)], block);
    common::write_world(alt.path(), &[(-1, 0)], block);
    let neu = tempdir();
    common::write_world(neu.path(), &[(0, 0)], block);
    let voll = neuer_baum("2x1-se");
    gelungen(&tiles(neu.path(), voll.path(), &["--scale", "16"]));

    let baum = neuer_baum("2x1-se");
    let beide = ["../heights/-1.0.bin", "../heights/0.0.bin"];
    gelungen(&tiles(alt.path(), baum.path(), &["--scale", "16"]));
    assert_eq!(hoehen(baum.path()), beide);
    assert_eq!(hoehen_von(baum.path(), -1, 0).get(126, 2), 4);
    gelungen(&tiles(neu.path(), baum.path(), &["--scale", "16"]));
    assert_eq!(hoehen(baum.path()), beide, "ohne --prune entfernt");
    // Ein Ausschnitt weit rechts läse nichts aus der Region links und lässt
    // ihre Höhen stehen, auch mit --prune.
    let rechts = [
        "--scale", "16", "--center", "300", "8", "--size", "4", "--prune",
    ];
    let ausgabe = tiles(neu.path(), baum.path(), &rechts);
    let text = String::from_utf8_lossy(&gelungen(&ausgabe).stdout).into_owned();
    assert!(!text.contains("Höhen ohne Regionsdatei"), "{text}");
    assert_eq!(hoehen(baum.path()), beide, "vom Ausschnitt entfernt");

    let ausgabe = tiles(neu.path(), baum.path(), &["--scale", "16", "--prune"]);
    let text = String::from_utf8_lossy(&gelungen(&ausgabe).stdout).into_owned();
    let ansage = text
        .find("Aufräumen:  Höhen ohne Regionsdatei: 1; sie verschwinden am Ende des Laufs")
        .unwrap_or_else(|| panic!("keine Ansage: {text}"));
    assert!(ansage < text.find("Kacheln:").unwrap(), "{text}");
    assert!(
        text.contains("Aufräumen:  Höhen ohne Regionsdatei entfernt: 1"),
        "{text}"
    );
    assert_eq!(hoehen(baum.path()), ["../heights/0.0.bin"]);
    assert_eq!(hoehen_von(baum.path(), 0, 0), hoehen_von(voll.path(), 0, 0));
}

/// Die Zoomnummer hängt an der Welt, nicht am Massstab des Laufs — aber
/// die Zahl der Stufen sehr wohl.
#[test]
fn zoomstufen_haengen_am_massstab() {
    let welt = tempdir();
    common::write_world(welt.path(), &[(0, 0), (2, 2)], gelaende);

    let fein = neuer_baum("2x1-se");
    let grob = neuer_baum("2x1-se");
    gelungen(&tiles(welt.path(), fein.path(), &["--scale", "16"]));
    gelungen(&tiles(welt.path(), grob.path(), &["--scale", "4"]));

    assert!(
        max_zoom(fein.path()) > max_zoom(grob.path()),
        "feiner Massstab braucht mehr Stufen: {} gegen {}",
        max_zoom(fein.path()),
        max_zoom(grob.path())
    );
}

/// Ein Ausschnitt, in einen fertigen Kachelbaum nachgerendert, darf an
/// einer unveränderten Welt nichts ändern.
///
/// Die nativen Stufen rendern ihre Elternkacheln ganz aus der Welt, der
/// Export rundet den Ausschnitt deshalb auf ihr Raster auf. Der Stein in
/// Chunk (10, 4) liegt ausserhalb des angefragten Ausschnitts, aber in
/// derselben Elternkachel zwei Stufen darüber: rundete der Export nicht
/// auf, fehlte er in deren Sprite-Tabelle und würde dort zu Luft.
///
/// Chunk (20, 0) liegt auch ausserhalb der gerundeten Fläche. Weiter oben
/// in der Pyramide teilen sich seine Kacheln Eltern mit denen des
/// Ausschnitts: wer beim Neubauen nur die Kacheln dieses Laufs nimmt,
/// schreibt sie mit durchsichtigen Lücken zu, und `map.json` schrumpft auf
/// den Ausschnitt. Und der Lauf darf seine Kacheln nicht für verwaist
/// halten, nur weil der Vorlauf ihn nicht sieht, auch nicht mit --prune.
/// Mit nativen Stufen und ohne, dann mit einem Ausschnitt, der nicht
/// aufgerundet wird.
#[test]
fn nachrendern_in_einen_bestehenden_baum_aendert_nichts() {
    let welt = tempdir();
    common::write_world(
        welt.path(),
        &[(2, 0), (4, 0), (10, 4), (20, 0)],
        |x, y, z| match (x, y, z) {
            (44, 4, 8) => "minecraft:einfarbig",
            (76, 4, 8) => "minecraft:blauwuerfel",
            (165, 4, 65) => "minecraft:stone",
            (328, 4, 8) => "minecraft:einfarbig",
            _ => "minecraft:air",
        },
    );

    for native in ["9", "0"] {
        let schalter = ["--scale", "16", "--native-levels", native];
        let out = neuer_baum("2x1-se");
        gelungen(&tiles(welt.path(), out.path(), &schalter));
        let vorher = schnappschuss(out.path());
        assert!(
            vorher.len() > 3,
            "zu wenig zum Vergleichen: {:?}",
            vorher.keys().collect::<Vec<_>>()
        );

        // Dieselbe Welt, nur ein Ausschnitt um den ersten Block, in dasselbe
        // Verzeichnis.
        let ausschnitt = [
            &schalter[..],
            &["--center", "44", "8", "--size", "4", "--prune"],
        ]
        .concat();
        gelungen(&tiles(welt.path(), out.path(), &ausschnitt));

        let nachher = schnappschuss(out.path());
        assert_eq!(
            nachher.keys().collect::<Vec<_>>(),
            vorher.keys().collect::<Vec<_>>(),
            "--native-levels {native}: der Baum hat andere Dateien als vorher"
        );
        for (rel, alt) in &vorher {
            assert_eq!(
                &nachher[rel], alt,
                "--native-levels {native}: {rel} hat sich verändert"
            );
        }
    }
}

/// Ein Ausschnitt mit nativen Stufen braucht die Blöcke seiner ganzen
/// Elternfläche. Fehlt dort ein Asset, bricht der Lauf ab, bevor er eine
/// Kachel schreibt — nicht erst nach der Basis, mit alten gröberen Stufen
/// und in einem frischen Verzeichnis ohne Karte.
#[test]
fn unbekannter_block_in_der_elternflaeche_bricht_vor_dem_schreiben_ab() {
    let welt = tempdir();
    common::write_world(welt.path(), &[(0, 0), (6, 6)], |x, y, z| match (x, y, z) {
        (8, 4, 8) => "minecraft:einfarbig",
        (100, 4, 100) => "minecraft:gibt_es_nicht",
        _ => "minecraft:air",
    });
    let out = neuer_baum("2x1-se");
    let ausgabe = tiles(
        welt.path(),
        out.path(),
        &["--scale", "16", "--center", "8", "8", "--size", "4"],
    );
    assert!(
        !ausgabe.status.success(),
        "der Block liegt in der Elternfläche und fehlt"
    );
    let meldung = String::from_utf8_lossy(&ausgabe.stderr);
    assert!(meldung.contains("gibt_es_nicht"), "Meldung: {meldung}");
    assert_eq!(
        dateien(out.path()),
        Vec::<String>::new(),
        "vor dem Fehler geschrieben"
    );
}

/// Nachgerendert wird ein Ausschnitt einer veränderten Welt. Die nativen
/// Stufen zeigen ganze Elternkacheln; damit alle Stufen denselben Stand
/// zeigen, reicht auch die Basis so weit. Danach gleicht der Baum einem
/// Vollexport der neuen Welt — sonst stünde ein Neubau neben dem
/// Ausschnitt nur auf den gröberen Stufen. Der neue Block liegt dafür
/// ausserhalb der Basiskachel des Ausschnitts, in seiner gerundeten
/// Fläche. Ohne native Stufen wird nicht gerundet; dann liegt er in der
/// Basiskachel, und auch jede gröbere Stufe muss ihn zeigen.
#[test]
fn nachrendern_zeigt_auf_allen_stufen_denselben_stand() {
    let alt = tempdir();
    common::write_world(alt.path(), &[(2, 0), (4, 0)], |x, y, z| match (x, y, z) {
        (44, 4, 8) => "minecraft:einfarbig",
        _ => "minecraft:air",
    });
    for (native, block) in [("9", (76, 4, 8)), ("0", (46, 4, 8))] {
        let neu = tempdir();
        common::write_world(neu.path(), &[(2, 0), (4, 0)], move |x, y, z| {
            match (x, y, z) {
                (44, 4, 8) => "minecraft:einfarbig",
                ort if ort == block => "minecraft:blauwuerfel",
                _ => "minecraft:air",
            }
        });

        let schalter = ["--scale", "16", "--native-levels", native];
        let baum = neuer_baum("2x1-se");
        gelungen(&tiles(alt.path(), baum.path(), &schalter));
        let ausschnitt = [&schalter[..], &["--center", "44", "8", "--size", "4"]].concat();
        gelungen(&tiles(neu.path(), baum.path(), &ausschnitt));
        let voll = neuer_baum("2x1-se");
        gelungen(&tiles(neu.path(), voll.path(), &schalter));

        let nachher = schnappschuss(baum.path());
        let soll = schnappschuss(voll.path());
        assert_eq!(
            nachher.keys().collect::<Vec<_>>(),
            soll.keys().collect::<Vec<_>>(),
            "--native-levels {native}"
        );
        for (rel, inhalt) in &soll {
            assert_eq!(
                &nachher[rel], inhalt,
                "--native-levels {native}: {rel} zeigt einen anderen Stand"
            );
        }
    }
}

/// Wächst die Welt über eine Zweierpotenz an Kacheln hinaus, behält ein
/// bestehender Baum seine Nummerierung, und der nächste Lauf rendert weiter
/// hinein, statt abzubrechen. Zoom 0 zeigt dann mehr als eine Kachel.
#[test]
fn gewachsene_welt_behaelt_die_nummerierung() {
    let welt = tempdir();
    common::write_world(welt.path(), &[(0, 0)], |x, y, z| {
        if (x, y, z) == (8, 4, 8) {
            "minecraft:einfarbig"
        } else {
            "minecraft:air"
        }
    });
    let baum = neuer_baum("2x1-se");
    gelungen(&tiles(welt.path(), baum.path(), &["--scale", "16"]));
    let vorher = max_zoom(baum.path());

    // Eine neue Region weit draussen.
    common::write_world(welt.path(), &[(160, 0)], |x, y, z| {
        if (x, y, z) == (2568, 4, 8) {
            "minecraft:blauwuerfel"
        } else {
            "minecraft:air"
        }
    });
    let frisch = neuer_baum("2x1-se");
    gelungen(&tiles(welt.path(), frisch.path(), &["--scale", "16"]));
    let neu = max_zoom(frisch.path());
    assert!(neu > vorher, "die Welt ist nicht gewachsen: {neu}");

    gelungen(&tiles(welt.path(), baum.path(), &["--scale", "16"]));
    assert_eq!(max_zoom(baum.path()), vorher, "Nummerierung verloren");
    // Die Basis ist dieselbe wie im frischen Baum, nur unter ihrer alten
    // Nummer.
    let basis = kacheln(baum.path(), vorher);
    let soll = kacheln(frisch.path(), neu);
    assert_eq!(
        basis.keys().collect::<Vec<_>>(),
        soll.keys().collect::<Vec<_>>()
    );
    for (tile, pfad) in &soll {
        assert_eq!(
            std::fs::read(&basis[tile]).unwrap(),
            std::fs::read(pfad).unwrap(),
            "{tile:?}"
        );
    }
    assert!(!kacheln(baum.path(), 0).is_empty(), "Zoom 0 fehlt");
}

/// Kacheln, Höhen, `map.json`, der Stand, das Manifest und die Hashes der
/// Pixel werden getauscht, nicht überschrieben: wer eine Datei gerade
/// liest, liest sie zu Ende, wie sie war, und ein Abbruch mitten im
/// Schreiben hinterlässt die alte. Der Test hält die Basis, die Höhen,
/// `map.json`, den Stand, das Manifest und die Hashes der Basis offen,
/// während ein zweiter Lauf eine veränderte, grössere Welt schreibt. Daneben bleibt keine eigene Datei übrig, auch kein
/// angefangener Stand und keine Marke des Manifests.
#[test]
fn schreiben_tauscht_die_datei() {
    let alt = tempdir();
    common::write_world(alt.path(), &[(0, 0), (2, 2)], gelaende);
    let neu = tempdir();
    common::write_world(
        neu.path(),
        &[(0, 0), (2, 2), (6, 0)],
        |x, y, z| match gelaende(x, y, z) {
            "minecraft:blauwuerfel" => "minecraft:einfarbig",
            block => block,
        },
    );
    let baum = neuer_baum("2x1-se");
    gelungen(&tiles(
        alt.path(),
        baum.path(),
        &["--scale", "16", "--manifest"],
    ));
    let karte = baum.path().join("map.json");
    let region = baum.wurzel().join(heights::path_of(0, 0));
    let boden = baum.wurzel().join(heights::ground_path_of(0, 0));
    let liste = baum.wurzel().join("trees.json");
    // Der Kopf bleibt gleich, eine Region bleibt die einzige.
    let stand = baum.path().join("stand").join("0.0.bin");
    let manifest = baum.path().join("manifest");
    let bloecke: Vec<PathBuf> = std::fs::read_dir(
        baum.path()
            .join("pixel")
            .join(max_zoom(baum.path()).to_string()),
    )
    .unwrap()
    .flatten()
    .map(|eintrag| eintrag.path())
    .collect();
    assert!(!bloecke.is_empty(), "keine Hashes der Pixel");
    let offen: Vec<(PathBuf, Vec<u8>, std::fs::File)> = kacheln(baum.path(), max_zoom(baum.path()))
        .into_values()
        .chain([
            karte.clone(),
            region.clone(),
            boden.clone(),
            liste,
            stand.clone(),
            manifest.clone(),
        ])
        .chain(bloecke.iter().cloned())
        .map(|pfad| {
            let vorher = std::fs::read(&pfad).unwrap();
            let datei = std::fs::File::open(&pfad).unwrap();
            (pfad, vorher, datei)
        })
        .collect();

    gelungen(&tiles(
        neu.path(),
        baum.path(),
        &["--scale", "16", "--manifest"],
    ));
    let mut geaendert = Vec::new();
    for (pfad, vorher, mut datei) in offen {
        let mut gelesen = Vec::new();
        datei.read_to_end(&mut gelesen).unwrap();
        assert!(gelesen == vorher, "{} überschrieben", pfad.display());
        if std::fs::read(&pfad).unwrap() != vorher {
            geaendert.push(pfad);
        }
    }
    assert!(
        geaendert.contains(&karte)
            && geaendert.contains(&region)
            && geaendert.contains(&boden)
            && geaendert.contains(&stand)
            && geaendert.contains(&manifest)
            && bloecke.iter().any(|block| geaendert.contains(block))
            && geaendert.len() > 5,
        "map.json, die Höhen, der Boden, der Stand, das Manifest, die Hashes und eine Kachel hätten sich ändern müssen: {geaendert:?}"
    );

    let mut reste = Vec::new();
    let mut stapel = vec![baum.wurzel().to_path_buf()];
    while let Some(ordner) = stapel.pop() {
        for eintrag in std::fs::read_dir(&ordner).unwrap().flatten() {
            let name = eintrag.file_name().to_string_lossy().into_owned();
            let hoehen = (ordner.ends_with("heights") || ordner.ends_with("ground"))
                && name.ends_with(".bin");
            let liste = ordner == baum.wurzel() && name == "trees.json";
            let stand = ordner == baum.path() && (name == "stand.bin" || name == "manifest")
                || ordner == baum.path().join("stand") && name.ends_with(".bin");
            let hashes = ordner.starts_with(baum.path().join("pixel")) && name.ends_with(".bin");
            if eintrag.path().is_dir() {
                stapel.push(eintrag.path());
            } else if !name.ends_with(".webp")
                && name != "map.json"
                && !hoehen
                && !liste
                && !stand
                && !hashes
            {
                reste.push(eintrag.path());
            }
        }
    }
    assert!(reste.is_empty(), "{reste:?}");
}

/// Bricht der erste Lauf beim Schreiben der Kacheln ab, steht trotzdem
/// schon im `map.json`, zu welchem scale der Baum gehört. Sonst mischte
/// der nächste Lauf mit anderem scale seine Kacheln unter die des
/// abgebrochenen.
#[test]
fn abgebrochener_lauf_hinterlaesst_map_json() {
    let welt = tempdir();
    common::write_world(welt.path(), &[(0, 0), (2, 2)], gelaende);
    let probe = neuer_baum("2x1-se");
    gelungen(&tiles(welt.path(), probe.path(), &["--scale", "16"]));
    // Wo die letzte Kachel hin soll, steht ein Verzeichnis: sie zu
    // schreiben scheitert.
    let out = neuer_baum("2x1-se");
    let kachel = dateien(probe.path()).pop().expect("eine Kachel");
    std::fs::create_dir_all(out.path().join(&kachel)).unwrap();
    assert!(
        !tiles(welt.path(), out.path(), &["--scale", "16"])
            .status
            .success(),
        "{kachel} hätte sich nicht schreiben lassen dürfen"
    );
    // Wählen lässt sich der Baum schon nach dem abgebrochenen ersten Lauf.
    let liste = std::fs::read_to_string(out.wurzel().join("trees.json")).unwrap();
    assert!(liste.contains("\"2x1-se\""), "{liste}");
    let ausgabe = tiles(welt.path(), out.path(), &[]);
    assert!(!ausgabe.status.success());
    let meldung = String::from_utf8_lossy(&ausgabe.stderr);
    assert!(meldung.contains("scale 16"), "Meldung: {meldung}");
}

/// Scheitert ein Lauf vor der ersten Kachel, etwa an einem fehlenden
/// Asset, legt er für das Verzeichnis nichts fest: der nächste darf einen
/// anderen scale nehmen.
#[test]
fn gescheiterter_lauf_legt_nichts_fest() {
    let kaputt = tempdir();
    common::write_world(kaputt.path(), &[(0, 0)], |x, y, z| {
        if (x, y, z) == (8, 4, 8) {
            "minecraft:gibt_es_nicht"
        } else {
            "minecraft:air"
        }
    });
    let out = neuer_baum("2x1-se");
    assert!(
        !tiles(kaputt.path(), out.path(), &["--scale", "16"])
            .status
            .success(),
        "der erste Lauf hätte am fehlenden Asset scheitern müssen"
    );
    assert!(!out.path().join("map.json").exists(), "map.json festgelegt");

    let welt = tempdir();
    common::write_world(welt.path(), &[(0, 0)], gelaende);
    gelungen(&tiles(welt.path(), out.path(), &["--scale", "8"]));
    let text = std::fs::read_to_string(out.path().join("map.json")).unwrap();
    assert!(text.contains(r#""scale": 8"#), "{text}");
}

/// Ein Baum gehört zu einer Welt. Eine andere mit demselben scale renderte
/// sonst still hinein: ihre Basis landete auf der Stufe der ersten, und wo
/// sie keine Chunks hat, blieben deren Kacheln stehen.
#[test]
fn fremde_welt_wird_abgelehnt() {
    let erste = tempdir();
    common::write_world(erste.path(), &[(0, 0), (2, 2)], gelaende);
    common::write_wurzel(erste.path(), 4_815_162_342);
    let zweite = tempdir();
    common::write_world(zweite.path(), &[(0, 0)], gelaende);
    common::write_wurzel(zweite.path(), 2_718_281_828);

    let out = neuer_baum("2x1-se");
    gelungen(&tiles(erste.path(), out.path(), &["--scale", "16"]));
    // `map.json` liegt öffentlich neben den Kacheln: den Seed selbst
    // verrät es nicht, nur seine Kennung.
    let karte = std::fs::read_to_string(out.path().join("map.json")).unwrap();
    let kennung = kennung_in(&karte);
    let seed = 4_815_162_342_i64;
    assert!(!karte.contains(&seed.to_string()), "{karte}");
    assert!(!karte.contains(&format!("{seed:x}")), "{karte}");
    let vorher = schnappschuss(out.path());
    let ausgabe = tiles(zweite.path(), out.path(), &["--scale", "16"]);
    assert!(!ausgabe.status.success(), "die fremde Welt lief durch");
    let meldung = String::from_utf8_lossy(&ausgabe.stderr);
    assert!(
        meldung.contains(&format!(
            "anderen Welt oder Dimension: Kennung dort {kennung}"
        )),
        "Meldung: {meldung}"
    );
    assert_eq!(
        schnappschuss(out.path()),
        vorher,
        "der Baum hat sich verändert"
    );

    // Dieselbe Welt darf weiter.
    gelungen(&tiles(erste.path(), out.path(), &["--scale", "16"]));
}

/// Ein Baum eines älteren Stands trägt kein Feld `world`. Er gehört ab dem
/// nächsten Lauf zu dessen Welt, und danach ist er geschützt wie jeder
/// andere. Sonst müsste jeder bestehende Baum neu entstehen. Ein Baum einer
/// Welt ohne Kennung trägt dagegen `"world": null` und nimmt keine Welt
/// mit Kennung auf; früher sah er aus wie einer von früher, und jede Welt
/// kam hinein.
#[test]
fn alter_baum_ohne_kennung_wird_uebernommen() {
    let welt = tempdir();
    common::write_world(welt.path(), &[(0, 0), (2, 2)], gelaende);
    let out = neuer_baum("2x1-se");
    // Ohne level.dat hat die Welt keine Kennung.
    gelungen(&tiles(welt.path(), out.path(), &["--scale", "16"]));
    let karte = std::fs::read_to_string(out.path().join("map.json")).unwrap();
    assert!(karte.contains("\"world\": null"), "{karte}");

    // Mit der Datenversion von 26.3: Ohne level.dat zeichnete der Baum wie
    // 26.3, siehe version_der_weichen_beleuchtung_gehoert_zum_baum.
    common::write_wurzel(welt.path(), 4_815_162_342);
    common::write_level_dat_mit(welt.path(), 5023);
    let ausgabe = tiles(welt.path(), out.path(), &["--scale", "16"]);
    assert!(
        !ausgabe.status.success(),
        "die Welt kam in einen fremden Baum"
    );
    let meldung = String::from_utf8_lossy(&ausgabe.stderr);
    assert!(meldung.contains("Welt ohne Kennung"), "{meldung}");

    // So sieht ein Baum eines älteren Stands aus. Eine Welt ohne Kennung
    // übernimmt ihn nicht, er bleibt für seine eigene.
    let mut alt: serde_json::Value = serde_json::from_str(&karte).unwrap();
    alt.as_object_mut().unwrap().remove("world");
    let alt = alt.to_string();
    std::fs::write(out.path().join("map.json"), &alt).unwrap();
    let ohne = tempdir();
    common::write_world(ohne.path(), &[(0, 0)], gelaende);
    let ausgabe = tiles(ohne.path(), out.path(), &["--scale", "16"]);
    assert!(
        !ausgabe.status.success(),
        "die Welt ohne Kennung kam hinein"
    );
    let meldung = String::from_utf8_lossy(&ausgabe.stderr);
    assert!(meldung.contains("älteren Stand"), "{meldung}");
    let karte = std::fs::read_to_string(out.path().join("map.json")).unwrap();
    assert_eq!(karte, alt, "map.json hat sich geändert");
    let ausgabe = tiles(welt.path(), out.path(), &["--scale", "16"]);
    let text = String::from_utf8_lossy(&gelungen(&ausgabe).stdout);
    assert!(text.contains("nannte keine Welt"), "{text}");
    let karte = std::fs::read_to_string(out.path().join("map.json")).unwrap();
    kennung_in(&karte);

    // Der nächste Lauf nimmt das Salz aus dem Baum und erkennt die Welt.
    gelungen(&tiles(welt.path(), out.path(), &["--scale", "16"]));
    let danach = std::fs::read_to_string(out.path().join("map.json")).unwrap();
    assert_eq!(danach, karte, "die Kennung hat sich geändert");

    let fremd = tempdir();
    common::write_world(fremd.path(), &[(0, 0)], gelaende);
    common::write_wurzel(fremd.path(), 2_718_281_828);
    assert!(
        !tiles(fremd.path(), out.path(), &["--scale", "16"])
            .status
            .success(),
        "nach dem Übernehmen ist der Baum geschützt"
    );
}

/// Ein Baum eines älteren Stands mit scale 6 lässt sich nicht fortsetzen:
/// `--scale 6` nimmt dieser Stand nicht mehr an. Die Meldung darf das
/// nicht raten.
#[test]
fn alter_scale_nennt_den_ausweg() {
    let welt = tempdir();
    common::write_world(welt.path(), &[(0, 0)], gelaende);
    common::write_wurzel(welt.path(), 4_815_162_342);
    let out = neuer_baum("2x1-se");
    std::fs::create_dir_all(out.path()).unwrap();
    std::fs::write(
        out.path().join("map.json"),
        r#"{"tileSize":256,"scale":6,"minZoom":0,"maxZoom":3,"tiles":"{z}/{x}/{y}.webp","bounds":[0,0,256,256]}"#,
    )
    .unwrap();
    let ausgabe = tiles(welt.path(), out.path(), &["--scale", "8"]);
    assert!(!ausgabe.status.success());
    let meldung = String::from_utf8_lossy(&ausgabe.stderr);
    assert!(meldung.contains("neue Wurzel"), "Meldung: {meldung}");
    assert!(!meldung.contains("--scale 6"), "Meldung: {meldung}");
    // Der Baum ohne Kennung wäre übernommen worden. Gemeldet wird das erst
    // vor der ersten Kachel, und die kommt nie.
    let text = String::from_utf8_lossy(&ausgabe.stdout);
    assert!(!text.contains("keine Welt"), "{text}");
}

/// Alle Dimensionen einer Welt tragen denselben Seed. Die Kennung nimmt die
/// Dimension dazu: der Nether kommt nicht in den Baum der Oberwelt und die
/// Oberwelt nicht in seinen. Die Oberwelt, einmal über die Wurzel und
/// einmal über ihr Dimensionsverzeichnis, ist dieselbe Welt. Einer Kopie
/// ohne level.dat rät die Meldung zur Wurzel statt zu einem neuen Baum, und
/// zum Hochziehen, falls es `DIM-1` einer Welt vor 26.1 ist; einer mit
/// level.dat, aber ohne Seed, nicht noch einmal zur Wurzel.
#[test]
fn dimensionen_haben_eigene_kennungen() {
    let welt = tempdir();
    let oberwelt = welt.path().join("dimensions/minecraft/overworld");
    let nether = welt.path().join("dimensions/minecraft/the_nether");
    common::write_world(&oberwelt, &[(0, 0)], gelaende);
    common::write_world(&nether, &[(0, 0)], gelaende);
    common::write_wurzel(welt.path(), 4_815_162_342);

    let baum = neuer_baum("2x1-se");
    gelungen(&tiles(&nether, baum.path(), &["--scale", "16"]));
    let karte = std::fs::read_to_string(baum.path().join("map.json")).unwrap();
    kennung_in(&karte);
    let ausgabe = tiles(welt.path(), baum.path(), &["--scale", "16"]);
    assert!(
        !ausgabe.status.success(),
        "die Oberwelt kam in den Netherbaum"
    );

    let baum = neuer_baum("2x1-se");
    gelungen(&tiles(welt.path(), baum.path(), &["--scale", "16"]));
    let ausgabe = tiles(&nether, baum.path(), &["--scale", "16"]);
    assert!(
        !ausgabe.status.success(),
        "der Nether kam in den Baum der Oberwelt"
    );
    gelungen(&tiles(&oberwelt, baum.path(), &["--scale", "16"]));

    let kopie = tempdir();
    common::write_world(kopie.path(), &[(0, 0)], gelaende);
    let meldung = || {
        let ausgabe = tiles(kopie.path(), baum.path(), &["--scale", "16"]);
        assert!(!ausgabe.status.success());
        String::from_utf8_lossy(&ausgabe.stderr).into_owned()
    };
    let ohne_wurzel = meldung();
    assert!(
        ohne_wurzel.contains("keine Weltwurzel mit level.dat"),
        "{ohne_wurzel}"
    );
    assert!(ohne_wurzel.contains("--forceUpgrade"), "{ohne_wurzel}");
    assert!(!ohne_wurzel.contains("neue Wurzel"), "{ohne_wurzel}");
    common::write_level_dat(kopie.path());
    let ohne_seed = meldung();
    assert!(ohne_seed.contains("nennt keinen Seed"), "{ohne_seed}");
    assert!(!ohne_seed.contains("Wurzel richten"), "{ohne_seed}");
}

/// Im Nether schattiert das Spiel die Oberseite mit 0,9 statt 1, die
/// Seiten wie in der Oberwelt: `cardinal_light` ist dort `nether`. Dazu
/// gibt es kein Himmelslicht, und die Lightmap liegt in seiner
/// Umgebungsfarbe. Dieselbe Szene im Nether ist deshalb überall dunkler:
/// an den Seiten im Verhältnis der Lightmap, oben bei 0,9 davon. Die
/// Ausgabe nennt die Dimension. Eine eigene Dimension findet ihren Typ in
/// einer Datenwurzel. Ohne Weltwurzel gilt die Oberwelt, mit einer Meldung.
#[test]
fn nether_schattiert_wie_im_spiel() {
    let welt = tempdir();
    let oberwelt = welt.path().join("dimensions/minecraft/overworld");
    let nether = welt.path().join("dimensions/minecraft/the_nether");
    let eigene = welt.path().join("dimensions/beispiel/tief");
    let ohne_wurzel = tempdir();
    let szene = |x, y, z| match (x, y, z) {
        (8, 0, 8) => "minecraft:einfarbig",
        _ => "minecraft:air",
    };
    for dir in [
        &oberwelt,
        &nether,
        &eigene,
        &ohne_wurzel.path().to_path_buf(),
    ] {
        common::write_world(dir, &[(0, 0)], szene);
    }
    common::write_wurzel(welt.path(), 1);
    // Eine Datenwurzel nur mit einer Dimension, ohne Biome.
    let daten = tempdir();
    std::fs::create_dir_all(daten.path().join("beispiel/dimension")).unwrap();
    std::fs::write(
        daten.path().join("beispiel/dimension/tief.json"),
        r#"{"type": "minecraft:the_nether"}"#,
    )
    .unwrap();
    let bild = |dir: &Path| {
        let png = tempdir();
        let pfad = png.path().join("bild.png");
        let ausgabe = gelungen(&cli(&[
            OsStr::new("--world"),
            dir.as_os_str(),
            OsStr::new("--assets"),
            assets_ref(),
            OsStr::new("--data"),
            daten.path().as_os_str(),
            OsStr::new("--render"),
            pfad.as_os_str(),
            OsStr::new("--center"),
            OsStr::new("8"),
            OsStr::new("8"),
            OsStr::new("--size"),
            OsStr::new("128"),
        ]))
        .stdout
        .clone();
        let bild = image::open(&pfad).unwrap().into_rgba8();
        (bild, String::from_utf8(ausgabe).unwrap())
    };
    let (hell, ausgabe) = bild(&oberwelt);
    assert!(
        ausgabe.contains("Dimension:  minecraft:overworld\n"),
        "{ausgabe}"
    );
    assert!(
        ausgabe.contains("0 Biome, 0 Bannermuster, 1 Dimensionen und Typen aus"),
        "{ausgabe}"
    );
    let (dunkel, ausgabe) = bild(&nether);
    assert!(
        ausgabe.contains("Dimension:  minecraft:the_nether\n"),
        "{ausgabe}"
    );
    let typ = DimensionType::des_spiels("minecraft:the_nether").unwrap();
    let seite = Lightmap::new(&typ).factors(Light::sky(0))[0] as f64 / 255.0;
    let (mut an_der_seite, mut oben) = (0, 0);
    for (h, d) in hell.pixels().zip(dunkel.pixels()) {
        assert_eq!(h[3], d[3], "dieselben Umrisse");
        assert!(
            (0..3).all(|c| d[c] < h[c] || h[c] == 0),
            "{h:?} im Nether nicht dunkler: {d:?}"
        );
        if h[3] == 255 && h[0] >= 60 {
            let verhaeltnis = d[0] as f64 / h[0] as f64;
            if (verhaeltnis - seite).abs() < 0.02 {
                an_der_seite += 1;
            } else if (verhaeltnis - 0.9 * seite).abs() < 0.02 {
                oben += 1;
            }
        }
    }
    assert!(
        an_der_seite > 0 && oben > 0,
        "{an_der_seite} an der Seite, {oben} oben"
    );
    let (tief, ausgabe) = bild(&eigene);
    assert!(ausgabe.contains("Dimension:  beispiel:tief\n"), "{ausgabe}");
    assert_eq!(tief.as_raw(), dunkel.as_raw(), "Typ aus der Datenwurzel");

    let (ohne, ausgabe) = bild(ohne_wurzel.path());
    assert!(ausgabe.contains("keine Weltwurzel"), "{ausgabe}");
    assert_eq!(
        ohne.as_raw(),
        hell.as_raw(),
        "ohne Weltwurzel wie die Oberwelt"
    );
}

/// Ohne Seed nennt die Ausgabe jeden Ort, an dem er gesucht wurde, von der
/// Datei der Dimension bis zu der der Paper-Oberwelt, und den Ausweg für
/// eine Welt vor 26.1. Ein neuer Baum entsteht trotzdem, mit
/// `"world": null`, und der Lauf sagt, warum.
#[test]
fn ohne_seed_nennt_jeden_ort() {
    let welt = tempdir();
    let nether = welt.path().join("dimensions/minecraft/the_nether");
    common::write_world(&nether, &[(0, 0)], gelaende);
    common::write_level_dat(welt.path());
    let baum = neuer_baum("2x1-se");
    let ausgabe = tiles(&nether, baum.path(), &["--scale", "16"]);
    let text = String::from_utf8_lossy(&gelungen(&ausgabe).stdout).into_owned();
    let orte = "weder in dimensions/minecraft/the_nether/data/minecraft/world_gen_settings.dat, \
                data/minecraft/world_gen_settings.dat \
                noch in dimensions/minecraft/overworld/data/minecraft/world_gen_settings.dat";
    assert!(text.contains(orte), "{text}");
    assert!(
        text.contains("mit Minecraft 26.2 oder 26.3 und --forceUpgrade"),
        "{text}"
    );
    assert!(text.contains("\"world\": null"), "{text}");
    let karte = std::fs::read_to_string(baum.path().join("map.json")).unwrap();
    assert!(karte.contains("\"world\": null"), "{karte}");
}

/// Ein relativer Pfad führt zur selben Welt wie der absolute, auch `.` in
/// einer Dimension: der Baum nimmt den zweiten Lauf auf. Ohne den Weg zur
/// Wurzel hätte `.` keinen Namen und die Welt keine Kennung.
#[test]
fn punkt_als_welt_hat_dieselbe_kennung() {
    let welt = tempdir();
    let nether = welt.path().join("dimensions/minecraft/the_nether");
    common::write_world(&nether, &[(0, 0)], gelaende);
    common::write_wurzel(welt.path(), 42);
    let baum = neuer_baum("2x1-se");
    gelungen(&tiles(&nether, baum.path(), &["--scale", "16"]));
    let karte = || std::fs::read_to_string(baum.path().join("map.json")).unwrap();
    let vorher = kennung_in(&karte());
    let ausgabe = Command::new(env!("CARGO_BIN_EXE_heroic-map-renderer"))
        .current_dir(&nether)
        .args(["--world", ".", "--assets"])
        .arg(assets())
        .arg("--tiles")
        .arg(baum.wurzel())
        .args(["--scale", "16"])
        .output()
        .expect("heroic-map-renderer starten");
    gelungen(&ausgabe);
    assert_eq!(kennung_in(&karte()), vorher);
}

/// Jeder neue Baum zieht sein eigenes Salz. Mit einem festen liesse sich
/// eine Tabelle über alle Seeds einmal rechnen und gegen jeden Baum
/// halten. Zweimal dasselbe Verzeichnis und zwei andere: ein Salz aus dem
/// Zielpfad wäre beim ersten Paar gleich. Eines mit 8 Bit bliebe unter 256;
/// dass vier zufällige mit 64 Bit alle unter 2^56 liegen, ist 2^-32.
#[test]
fn zwei_baeume_bekommen_verschiedene_salze() {
    let welt = tempdir();
    common::write_world(welt.path(), &[(0, 0)], gelaende);
    common::write_wurzel(welt.path(), 4_815_162_342);
    let salz = |wurzel: &Path| {
        let baum = wurzel.join("2x1-se");
        gelungen(&tiles(welt.path(), &baum, &["--scale", "16"]));
        let karte = std::fs::read_to_string(baum.join("map.json")).unwrap();
        std::fs::remove_dir_all(&baum).unwrap();
        let kennung = kennung_in(&karte);
        u64::from_str_radix(kennung.split('-').next().unwrap(), 16).unwrap()
    };
    let wurzel = tempdir();
    let salze = [
        salz(wurzel.path()),
        salz(wurzel.path()),
        salz(tempdir().path()),
        salz(tempdir().path()),
    ];
    for (i, a) in salze.iter().enumerate() {
        assert!(!salze[i + 1..].contains(a), "{salze:x?}");
    }
    assert!(salze.iter().any(|&s| s >= 1 << 56), "{salze:x?}");
}

/// Die Kennung aus `map.json`: Salz und Hash, je 16 Hexziffern.
fn kennung_in(karte: &str) -> String {
    let json: serde_json::Value = serde_json::from_str(karte).unwrap();
    let kennung = json["world"].as_str().expect("map.json nennt die Welt");
    let teile: Vec<&str> = kennung.split('-').collect();
    assert!(
        teile.len() == 2
            && teile
                .iter()
                .all(|t| t.len() == 16 && t.chars().all(|c| c.is_ascii_hexdigit())),
        "Kennung {kennung}"
    );
    kennung.to_string()
}

/// `--size 0` gäbe ein leeres Rechteck. Das rundet nicht auf das Raster
/// der nativen Stufen auf: der Vorlauf sähe nur den Mittelpunkt, und den
/// nativen Stufen fehlten die Blöcke ihrer Elternkacheln.
#[test]
fn size_null_wird_abgelehnt() {
    let welt = tempdir();
    common::write_world(welt.path(), &[(0, 0)], gelaende);
    let out = neuer_baum("2x1-se");
    let ausgabe = tiles(welt.path(), out.path(), &["--scale", "16", "--size", "0"]);
    assert!(!ausgabe.status.success(), "--size 0 lief durch");
    let meldung = String::from_utf8_lossy(&ausgabe.stderr);
    assert!(meldung.contains("--size"), "Meldung: {meldung}");
    assert!(schnappschuss(out.path()).is_empty(), "etwas geschrieben");
}

/// Eine geflutete Truhe hat ein Blockmodell ohne Elemente, ihr Bild aus
/// dem Blockentity und ihr Wasser. `--block` nennt beides und meldet sie
/// nicht als Block ohne Modell; einen Block, der gar nichts zeichnet, schon.
/// Ohne Eigenschaften steht das Bild der Truhe nicht fest, leer ist sie
/// trotzdem nicht.
#[test]
fn geflutete_truhe_zeigt_blockentity_und_wasser() {
    let block = |block: &str| {
        let ausgabe = cli(&[
            OsStr::new("--assets"),
            assets_ref(),
            OsStr::new("--block"),
            OsStr::new(block),
        ]);
        String::from_utf8_lossy(&gelungen(&ausgabe).stdout).into_owned()
    };
    let text = block("chest[facing=north,type=single,waterlogged=true]");
    assert!(text.contains("Blockentity: "), "{text}");
    assert!(text.contains("minecraft:entity/chest/normal"), "{text}");
    assert!(text.contains("Flüssigkeit: Water"), "{text}");
    assert!(!text.contains("kein Modell"), "{text}");
    assert!(!text.contains("je nach Zustand"), "{text}");
    let text = block("nur_partikel");
    assert!(text.contains("kein Modell"), "{text}");
    assert!(!text.contains("Blockentity: "), "{text}");
    let text = block("chest");
    assert!(text.contains("je nach Zustand"), "{text}");
    assert!(!text.contains("kein Modell"), "{text}");
}

/// Fehlt eine Textur, sagt es der Lauf gleich nach der Sprite-Tabelle, vor
/// der ersten Kachel, und nennt sie am Ende. Der einfachen Truhe fehlt ihre
/// Textur in den Fixtures.
#[test]
fn fehlende_texturen_gleich_nach_der_sprite_tabelle() {
    let welt = tempdir();
    common::write_world(welt.path(), &[(0, 0)], |x, y, z| match (x, y, z) {
        (8, 4, 8) => "minecraft:chest[facing=north,type=single,waterlogged=false]",
        (_, 3, _) => "minecraft:einfarbig",
        _ => "minecraft:air",
    });
    let out = neuer_baum("2x1-se");
    let text = String::from_utf8_lossy(&gelungen(&export(welt.path(), out.path(), &[])).stdout)
        .into_owned();
    let warnung = text.find("Texturen fehlen").expect(&text);
    assert!(warnung < text.find("Kacheln:").expect(&text), "{text}");
    assert!(
        text[warnung..].contains("minecraft:entity/chest/normal"),
        "{text}"
    );

    let bild = out.path().join("ausschnitt.png");
    let ausgabe = cli(&[
        OsStr::new("--world"),
        welt.path().as_os_str(),
        OsStr::new("--assets"),
        assets_ref(),
        OsStr::new("--render"),
        bild.as_os_str(),
        OsStr::new("--size"),
        OsStr::new("64"),
    ]);
    let text = String::from_utf8_lossy(&gelungen(&ausgabe).stdout).into_owned();
    let warnung = text.find("Texturen fehlen").expect(&text);
    assert!(warnung < text.find("Render:").expect(&text), "{text}");
}

/// `--scan` nennt dieselben Blöcke ohne Modell wie `--block`: den, der
/// nichts zeichnet, ja, die geflutete Truhe und Wasser nicht.
#[test]
fn scan_nennt_nur_bloecke_ohne_bild() {
    let welt = tempdir();
    common::write_world(welt.path(), &[(0, 0)], |x, y, z| match (x, y, z) {
        (8, 4, 8) => "minecraft:chest[facing=north,type=single,waterlogged=true]",
        (9, 4, 8) => "minecraft:water",
        (10, 4, 8) => "minecraft:einfarbig",
        (11, 4, 8) => "minecraft:nur_partikel",
        _ => "minecraft:air",
    });
    let ausgabe = cli(&[
        OsStr::new("--world"),
        welt.path().as_os_str(),
        OsStr::new("--assets"),
        assets_ref(),
        OsStr::new("--scan"),
    ]);
    let text = String::from_utf8_lossy(&gelungen(&ausgabe).stdout).into_owned();
    let (_, liste) = text.split_once("Blöcke ohne Modell:").expect(&text);
    let namen: Vec<&str> = liste
        .lines()
        .skip(1)
        .map(str::trim)
        .take_while(|zeile| zeile.starts_with("minecraft:"))
        .collect();
    assert_eq!(namen, ["minecraft:nur_partikel"], "{text}");
}

/// `--scan` zählt Banner mit Mustern und Krüge mit Scherben, und wie viele
/// davon samt Block verschieden sind, so viele Familien baut eine
/// Sprite-Tabelle höchstens dazu: zwei gleiche Banner zählen einmal,
/// derselbe Krug trocken und geflutet zweimal.
#[test]
fn scan_zaehlt_blockentities_mit_daten() {
    use fastnbt::Value;
    let lage = Value::Compound(std::collections::HashMap::from([
        (
            "pattern".to_string(),
            Value::String("minecraft:stripe_top".to_string()),
        ),
        ("color".to_string(), Value::String("red".to_string())),
    ]));
    let scherben = Value::List(vec![Value::String(
        "minecraft:angler_pottery_sherd".to_string(),
    )]);
    let welt = tempdir();
    common::write_world_entities(
        welt.path(),
        &[(0, 0)],
        |x, y, z| match (x, y, z) {
            (4 | 6, 1, 4) => "minecraft:white_banner[rotation=0]",
            (4, 1, 10) => "minecraft:decorated_pot[cracked=false,facing=north,waterlogged=false]",
            (4, 1, 13) => "minecraft:decorated_pot[cracked=false,facing=north,waterlogged=true]",
            _ => "minecraft:air",
        },
        |_, _| {
            let banner = |x| {
                common::blockentity(
                    "minecraft:banner",
                    [x, 1, 4],
                    "patterns",
                    Value::List(vec![lage.clone()]),
                )
            };
            let krug =
                |z| common::blockentity("decorated_pot", [4, 1, z], "sherds", scherben.clone());
            vec![banner(4), banner(6), krug(10), krug(13)]
        },
    );
    let ausgabe = cli(&[
        OsStr::new("--world"),
        welt.path().as_os_str(),
        OsStr::new("--scan"),
    ]);
    let text = String::from_utf8_lossy(&gelungen(&ausgabe).stdout).into_owned();
    assert!(
        text.contains("2 Banner mit Mustern, 2 Krüge mit Scherben, 3 verschiedene samt Block"),
        "{text}"
    );
}

/// Wasser hat kein Modell-JSON, der Renderer baut es im Code. `--block`
/// darf es deshalb nicht als modelllos melden.
#[test]
fn block_nennt_wasser_nicht_modelllos() {
    let ausgabe = cli(&[
        OsStr::new("--assets"),
        assets_ref(),
        OsStr::new("--block"),
        OsStr::new("water"),
    ]);
    let text = String::from_utf8_lossy(&gelungen(&ausgabe).stdout).into_owned();
    assert!(!text.contains("kein Modell"), "{text}");
    assert!(text.contains("Flüssigkeit: Water"), "{text}");
}

/// Fragt ein Pack in multipart, was blocks.txt nicht kennt, sagt der Lauf
/// es, nennt die Datei und den Ausweg für neuere Assets.
#[test]
fn unbekannte_bedingung_nennt_blocks_txt() {
    let overlay = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("tests/fixtures/assets-overlay");
    let ausgabe = cli(&[
        OsStr::new("--assets"),
        assets_ref(),
        OsStr::new("--assets"),
        overlay.as_os_str(),
        OsStr::new("--block"),
        OsStr::new("cobblestone_wall[north=true]"),
    ]);
    let text = String::from_utf8_lossy(&gelungen(&ausgabe).stdout).into_owned();
    assert!(text.contains("minecraft:block/blauwuerfel"), "{text}");
    assert!(
        text.contains("was blocks.txt aus 26.3 nicht kennt"),
        "{text}"
    );
    assert!(
        text.contains("blocks.txt neu erzeugen und neu bauen"),
        "{text}"
    );
    assert!(
        text.contains("cobblestone_wall.json: Wert true für north"),
        "{text}"
    );
}

/// Ein vergessenes `--scale` darf einen bestehenden Baum nicht zerlegen:
/// die neuen Kacheln hätten auf denselben Stufen einen anderen Massstab als
/// die alten.
#[test]
fn anderer_scale_wird_abgelehnt() {
    let welt = tempdir();
    common::write_world(welt.path(), &[(0, 0), (2, 2)], gelaende);
    let out = neuer_baum("2x1-se");
    gelungen(&tiles(welt.path(), out.path(), &["--scale", "16"]));
    let vorher = schnappschuss(out.path());

    // Ohne --scale: der Standard ist 32.
    let ausgabe = tiles(
        welt.path(),
        out.path(),
        &["--center", "4", "8", "--size", "4"],
    );
    assert!(
        !ausgabe.status.success(),
        "der Lauf mit scale 32 hätte abbrechen müssen"
    );
    let meldung = String::from_utf8_lossy(&ausgabe.stderr);
    assert!(meldung.contains("scale 16"), "Meldung: {meldung}");
    assert_eq!(
        schnappschuss(out.path()),
        vorher,
        "der Baum hat sich verändert"
    );
}

/// Zwei Kameras in einem Baum mischten sich still. Jede Kamera hat ihren
/// eigenen Ordner; trägt einer trotzdem einen Baum mit anderer Kamera, etwa
/// nach dem Umbenennen, bricht der Lauf ab, bevor er eine Kachel schreibt.
/// `map.json` nennt Kamera und Projektion der feinsten Stufe.
#[test]
fn andere_kamera_wird_abgelehnt() {
    let welt = tempdir();
    common::write_world(welt.path(), &[(0, 0), (2, 2)], gelaende);
    let out = neuer_baum("4x3-se");
    gelungen(&tiles(
        welt.path(),
        out.path(),
        &["--scale", "8", "--camera", "8:6"],
    ));
    let info: serde_json::Value =
        serde_json::from_str(&std::fs::read_to_string(out.path().join("map.json")).unwrap())
            .unwrap();
    assert_eq!(info["camera"], "4:3", "gekürzt");
    assert_eq!(
        info["projection"],
        serde_json::json!({"azimuth": "diagonal", "u": 4, "v": 3, "y": 4})
    );
    // Der Baum von 4:3 liegt jetzt, wo 2:1 schreibt.
    let falsch = out.path().with_file_name("2x1-se");
    std::fs::rename(out.path(), &falsch).unwrap();
    let vorher = schnappschuss(&falsch);

    // Ohne --camera: die Vorgabe ist 2:1. Die Meldung rät, den Ordner
    // zurückzubenennen; mit --camera 4:3 schriebe der Lauf nach 4x3-se.
    let ziel = out.path().display().to_string();
    let ausgabe = tiles(welt.path(), &falsch, &["--scale", "8"]);
    assert!(!ausgabe.status.success(), "2:1 hätte abbrechen müssen");
    let meldung = String::from_utf8_lossy(&ausgabe.stderr);
    assert!(meldung.contains("Kamera 4:3"), "Meldung: {meldung}");
    assert!(
        meldung.contains(&format!("Den Ordner nach {ziel} umbenennen")),
        "Meldung: {meldung}"
    );
    assert!(!meldung.contains("--scale"), "Meldung: {meldung}");

    // Weicht auch der scale ab, nennt die Meldung ihn dazu.
    let ausgabe = tiles(welt.path(), &falsch, &["--scale", "16"]);
    assert!(!ausgabe.status.success(), "2:1 hätte abbrechen müssen");
    let meldung = String::from_utf8_lossy(&ausgabe.stderr);
    assert!(
        meldung.contains(&format!(
            "{ziel} umbenennen, dann mit --scale 8 weiterrendern"
        )),
        "Meldung: {meldung}"
    );
    assert_eq!(
        schnappschuss(&falsch),
        vorher,
        "der Baum hat sich verändert"
    );
}

/// Ein Baum aus einem älteren Stand nennt keine Kamera und zeigt 2:1: Ein
/// Lauf in 2:1 nimmt ihn auf und trägt sie ein, einer mit anderer Kamera
/// nicht, auch wenn der Baum in deren Ordner liegt.
#[test]
fn baum_ohne_kamera_zeigt_zwei_zu_eins() {
    let welt = tempdir();
    common::write_world(welt.path(), &[(0, 0)], gelaende);
    let out = neuer_baum("2x1-se");
    gelungen(&tiles(welt.path(), out.path(), &["--scale", "8"]));
    let karte = out.path().join("map.json");
    let mut info: serde_json::Value =
        serde_json::from_str(&std::fs::read_to_string(&karte).unwrap()).unwrap();
    for feld in ["camera", "direction", "projection"] {
        info.as_object_mut().unwrap().remove(feld);
    }
    std::fs::write(&karte, serde_json::to_string(&info).unwrap()).unwrap();

    let fremd = kopie(out.path());
    let oben = fremd.path().with_file_name("top-se");
    std::fs::rename(fremd.path(), &oben).unwrap();
    let ausgabe = tiles(welt.path(), &oben, &["--scale", "8", "--camera", "top"]);
    assert!(!ausgabe.status.success(), "top hätte abbrechen müssen");
    assert!(String::from_utf8_lossy(&ausgabe.stderr).contains("Kamera 2:1"));

    gelungen(&tiles(welt.path(), out.path(), &["--scale", "8"]));
    let info: serde_json::Value =
        serde_json::from_str(&std::fs::read_to_string(&karte).unwrap()).unwrap();
    assert_eq!(info["camera"], "2:1");
}

/// Genordet stehen `azimuth` `north` und `direction` `s` in `map.json`. Eine
/// andere Kamera schreibt ihren eigenen Baum daneben. Ein Baum mit einer
/// Richtung, die seine Kamera nicht kennt, bricht ab; fehlt sie, gilt die
/// Vorgabe der Kamera.
#[test]
fn genordeter_baum_mit_azimut_und_richtung() {
    let welt = tempdir();
    common::write_world(welt.path(), &[(0, 0)], gelaende);
    let out = neuer_baum("north-45-s");
    let karte = out.path().join("map.json");
    let lies = || -> serde_json::Value {
        serde_json::from_str(&std::fs::read_to_string(&karte).unwrap()).unwrap()
    };
    let schreibe = |info: &serde_json::Value| {
        std::fs::write(&karte, serde_json::to_string(info).unwrap()).unwrap();
    };
    let genordet = ["--scale", "8", "--camera", "north-45"];
    gelungen(&tiles(welt.path(), out.path(), &genordet));
    let info = lies();
    assert_eq!(info["camera"], "north-45");
    assert_eq!(info["direction"], "s");
    assert_eq!(
        info["projection"],
        serde_json::json!({"azimuth": "north", "u": 8, "v": 8, "y": 8})
    );
    let vorher = schnappschuss(out.path());

    // Eine andere Kamera bekommt ihren eigenen Baum daneben.
    let oben = out.path().with_file_name("top-north-s");
    gelungen(&tiles(
        welt.path(),
        &oben,
        &["--scale", "8", "--camera", "top-north"],
    ));
    assert!(
        oben.join("map.json").is_file(),
        "top-north ohne eigenen Baum"
    );
    assert_eq!(
        schnappschuss(out.path()),
        vorher,
        "top-north hat den Baum verändert"
    );
    // Liegt der Baum aus north-45 im Ordner von top-north, bricht top-north
    // ab und rät zurück nach north-45-s.
    let vertauscht = kopie(out.path());
    let falsch = vertauscht.path().with_file_name("top-north-s");
    std::fs::rename(vertauscht.path(), &falsch).unwrap();
    let ausgabe = tiles(
        welt.path(),
        &falsch,
        &["--scale", "8", "--camera", "top-north"],
    );
    assert!(
        !ausgabe.status.success(),
        "top-north hätte abbrechen müssen"
    );
    let meldung = String::from_utf8_lossy(&ausgabe.stderr);
    assert!(meldung.contains("Kamera north-45"), "Meldung: {meldung}");
    assert!(
        meldung.contains(&vertauscht.path().display().to_string()),
        "Meldung: {meldung}"
    );

    let mut info = lies();
    info["direction"] = "se".into();
    schreibe(&info);
    let ausgabe = tiles(welt.path(), out.path(), &genordet);
    assert!(!ausgabe.status.success(), "se hätte abbrechen müssen");
    let meldung = String::from_utf8_lossy(&ausgabe.stderr);
    assert!(
        meldung.contains("north-45 schaut von einer Seite: s, w, n oder e"),
        "Meldung: {meldung}"
    );
    // Ohne `map.json`, die der Test selbst geändert hat.
    let ohne_karte = |mut baum: BTreeMap<String, Vec<u8>>| {
        baum.remove("map.json");
        baum
    };
    assert_eq!(
        ohne_karte(schnappschuss(out.path())),
        ohne_karte(vorher.clone()),
        "se hat den Baum verändert"
    );
    assert_eq!(lies(), info, "se hat map.json verändert");

    info.as_object_mut().unwrap().remove("direction");
    schreibe(&info);
    gelungen(&tiles(welt.path(), out.path(), &genordet));
    assert_eq!(lies()["direction"], "s");
    assert_eq!(
        schnappschuss(out.path()),
        vorher,
        "der Baum hat sich verändert"
    );
}

/// Ohne `--scale` rendern `top-north` und `north-45` bei 16, wo jedes Texel
/// einer Oberseite schon ein Pixel ist, alle anderen Kameras bei 32 (User,
/// 02.10.). Ein angegebener scale bleibt.
#[test]
fn ohne_scale_genordet_16_sonst_32() {
    let welt = tempdir();
    common::write_world(welt.path(), &[(0, 0)], gelaende);
    for (kamera, extra, scale) in [
        ("2:1", None, 32),
        ("top", None, 32),
        ("top-north", None, 16),
        ("north-45", None, 16),
        ("north-45", Some("8"), 8),
    ] {
        let mut args = vec!["--camera", kamera, "--size", "256"];
        if let Some(s) = extra {
            args.extend(["--scale", s]);
        }
        let out = neuer_baum(&baum_name(&args));
        gelungen(&tiles(welt.path(), out.path(), &args));
        let text = std::fs::read_to_string(out.path().join("map.json")).unwrap();
        let info: serde_json::Value = serde_json::from_str(&text).unwrap();
        assert_eq!(info["scale"], scale, "{kamera} mit {extra:?}");
    }
}

/// `--direction` passt zur Kamera: diagonal über eine Ecke, genordet von
/// einer Seite. Eine falsche Kombination bricht ab, bevor der Lauf die Welt
/// liest, und nennt die vier, die gehen. Jede passende geht, die Vorgabe
/// auch.
#[test]
fn richtung_wird_je_kamera_geprueft() {
    let leer = tempdir();
    let lauf = |kamera: &str, richtung: &str| {
        cli(&[
            OsStr::new("--world"),
            leer.path().join("fehlt").as_os_str(),
            OsStr::new("--camera"),
            OsStr::new(kamera),
            OsStr::new("--direction"),
            OsStr::new(richtung),
        ])
    };
    for (kamera, richtung, soll) in [
        (
            "north-45",
            "ne",
            "north-45 schaut von einer Seite: s, w, n oder e",
        ),
        (
            "top-north",
            "se",
            "top-north schaut von einer Seite: s, w, n oder e",
        ),
        ("8:5", "n", "8:5 schaut über eine Ecke: se, sw, nw oder ne"),
        ("top", "s", "top schaut über eine Ecke: se, sw, nw oder ne"),
    ] {
        let ausgabe = lauf(kamera, richtung);
        assert!(!ausgabe.status.success(), "{kamera} {richtung}");
        let meldung = String::from_utf8_lossy(&ausgabe.stderr);
        assert!(meldung.contains(soll), "{kamera} {richtung}: {meldung}");
        assert!(!String::from_utf8_lossy(&ausgabe.stdout).contains("Welt:"));
    }
    // Jede Kamera mit jeder ihrer vier Richtungen scheitert erst an der
    // fehlenden Welt.
    let diagonal = ["2:1", "8:5", "4:3", "1:1", "top"].map(|k| (k, ["se", "sw", "nw", "ne"]));
    let genordet = ["top-north", "north-45"].map(|k| (k, ["s", "w", "n", "e"]));
    for (kamera, richtung) in diagonal
        .into_iter()
        .chain(genordet)
        .flat_map(|(kamera, richtungen)| richtungen.map(|r| (kamera, r)))
    {
        let meldung = String::from_utf8_lossy(&lauf(kamera, richtung).stderr).into_owned();
        assert!(
            meldung.contains("kein region-Verzeichnis"),
            "{kamera} {richtung}: {meldung}"
        );
    }
}

/// Mit `--direction` entsteht ein eigener Baum unter derselben Wurzel, mit
/// der Richtung in `map.json` und `trees.json`. Ein Kasten aus einem Block
/// einer Farbe sieht aus `nw` und `sw` aus wie aus `se`, nur liegt er im
/// Blick woanders: Alle Bäume haben auf der feinsten Stufe dieselben Pixel.
/// Aus `sw` liegen die Seiten der Welt anders, je Seite gleich viele Pixel
/// wie aus `se`; ein falscher Drehsinn verlöre Kacheln. Der
/// Vorlauf findet die Kacheln also auch im Blick, über die Grenze zweier
/// Chunks hinweg. Der Kasten liegt weit weg vom Ursprung; dort deckte schon
/// der ungedrehte Kasten eines Chunks die Kacheln im Blick.
#[test]
fn richtung_ist_ein_eigener_baum() {
    let welt = tempdir();
    common::write_world(welt.path(), &[(10, 10), (11, 10)], |x, y, z| {
        match (x, y, z) {
            (170..=181, 0..=2, 163..=166) => "minecraft:einfarbig",
            _ => "minecraft:air",
        }
    });
    let se = neuer_baum("2x1-se");
    gelungen(&tiles(welt.path(), se.path(), &[]));
    let nw = se.wurzel().join("2x1-nw");
    gelungen(&tiles(welt.path(), &nw, &["--direction", "nw"]));
    let sw = se.wurzel().join("2x1-sw");
    gelungen(&tiles(welt.path(), &sw, &["--direction", "sw"]));
    let info: serde_json::Value =
        serde_json::from_str(&std::fs::read_to_string(nw.join("map.json")).unwrap()).unwrap();
    assert_eq!(info["direction"], "nw");
    let liste: serde_json::Value =
        serde_json::from_str(&std::fs::read_to_string(se.wurzel().join("trees.json")).unwrap())
            .unwrap();
    let ordner: Vec<&str> = liste["trees"]
        .as_array()
        .unwrap()
        .iter()
        .map(|baum| baum["path"].as_str().unwrap())
        .collect();
    assert_eq!(ordner, ["2x1-se", "2x1-nw", "2x1-sw"]);
    // Je Farbe, wie viele Pixel sie auf der feinsten Stufe hat.
    let farben = |dir: &Path| {
        let mut farben: BTreeMap<[u8; 4], usize> = BTreeMap::new();
        for pfad in kacheln(dir, max_zoom(dir)).values() {
            for pixel in bild(pfad).pixels().filter(|p| p.0[3] > 0) {
                *farben.entry(pixel.0).or_default() += 1;
            }
        }
        farben
    };
    let soll = farben(se.path());
    assert!(soll.len() >= 3, "drei Seiten, drei Farben: {soll:?}");
    assert_eq!(farben(&nw), soll, "aus nw");
    assert_eq!(farben(&sw), soll, "aus sw");
}

/// `--center 40 -20` legt den Punkt (40, 0, −20) der Welt in die Bildmitte,
/// aus jeder Richtung und bei jeder Art von Kamera. Um ihn liegen vier blaue
/// Blöcke mit der Oberseite in Höhe 0, in einem Boden einer anderen Farbe.
/// Die Pixel um die Mitte sind nur blau, wenn der Punkt genau dort liegt:
/// Einen Block daneben läge die Mitte auf einer Kante oder Ecke der vier.
/// Der Chunk an der Stelle im Blick fehlt; ungedreht bliebe die Mitte leer.
#[test]
fn center_in_der_welt_aus_jeder_richtung() {
    let welt = tempdir();
    let block = |x, y, z| match (x, y, z) {
        (39..=40, -1, -21..=-20) => "minecraft:blauwuerfel",
        (_, -1, _) => "minecraft:einfarbig",
        _ => "minecraft:air",
    };
    common::write_world_sections(welt.path(), &[(2, -2)], [-1], block, |_, _| None);
    let blau = image::Rgba([40, 60, 200, 255]);
    let diagonal = ["se", "sw", "nw", "ne"].map(|r| ("2:1", r));
    let genordet = ["s", "w", "n", "e"];
    for (kamera, richtung) in diagonal
        .into_iter()
        .chain([("top", "nw")])
        .chain(genordet.map(|r| ("top-north", r)))
        .chain(genordet.map(|r| ("north-45", r)))
    {
        let png = tempdir();
        let pfad = png.path().join("bild.png");
        gelungen(&cli(&[
            OsStr::new("--world"),
            welt.path().as_os_str(),
            OsStr::new("--assets"),
            assets_ref(),
            OsStr::new("--render"),
            pfad.as_os_str(),
            OsStr::new("--center"),
            OsStr::new("40"),
            OsStr::new("-20"),
            OsStr::new("--size"),
            OsStr::new("32"),
            OsStr::new("--camera"),
            OsStr::new(kamera),
            OsStr::new("--direction"),
            OsStr::new(richtung),
        ]));
        let bild = image::open(&pfad).unwrap().into_rgba8();
        // Die Mitte ist die Ecke zwischen den Pixeln 15 und 16.
        for (x, y) in [(14, 15), (17, 15), (14, 16), (17, 16)] {
            let p = *bild.get_pixel(x, y);
            assert_eq!(
                [p[2] > p[0], p[3] == 255],
                [true, true],
                "{kamera} {richtung}, Pixel ({x}, {y}): {p:?}, blau ist {blau:?}"
            );
        }
    }
}

/// `trees.json` unter der Wurzel nennt jeden Baum mit Ordner, Kamera,
/// Richtung und `look`, `2x1-se` zuerst, auch vor `1x1-se`, sonst nach
/// Ordner. Sie kommt aus der Platte: Ein gelöschter Baum fällt beim nächsten
/// Lauf heraus, ebenso einer mit der Marke `nur-download`, die der Lauf
/// stehen lässt. Die Höhen liegen einmal unter der Wurzel, kein Baum hat
/// eigene.
#[test]
fn liste_der_baeume_unter_der_wurzel() {
    let welt = tempdir();
    common::write_world(welt.path(), &[(0, 0)], gelaende);
    let oben = neuer_baum("top-north-s");
    let wurzel = oben.wurzel();
    let liste = || -> serde_json::Value {
        serde_json::from_str(&std::fs::read_to_string(wurzel.join("trees.json")).unwrap()).unwrap()
    };
    let ordner = || -> Vec<String> {
        liste()["trees"]
            .as_array()
            .unwrap()
            .iter()
            .map(|baum| baum["path"].as_str().unwrap().to_string())
            .collect()
    };
    gelungen(&tiles(
        welt.path(),
        oben.path(),
        &["--scale", "8", "--camera", "top-north"],
    ));
    assert_eq!(
        liste(),
        serde_json::json!({"trees": [
            {"path": "top-north-s", "camera": "top-north", "direction": "s", "look": "map"}
        ]})
    );
    let schraeg = wurzel.join("2x1-se");
    gelungen(&tiles(welt.path(), &schraeg, &["--scale", "8"]));
    let vier = wurzel.join("4x3-se");
    gelungen(&tiles(
        welt.path(),
        &vier,
        &["--scale", "8", "--camera", "4:3"],
    ));
    let eins = wurzel.join("1x1-se");
    gelungen(&tiles(
        welt.path(),
        &eins,
        &["--scale", "8", "--camera", "1:1"],
    ));
    assert_eq!(ordner(), ["2x1-se", "1x1-se", "4x3-se", "top-north-s"]);
    assert_eq!(liste()["trees"][2]["camera"], "4:3");
    assert!(wurzel.join("heights/0.0.bin").is_file(), "Höhen fehlen");
    for baum in ordner() {
        assert!(!wurzel.join(&baum).join("heights").exists(), "{baum}");
    }

    std::fs::remove_dir_all(&vier).unwrap();
    gelungen(&tiles(welt.path(), &schraeg, &["--scale", "8"]));
    assert_eq!(ordner(), ["2x1-se", "1x1-se", "top-north-s"]);

    std::fs::write(oben.path().join("nur-download"), b"").unwrap();
    gelungen(&tiles(
        welt.path(),
        oben.path(),
        &["--scale", "8", "--camera", "top-north"],
    ));
    assert_eq!(ordner(), ["2x1-se", "1x1-se"]);
    assert!(oben.path().join("nur-download").is_file());
    assert!(oben.path().join("map.json").is_file());
}

/// Eine Wurzel, eine Welt: Ihre Bäume teilen sich die Höhen. Ein Lauf einer
/// anderen Welt in dieselbe Wurzel bricht ab, bevor er etwas liest oder
/// schreibt, auch mit einer anderen Kamera und in einen neuen Ordner, und
/// ebenso `--heights` für einen Baum der anderen Welt darin. Ein Lauf
/// derselben Welt geht.
#[test]
fn eine_wurzel_eine_welt() {
    let welt = tempdir();
    common::write_world(welt.path(), &[(0, 0)], gelaende);
    common::write_wurzel(welt.path(), 4_815_162_342);
    let fremd = tempdir();
    common::write_world(fremd.path(), &[(0, 0), (2, 2)], gelaende);
    common::write_wurzel(fremd.path(), 2_718_281_828);
    let schraeg = neuer_baum("2x1-se");
    gelungen(&tiles(welt.path(), schraeg.path(), &["--scale", "8"]));
    let wurzel = schraeg.wurzel();
    let hoehen = || schnappschuss(&wurzel.join("2x1-se"));
    let vorher = hoehen();

    let oben = wurzel.join("top-se");
    let ausgabe = tiles(
        fremd.path(),
        &oben,
        &["--scale", "8", "--camera", "top", "--prune"],
    );
    assert!(!ausgabe.status.success(), "die fremde Welt lief durch");
    let meldung = String::from_utf8_lossy(&ausgabe.stderr);
    assert!(
        meldung.contains("anderen Welt") && meldung.contains("neue Wurzel"),
        "Meldung: {meldung}"
    );
    assert!(!oben.exists(), "der fremde Baum ist angelegt");
    assert_eq!(
        hoehen(),
        vorher,
        "der Baum oder die Höhen haben sich verändert"
    );

    // Ebenso `--heights` für einen Baum der anderen Welt unter dieser Wurzel.
    let anderswo = neuer_baum("top-se");
    gelungen(&tiles(
        fremd.path(),
        anderswo.path(),
        &["--scale", "8", "--camera", "top"],
    ));
    std::fs::create_dir(&oben).unwrap();
    std::fs::copy(anderswo.path().join("map.json"), oben.join("map.json")).unwrap();
    let ausgabe = cli(&[
        OsStr::new("--world"),
        fremd.path().as_os_str(),
        OsStr::new("--heights"),
        oben.as_os_str(),
    ]);
    assert!(
        !ausgabe.status.success(),
        "--heights der fremden Welt lief durch"
    );
    let meldung = String::from_utf8_lossy(&ausgabe.stderr);
    assert!(meldung.contains("anderen Welt"), "Meldung: {meldung}");
    assert_eq!(hoehen(), vorher, "--heights hat die Höhen verändert");
    std::fs::remove_dir_all(&oben).unwrap();

    gelungen(&tiles(
        welt.path(),
        &oben,
        &["--scale", "8", "--camera", "top"],
    ));
}

/// `--tiles` nimmt die Wurzel. Wer den Ordner eines Baums nennt, wie für
/// `--pyramid`, bekommt die Wurzel genannt; nichts ändert sich, und kein
/// Baum entsteht in ihm.
#[test]
fn baum_statt_wurzel_nennt_die_wurzel() {
    let welt = tempdir();
    common::write_world(welt.path(), &[(0, 0)], gelaende);
    let baum = neuer_baum("2x1-se");
    gelungen(&tiles(welt.path(), baum.path(), &["--scale", "8"]));
    let vorher = schnappschuss(baum.path());
    let args = [
        OsStr::new("--world"),
        welt.path().as_os_str(),
        OsStr::new("--assets"),
        assets_ref(),
        OsStr::new("--tiles"),
        baum.path().as_os_str(),
        OsStr::new("--scale"),
        OsStr::new("8"),
    ];
    let ausgabe = cli(&args);
    assert!(!ausgabe.status.success(), "der Baum als Wurzel lief durch");
    let meldung = String::from_utf8_lossy(&ausgabe.stderr);
    let wurzel = std::path::absolute(baum.wurzel()).unwrap();
    assert!(
        meldung.contains(&format!("--tiles nimmt die Wurzel: {}", wurzel.display())),
        "Meldung: {meldung}"
    );
    assert!(!String::from_utf8_lossy(&ausgabe.stdout).contains("Welt:"));
    assert_eq!(schnappschuss(baum.path()), vorher);
    assert!(!baum.path().join("2x1-se").exists());
    assert!(!baum.path().join("trees.json").exists());

    // Jedes der beiden Zeichen reicht allein: ohne trees.json daneben die
    // Höhen unter ../, ohne Höhen die trees.json.
    let nennt_wurzel =
        || String::from_utf8_lossy(&cli(&args).stderr).contains("--tiles nimmt die Wurzel");
    let baeume = baum.wurzel().join("trees.json");
    let liste = std::fs::read(&baeume).unwrap();
    std::fs::remove_file(&baeume).unwrap();
    assert!(nennt_wurzel(), "nur die Höhen unter ../");
    std::fs::write(&baeume, liste).unwrap();
    let karte = baum.path().join("map.json");
    let mut info: serde_json::Value =
        serde_json::from_slice(&std::fs::read(&karte).unwrap()).unwrap();
    info.as_object_mut().unwrap().remove("heights").unwrap();
    std::fs::write(&karte, serde_json::to_vec_pretty(&info).unwrap()).unwrap();
    assert!(nennt_wurzel(), "nur trees.json");
}

/// Ein Nachbar mit kaputtem `map.json` lässt keinen Lauf scheitern, weder
/// am Anfang noch am Ende: Er fehlt in `trees.json`, und der Lauf sagt es.
#[test]
fn kaputter_nachbar_wird_uebergangen() {
    let welt = tempdir();
    common::write_world(welt.path(), &[(0, 0)], gelaende);
    let baum = neuer_baum("2x1-se");
    let kaputt = baum.wurzel().join("kaputt");
    std::fs::create_dir_all(&kaputt).unwrap();
    std::fs::write(kaputt.join("map.json"), "{").unwrap();
    let unbekannt = baum.wurzel().join("8x5-se");
    std::fs::create_dir_all(&unbekannt).unwrap();
    std::fs::write(
        unbekannt.join("map.json"),
        r#"{"tileSize":256,"scale":8,"minZoom":0,"maxZoom":3,"tiles":"{z}/{x}/{y}.webp","bounds":[0,0,256,256],"camera":"8:5","direction":"n"}"#,
    )
    .unwrap();
    let ausgabe = tiles(welt.path(), baum.path(), &["--scale", "8"]);
    let text = String::from_utf8_lossy(&gelungen(&ausgabe).stdout).into_owned();
    for ordner in [&kaputt, &unbekannt] {
        assert!(
            text.contains(&format!("{} übergangen", ordner.display())),
            "{text}"
        );
    }
    let liste: serde_json::Value =
        serde_json::from_str(&std::fs::read_to_string(baum.wurzel().join("trees.json")).unwrap())
            .unwrap();
    assert_eq!(liste["trees"].as_array().unwrap().len(), 1, "{liste}");
    assert_eq!(liste["trees"][0]["path"], "2x1-se");
}

/// Steht im Ordner eines Baums eine andere gültige Richtung, etwa `sw` nach
/// dem Umbenennen, bricht ein Lauf aus `se` ab und rät, den Ordner nach
/// `2x1-sw` umzubenennen.
#[test]
fn andere_richtung_im_ordner_wird_abgelehnt() {
    let welt = tempdir();
    common::write_world(welt.path(), &[(0, 0)], gelaende);
    let baum = neuer_baum("2x1-se");
    gelungen(&tiles(welt.path(), baum.path(), &["--scale", "8"]));
    let karte = baum.path().join("map.json");
    let mut info: serde_json::Value =
        serde_json::from_str(&std::fs::read_to_string(&karte).unwrap()).unwrap();
    info["direction"] = "sw".into();
    std::fs::write(&karte, serde_json::to_string(&info).unwrap()).unwrap();
    let vorher = schnappschuss(baum.path());
    let ausgabe = tiles(welt.path(), baum.path(), &["--scale", "8"]);
    assert!(!ausgabe.status.success(), "se hätte abbrechen müssen");
    let meldung = String::from_utf8_lossy(&ausgabe.stderr);
    let ziel = baum.path().with_file_name("2x1-sw");
    assert!(
        meldung.contains("Richtung sw")
            && meldung.contains(&format!("Den Ordner nach {} umbenennen", ziel.display())),
        "Meldung: {meldung}"
    );
    assert_eq!(schnappschuss(baum.path()), vorher);
}

/// Ein Baum, ein look: Die Karte schreibt `look` `"map"` ohne Fingerabdruck,
/// Cinematic in den eigenen Ordner `"cinematic"` mit dem Fingerabdruck der
/// Werte, und `trees.json` nennt beide. Liegt ein Baum im Ordner des anderen
/// looks, bricht ein Lauf ab und nennt den Schalter, in beide Richtungen;
/// ebenso Cinematic mit anderen Werten, auch mit `--resume`. Einen look,
/// den es nicht gibt, nimmt kein Lauf an, und `trees.json` nennt den Baum
/// nicht. `--pyramid` behält beide Felder.
#[test]
fn ein_baum_ein_look() {
    let welt = tempdir();
    common::write_world(welt.path(), &[(0, 0)], gelaende);
    let karte = neuer_baum("2x1-se");
    let wurzel = karte.wurzel();
    let kino = wurzel.join("2x1-se-cinematic");
    let info = |baum: &Path| -> serde_json::Value {
        serde_json::from_str(&std::fs::read_to_string(baum.join("map.json")).unwrap()).unwrap()
    };
    gelungen(&export(welt.path(), karte.path(), &["--scale", "8"]));
    let lauf = export(
        welt.path(),
        &kino,
        &["--scale", "8", "--cinematic", "--gpu", "on"],
    );
    gelungen(&lauf);
    let log = String::from_utf8_lossy(&lauf.stdout);
    assert_eq!(log.matches("GPU:").collect::<Vec<_>>(), ["GPU:"], "{log}");
    assert!(
        log.contains("GPU:        aus, Cinematic zeichnet die CPU"),
        "{log}"
    );
    assert_eq!(info(karte.path())["look"], "map");
    assert!(info(karte.path()).get("lookHash").is_none());
    assert_eq!(info(&kino)["look"], "cinematic");
    assert_eq!(info(&kino)["lookHash"], LOOK.fingerabdruck().as_str());
    let liste: serde_json::Value =
        serde_json::from_str(&std::fs::read_to_string(wurzel.join("trees.json")).unwrap()).unwrap();
    assert_eq!(
        liste["trees"],
        serde_json::json!([
            {"path": "2x1-se", "camera": "2:1", "direction": "se", "look": "map"},
            {"path": "2x1-se-cinematic", "camera": "2:1", "direction": "se", "look": "cinematic"}
        ])
    );

    // Die Ordner vertauscht: Jeder Lauf schreibt in den Baum des anderen
    // looks.
    let zwischen = wurzel.join("zwischen");
    std::fs::rename(karte.path(), &zwischen).unwrap();
    std::fs::rename(&kino, karte.path()).unwrap();
    std::fs::rename(&zwischen, &kino).unwrap();
    let vorher = [schnappschuss(karte.path()), schnappschuss(&kino)];
    for (baum, extra, dort, ziel) in [
        (karte.path(), &["--scale", "8"][..], "mit", &kino),
        (
            &kino,
            &["--scale", "8", "--cinematic"][..],
            "ohne",
            &karte.path().to_path_buf(),
        ),
    ] {
        let ausgabe = export(welt.path(), baum, extra);
        let meldung = String::from_utf8_lossy(&ausgabe.stderr);
        assert!(
            !ausgabe.status.success()
                && meldung.contains(&format!("gehört zu einem Baum {dort} --cinematic"))
                && meldung.contains(&format!("Den Ordner nach {} umbenennen", ziel.display())),
            "{extra:?}: {meldung}"
        );
    }
    assert_eq!([schnappschuss(karte.path()), schnappschuss(&kino)], vorher);
    std::fs::rename(karte.path(), &zwischen).unwrap();
    std::fs::rename(&kino, karte.path()).unwrap();
    std::fs::rename(&zwischen, &kino).unwrap();

    // Andere Werte des Looks, oder keine: kein Lauf schreibt hinein.
    let pfad = kino.join("map.json");
    for hash in [Some("0000000000000000"), None] {
        let mut neu = info(&kino);
        match hash {
            Some(hash) => neu["lookHash"] = hash.into(),
            None => {
                neu.as_object_mut().unwrap().remove("lookHash");
            }
        }
        std::fs::write(&pfad, serde_json::to_string_pretty(&neu).unwrap()).unwrap();
        let vorher = schnappschuss(&kino);
        for extra in [
            &["--scale", "8", "--cinematic"][..],
            &["--scale", "8", "--cinematic", "--resume"],
        ] {
            let ausgabe = export(welt.path(), &kino, extra);
            let meldung = String::from_utf8_lossy(&ausgabe.stderr);
            assert!(
                !ausgabe.status.success()
                    && meldung.contains("anderen Werten des Looks")
                    && meldung.contains(&format!("lookHash dort {}", hash.unwrap_or("keiner"))),
                "{hash:?} {extra:?}: {meldung}"
            );
        }
        assert_eq!(schnappschuss(&kino), vorher);
    }

    let mut neu = info(&kino);
    neu["lookHash"] = LOOK.fingerabdruck().into();
    std::fs::write(&pfad, serde_json::to_string_pretty(&neu).unwrap()).unwrap();
    gelungen(&cli(&[OsStr::new("--pyramid"), kino.as_os_str()]));
    assert_eq!(info(&kino)["look"], "cinematic", "--pyramid");
    assert_eq!(
        info(&kino)["lookHash"],
        LOOK.fingerabdruck().as_str(),
        "--pyramid"
    );
    gelungen(&export(
        welt.path(),
        &kino,
        &["--scale", "8", "--cinematic", "--resume"],
    ));

    // Ein look, den es nicht gibt: Der Lauf in den Baum bricht ab, und
    // trees.json nennt ihn nicht mehr, sobald ein Lauf sie neu schreibt.
    let mut neu = info(&kino);
    neu["look"] = "foo".into();
    std::fs::write(&pfad, serde_json::to_string_pretty(&neu).unwrap()).unwrap();
    let ausgabe = export(welt.path(), &kino, &["--scale", "8", "--cinematic"]);
    let meldung = String::from_utf8_lossy(&ausgabe.stderr);
    assert!(
        !ausgabe.status.success() && meldung.contains("look foo gibt es nicht"),
        "{meldung}"
    );
    gelungen(&export(
        welt.path(),
        karte.path(),
        &["--scale", "8", "--resume"],
    ));
    let liste: serde_json::Value =
        serde_json::from_str(&std::fs::read_to_string(wurzel.join("trees.json")).unwrap()).unwrap();
    assert_eq!(
        liste["trees"],
        serde_json::json!([{"path": "2x1-se", "camera": "2:1", "direction": "se", "look": "map"}])
    );

    let ausgabe = cli(&[
        OsStr::new("--world"),
        welt.path().as_os_str(),
        OsStr::new("--scan"),
        OsStr::new("--cinematic"),
    ]);
    let meldung = String::from_utf8_lossy(&ausgabe.stderr);
    assert!(
        !ausgabe.status.success() && meldung.contains("--render") && meldung.contains("--tiles"),
        "{meldung}"
    );
}

/// Ein Baum der alten Ablage, `map.json` direkt unter `--tiles`, bricht ab,
/// bevor der Lauf die Welt liest und vor dem Hinweis zum Echtzeitschutz. Die
/// Meldung nennt den Ordner, in den er gehört, ohne `heights/`, die in der
/// Wurzel bleibt; nichts ändert sich, auch keine `trees.json`.
#[test]
fn alte_ablage_nennt_den_ordner() {
    let welt = tempdir();
    common::write_world(welt.path(), &[(0, 0)], gelaende);
    let alt = tempdir();
    let karte = r#"{"tileSize":256,"scale":8,"minZoom":0,"maxZoom":3,"tiles":"{z}/{x}/{y}.webp","bounds":[0,0,256,256],"camera":"north-45","direction":"s"}"#;
    std::fs::write(alt.path().join("map.json"), karte).unwrap();
    let ausgabe = cli(&[
        OsStr::new("--world"),
        welt.path().as_os_str(),
        OsStr::new("--assets"),
        assets_ref(),
        OsStr::new("--tiles"),
        alt.path().as_os_str(),
        OsStr::new("--camera"),
        OsStr::new("north-45"),
    ]);
    assert!(
        !ausgabe.status.success(),
        "die alte Ablage hätte abbrechen müssen"
    );
    let meldung = String::from_utf8_lossy(&ausgabe.stderr);
    let ziel = alt.path().join("north-45-s");
    assert!(
        meldung.contains("alten Ablage")
            && meldung.contains(&format!(
                "alles ausser heights/ und ground/ nach {}",
                ziel.display()
            ))
            && meldung.contains("beide bleiben in der Wurzel"),
        "Meldung: {meldung}"
    );
    let text = String::from_utf8_lossy(&ausgabe.stdout);
    for vorher in ["Welt:", "Defender:", "Assets:"] {
        assert!(!text.contains(vorher), "{vorher}: {text}");
    }
    assert_eq!(
        std::fs::read_to_string(alt.path().join("map.json")).unwrap(),
        karte
    );
    assert!(!alt.path().join("trees.json").exists());
    assert!(!ziel.exists());
}

/// Auch wenn nichts sichtbar ist, muss `map.json` geschrieben werden — und
/// dafür muss das Zielverzeichnis erst einmal entstehen.
#[test]
fn leeres_ergebnis_legt_das_ziel_trotzdem_an() {
    let welt = tempdir();
    common::write_world(welt.path(), &[(0, 0)], |x, y, z| {
        if (x, y, z) == (8, 4, 8) {
            "minecraft:durchsichtig"
        } else {
            "minecraft:air"
        }
    });

    let eltern = tempdir();
    let wurzel = eltern.path().join("gibt-es-noch-nicht");
    let ziel = wurzel.join("2x1-se");
    gelungen(&tiles(
        welt.path(),
        &ziel,
        &["--scale", "16", "--size", "256"],
    ));

    assert!(ziel.join("map.json").is_file(), "map.json fehlt");
    assert!(wurzel.join("trees.json").is_file(), "trees.json fehlt");
    assert!(dateien(&ziel).is_empty(), "es dürfte keine Kachel geben");
}

/// `--gpu on` liefert dieselben Dateien wie `--gpu off`, Byte für Byte —
/// Kacheln, native Stufen, Pyramide, `map.json` —, und die Karte zeichnet
/// die Basis wie die nativen Stufen. Ebenso ein Ausschnitt und ein
/// Fortsetzen. Ohne Adapter (auch keinen Software-Adapter) wird
/// übersprungen und gesagt, ausser in der CI (`common::ohne_gpu`).
#[test]
fn gpu_liefert_dieselben_kacheln() {
    let welt = tempdir();
    common::write_world(welt.path(), &[(0, 0), (1, 1)], gelaende);

    let cpu = neuer_baum("2x1-se");
    let gpu = neuer_baum("2x1-se");
    let aus = tiles(welt.path(), cpu.path(), &["--scale", "16", "--gpu", "off"]);
    let ausgabe = String::from_utf8_lossy(&gelungen(&aus).stdout);
    assert!(
        ausgabe
            .lines()
            .any(|zeile| zeile == "GPU:        aus (--gpu off)"),
        "--gpu off sagt nicht, dass die Karte aus ist:\n{ausgabe}"
    );
    let lauf = tiles(welt.path(), gpu.path(), &["--scale", "16", "--gpu", "on"]);
    if !lauf.status.success()
        && String::from_utf8_lossy(&lauf.stderr).contains("keine Grafikkarte gefunden")
    {
        common::ohne_gpu();
        return;
    }
    assert!(ganz_auf_der_karte(&lauf) > 0, "keine native Stufe");
    assert_eq!(schnappschuss(cpu.path()), schnappschuss(gpu.path()));

    // Fortsetzen nach einer verlorenen Basiskachel: die Karte zeichnet
    // sie und alles, was die zwei Minuten vor der jüngsten treffen.
    altern(gpu.path());
    let z = max_zoom(gpu.path());
    let (_, verloren) = kacheln(gpu.path(), z).pop_first().unwrap();
    std::fs::remove_file(&verloren).unwrap();
    ganz_auf_der_karte(&tiles(
        welt.path(),
        gpu.path(),
        &["--scale", "16", "--gpu", "on", "--resume"],
    ));
    assert_eq!(schnappschuss(cpu.path()), schnappschuss(gpu.path()));

    // Ein Ausschnitt.
    let (cpu, gpu) = (neuer_baum("2x1-se"), neuer_baum("2x1-se"));
    let ausschnitt = ["--scale", "16", "--size", "300", "--center", "8", "8"];
    gelungen(&tiles(
        welt.path(),
        cpu.path(),
        &[&ausschnitt[..], &["--gpu", "off"]].concat(),
    ));
    ganz_auf_der_karte(&tiles(
        welt.path(),
        gpu.path(),
        &[&ausschnitt[..], &["--gpu", "on"]].concat(),
    ));
    assert!(!dateien(gpu.path()).is_empty(), "der Ausschnitt ist leer");
    assert_eq!(schnappschuss(cpu.path()), schnappschuss(gpu.path()));
}

/// Die Karte hat in diesem Lauf alles gezeichnet: die Zeile der Basis und
/// die jeder nativen Stufe nennen sie ohne „für n von m“, und nichts fiel
/// auf die CPU zurück. Sonst fiele ein Fehler der Karte nicht auf, die CPU
/// zeichnet dieselben Bytes. Gibt die Zahl der nativen Stufen zurück.
fn ganz_auf_der_karte(lauf: &Output) -> usize {
    let ausgabe = String::from_utf8_lossy(&gelungen(lauf).stdout);
    let zeilen: Vec<&str> = ausgabe
        .lines()
        .filter(|zeile| zeile.starts_with("Kacheln:") || zeile.contains("nativ bei scale"))
        .collect();
    assert!(
        zeilen
            .first()
            .is_some_and(|zeile| zeile.starts_with("Kacheln:")),
        "keine Zeile der Basis:\n{ausgabe}"
    );
    for zeile in &zeilen {
        assert!(
            zeile.contains("+ GPU") && !zeile.contains("+ GPU für"),
            "nicht alles auf der Karte: {zeile}\n{ausgabe}"
        );
    }
    assert!(
        !ausgabe.contains("ab hier zeichnet die CPU"),
        "die Karte fiel aus, die CPU hat gezeichnet:\n{ausgabe}"
    );
    zeilen.len() - 1
}

/// Ein `WGPU_ADAPTER_NAME`, zu dem kein Adapter passt, ist keine Panik:
/// `--gpu auto` zeichnet auf der CPU und sagt warum, `--gpu on` bricht mit
/// derselben Meldung ab.
#[test]
fn unbekannter_adaptername_ist_keine_panik() {
    let welt = tempdir();
    common::write_world(welt.path(), &[(0, 0)], gelaende);
    for (modus, gelingt) in [("auto", true), ("on", false)] {
        let out = tempdir();
        let lauf = Command::new(env!("CARGO_BIN_EXE_heroic-map-renderer"))
            .arg("--world")
            .arg(welt.path())
            .arg("--assets")
            .arg(assets_ref())
            .arg("--tiles")
            .arg(out.path())
            .args(["--gpu", modus])
            .env("WGPU_ADAPTER_NAME", "Gibt es nicht 4711")
            .output()
            .expect("heroic-map-renderer starten");
        let text = format!(
            "{}{}",
            String::from_utf8_lossy(&lauf.stdout),
            String::from_utf8_lossy(&lauf.stderr)
        );
        assert!(!text.contains("panicked"), "--gpu {modus}:\n{text}");
        assert!(
            text.contains("WGPU_ADAPTER_NAME=gibt es nicht 4711"),
            "--gpu {modus}:\n{text}"
        );
        assert_eq!(lauf.status.success(), gelingt, "--gpu {modus}:\n{text}");
        if gelingt {
            assert_eq!(text.matches("GPU:").count(), 1, "--gpu {modus}:\n{text}");
        }
    }
}

/// Scheitert die Karte, hier schon beim Anlegen des Zeichners an einer
/// Grenze von 1 kB (`HEROIC_GPU_GRENZE`), zeichnet die CPU alles, und
/// das Log sagt es genau einmal. Auf stderr steht keine Panik, obwohl wgpu
/// jeden solchen Fehler mit einer meldet. Die Kacheln sind dieselben wie
/// mit `--gpu off`.
#[test]
fn versagende_karte_steht_einmal_im_log() {
    let welt = tempdir();
    common::write_world(welt.path(), &[(0, 0), (1, 1)], gelaende);
    let cpu = neuer_baum("2x1-se");
    gelungen(&tiles(
        welt.path(),
        cpu.path(),
        &["--scale", "16", "--gpu", "off"],
    ));
    let gpu = neuer_baum("2x1-se");
    let lauf = Command::new(env!("CARGO_BIN_EXE_heroic-map-renderer"))
        .arg("--world")
        .arg(welt.path())
        .arg("--assets")
        .arg(assets_ref())
        .arg("--tiles")
        .arg(gpu.wurzel())
        .args(["--native-levels", "9", "--scale", "16", "--gpu", "on"])
        .env("HEROIC_GPU_GRENZE", "1024")
        .output()
        .expect("heroic-map-renderer starten");
    let fehler = String::from_utf8_lossy(&lauf.stderr);
    if !lauf.status.success() && fehler.contains("keine Grafikkarte gefunden") {
        common::ohne_gpu();
        return;
    }
    let ausgabe = String::from_utf8_lossy(&gelungen(&lauf).stdout);
    assert_eq!(
        ausgabe.matches("ab hier zeichnet die CPU").count(),
        1,
        "{ausgabe}"
    );
    assert!(
        !fehler.contains("panicked"),
        "gefangene Panik im Log:\n{fehler}"
    );
    assert_eq!(schnappschuss(cpu.path()), schnappschuss(gpu.path()));
}

/// Ein Baum aus `top-north` aus einem älteren Stand: Seine Pyramide ist
/// gemittelt, und `map.json` nennt kein `downscale`. Ein Update ohne und mit
/// Änderung und `--pyramid` bauen dann jede Kachel der Pyramide mit dem
/// nächsten Pixel neu und tragen das Feld ein. Danach gleicht der Baum einem
/// neuen, keine Kachel bleibt gemittelt, und das Manifest kennt jede neue
/// Kachel. Gesagt wird es einmal, und ein Update ohne Änderung sagt nicht
/// „nichts zu zeichnen“: Für das Plugin hiesse das, dass nichts geschah.
#[test]
fn gemittelter_baum_von_oben_wird_ganz_umgebaut() {
    let args = ["--scale", "8", "--camera", "top-north", "--manifest"];
    let update: Vec<&str> = args
        .iter()
        .copied()
        .chain(["--update", "--progress", "json"])
        .collect();
    for weg in ["Update ohne Änderung", "Update mit Änderung", "--pyramid"] {
        let welt = tempdir();
        baue_gelaende(welt.path());
        let baum = neuer_baum("top-north-s");
        gelungen(&tiles(welt.path(), baum.path(), &args));
        wie_frueher_gemittelt(baum.path());
        let ausgabe = match weg {
            "--pyramid" => cli(&[
                OsStr::new("--pyramid"),
                baum.path().as_ref(),
                OsStr::new("--manifest"),
            ]),
            "Update mit Änderung" => {
                baue_aenderungen(welt.path());
                tiles(welt.path(), baum.path(), &update)
            }
            _ => tiles(welt.path(), baum.path(), &update),
        };
        gelungen(&ausgabe);
        let log = String::from_utf8_lossy(&ausgabe.stdout);
        assert_eq!(log.matches("Verkleinern:").count(), 1, "{weg}: {log}");
        assert!(!log.contains("nichts zu zeichnen"), "{weg}: {log}");
        if weg == "Update ohne Änderung" {
            // Das Plugin sieht den Umbau: je Stufe eine Zeile, am Ende die
            // neuen Kacheln.
            let json: Vec<serde_json::Value> = log
                .lines()
                .filter_map(|z| serde_json::from_str(z).ok())
                .collect();
            let stufen = json.iter().filter(|j| j["phase"] == "pyramid").count();
            assert_eq!(stufen as u32, max_zoom(baum.path()), "{log}");
            let fertig = json.iter().find(|j| j["phase"] == "done").unwrap();
            assert!(fertig["tiles"].as_u64().unwrap() > 0, "{log}");
        }
        assert_eq!(manifest(baum.path()), manifest_soll(baum.path()), "{weg}");
        let neu = neuer_baum("top-north-s");
        gelungen(&tiles(welt.path(), neu.path(), &args));
        gleiche_baeume(baum.path(), neu.path(), weg);
    }
}

/// Streifen in x aus zwei Farben: Welchen Platz aus 2 × 2 eine Stufe nimmt,
/// ändert ab der dritten Stufe über der gerenderten das Bild.
fn streifen(x: i32, y: i32, _z: i32) -> &'static str {
    match (y, x.rem_euclid(2)) {
        (0..=2, 0) => "minecraft:einfarbig",
        (0..=2, _) => "minecraft:blauwuerfel",
        _ => "minecraft:air",
    }
}

/// Umstellen wie in `gemittelter_baum_von_oben_wird_ganz_umgebaut`, mit
/// einer nativen Stufe und mit `--prune`, über Streifen, an denen jeder
/// Platz in 2 × 2 zählt. `--pyramid` baut nur die Stufen über der nativen um;
/// die native behält ihre Kacheln samt Zeit. Ein Lauf mit `--prune` über die
/// Welt ohne den fernen Chunk baut auch die Vorfahren seiner Kacheln mit dem
/// nächsten Pixel. Beide Bäume gleichen danach einem neuen.
#[test]
fn umstellen_mit_nativer_stufe_und_prune() {
    let nah: Vec<(i32, i32)> = (0..=2).flat_map(|x| (0..=2).map(move |z| (x, z))).collect();
    let mit_fern: Vec<(i32, i32)> = nah.iter().copied().chain([(6, 6)]).collect();
    let (alt, neu) = (tempdir(), tempdir());
    common::write_world(alt.path(), &mit_fern, streifen);
    common::write_world(neu.path(), &nah, streifen);
    let args = [
        "--scale",
        "8",
        "--camera",
        "top-north",
        "--native-levels",
        "1",
    ];

    let baum = neuer_baum("top-north-s");
    gelungen(&tiles(alt.path(), baum.path(), &args));
    wie_frueher_gemittelt(baum.path());
    let nativ = max_zoom(baum.path()) - 1;
    let zeiten = |b: &Path| -> BTreeMap<TileId, SystemTime> {
        kacheln(b, nativ)
            .into_iter()
            .map(|(tile, pfad)| (tile, zeit_von(&pfad)))
            .collect()
    };
    let vorher = zeiten(baum.path());
    assert!(!vorher.is_empty());
    gelungen(&pyramide(baum.path()));
    assert_eq!(zeiten(baum.path()), vorher, "native Stufe neu geschrieben");
    let soll = neuer_baum("top-north-s");
    gelungen(&tiles(alt.path(), soll.path(), &args));
    gleiche_baeume(baum.path(), soll.path(), "--pyramid mit nativer Stufe");

    let baum = neuer_baum("top-north-s");
    gelungen(&tiles(alt.path(), baum.path(), &args));
    wie_frueher_gemittelt(baum.path());
    let mit_prune: Vec<&str> = args.iter().copied().chain(["--prune"]).collect();
    gelungen(&tiles(neu.path(), baum.path(), &mit_prune));
    let soll = neuer_baum("top-north-s");
    gelungen(&tiles(neu.path(), soll.path(), &args));
    gleiche_baeume(baum.path(), soll.path(), "--prune");
}

/// Umstellen in einem Teillauf mit nativer Stufe: Das Update ändert nur den
/// fernen Chunk (20, 20), und doch baut es jede Kachel der Pyramide über der
/// nativen Stufe neu, auch über dem Chunk (0, 0), der blieb. Dafür hebt es
/// die Basis auf die gröbste native Stufe. Danach gleicht der Baum einem
/// neuen.
#[test]
fn umstellen_im_update_mit_nativer_stufe() {
    let welt = tempdir();
    let chunks = [(0, 0), (20, 20)];
    let schreibe = |block: fn(i32, i32, i32) -> &'static str, fern: u32| {
        common::write_world(welt.path(), &chunks, block);
        common::setze_stempel(welt.path(), 0, 0, 1);
        common::setze_stempel(welt.path(), 20, 20, fern);
    };
    schreibe(streifen, 1);
    let args = [
        "--scale",
        "8",
        "--camera",
        "top-north",
        "--native-levels",
        "1",
    ];
    let baum = neuer_baum("top-north-s");
    gelungen(&tiles(welt.path(), baum.path(), &args));
    wie_frueher_gemittelt(baum.path());
    schreibe(streifen_mit_platte, 2);
    let update: Vec<&str> = args.iter().copied().chain(["--update"]).collect();
    let ausgabe = tiles(welt.path(), baum.path(), &update);
    let log = String::from_utf8_lossy(&gelungen(&ausgabe).stdout).into_owned();
    assert!(log.contains("Update:     1 Chunks geändert"), "{log}");
    let neu = neuer_baum("top-north-s");
    gelungen(&tiles(welt.path(), neu.path(), &args));
    gleiche_baeume(baum.path(), neu.path(), "Update mit nativer Stufe");
}

/// [`streifen`] mit einer Platte im Chunk (20, 20).
fn streifen_mit_platte(x: i32, y: i32, z: i32) -> &'static str {
    match (x, y, z) {
        (320..=335, 3, 320..=335) => "minecraft:einfarbig",
        _ => streifen(x, y, z),
    }
}

/// Macht aus einem Baum aus `top-north` einen wie aus einem älteren Stand: jede
/// Stufe der Pyramide gemittelt, über den nativen, ohne `downscale` in
/// `map.json`.
fn wie_frueher_gemittelt(dir: &Path) {
    let karte = dir.join("map.json");
    let mut info: serde_json::Value =
        serde_json::from_str(&std::fs::read_to_string(&karte).unwrap()).unwrap();
    let unten = max_zoom(dir) - info["nativeLevels"].as_u64().unwrap() as u32;
    let vorher = schnappschuss(dir);
    for z in (0..unten).rev() {
        let kinder = kacheln(dir, z + 1);
        for parent in kacheln(dir, z).into_keys() {
            let teile: Vec<(TileId, RgbaImage)> = parent
                .children()
                .into_iter()
                .filter_map(|kind| Some((kind, bild(kinder.get(&kind)?))))
                .collect();
            let gemittelt = pyramid::merge(parent, &teile, Verkleinern::Mitteln, 1);
            setze(dir, z, parent, &gemittelt);
        }
    }
    assert_eq!(info["downscale"], "nearest");
    info.as_object_mut().unwrap().remove("downscale");
    std::fs::write(&karte, serde_json::to_string_pretty(&info).unwrap()).unwrap();
    assert!(
        schnappschuss(dir) != vorher,
        "gemittelt gleich dem nächsten Pixel"
    );
}

/// Vergleicht zwei Bäume wie `schnappschuss` und nennt, welche Dateien
/// fehlen, dazukommen oder sich unterscheiden.
fn gleiche_baeume(ist: &Path, soll: &Path, was: &str) {
    let (ist, soll) = (schnappschuss(ist), schnappschuss(soll));
    let anders: Vec<&String> = ist
        .keys()
        .chain(soll.keys())
        .filter(|k| ist.get(*k) != soll.get(*k))
        .collect();
    assert!(anders.is_empty(), "{was}: {anders:?}");
}

/// Die Welt der Tests zu `--update`: das Gelände in vier Chunks, einer weit
/// draussen, acht Sections hoch, mit einem Dach bei y = 20 über der Grenze
/// der Chunks (0, 0) und (1, 0). Die Welt danach hat in (0, 0) und (1, 0)
/// je einen Turm bis y = 119 und dazu Änderungen, die weit reichen:
/// - Leuchtstein unter dem Dach in (0, 0): Sein Licht reicht unter dem Dach
///   in den Chunk (1, 0).
/// - ein Block bei y = 60 in (0, 0) über offenem Boden: Sein Schatten im
///   Himmelslicht liegt 55 Blöcke tiefer.
/// - Leuchtstein bei y = 12 in (0, 1): Er hellt die Seite des Dachs bei
///   y = 20 auf, über dem höchsten Block seines Chunks.
///
/// Die drei Chunks bekommen neue Stempel, dazu der ferne Chunk (28, 0)
/// ohne Änderung.
const UPDATE_CHUNKS: [(i32, i32); 4] = [(0, 0), (1, 0), (0, 1), (28, 0)];

/// Die Chunks, die sich ändern.
const GEAENDERT: [(i32, i32); 3] = [(0, 0), (1, 0), (0, 1)];

fn mit_dach(x: i32, y: i32, z: i32) -> &'static str {
    if y == 20 && (8..28).contains(&x) && (0..16).contains(&z) {
        "minecraft:einfarbig"
    } else {
        gelaende(x, y, z)
    }
}

fn mit_aenderungen(x: i32, y: i32, z: i32) -> &'static str {
    match (x, y, z) {
        (5, ..120, 5) | (30, ..120, 12) | (2, 60, 12) => "minecraft:einfarbig",
        (14, 8, 8) | (8, 12, 17) => "minecraft:glowstone",
        _ => mit_dach(x, y, z),
    }
}

/// Schreibt die Welt mit diesen Blöcken und setzt den Stempel der Chunks
/// in `neu`.
fn baue_update_welt(
    welt: &Path,
    block: fn(i32, i32, i32) -> &'static str,
    neu: &[(i32, i32)],
    zeit: u32,
) {
    common::write_world_sections(welt, &UPDATE_CHUNKS, 0..=7, block, |_, _| None);
    for &(cx, cz) in neu {
        common::setze_stempel(welt, cx, cz, zeit);
    }
}

/// Die Welt vor den Änderungen.
fn baue_gelaende(welt: &Path) {
    baue_update_welt(welt, mit_dach, &[], 1);
}

/// Die Welt nach den Änderungen, mit den neuen Stempeln.
fn baue_aenderungen(welt: &Path) {
    baue_update_welt(welt, mit_aenderungen, &UPDATE_CHUNKS, 2);
}

/// Ein Update gleicht Byte für Byte einem vollen Lauf über dieselbe Welt,
/// auf jeder Stufe, mit den Höhen und `map.json`. Es schreibt nur Kacheln
/// im Gebiet der Änderung: Die Basiskacheln des fernen Chunks behalten ihre
/// alte Zeit. Ein Chunk mit neuem Stempel und gleichem Inhalt ist keine
/// Änderung, und ein zweites Update ohne Änderung zeichnet nichts. Danach
/// verschwindet alles wieder, die Türme auch über der Höhe des Geländes.
/// Bei scale 16 mit nativen Stufen, bei 12 ohne, mit Cinematic dazu die
/// langen Schatten der Türme, und von oben mit dem nächsten Pixel. Je mit
/// zusammengelegten Farben, `good`, und verlustfrei, `maximal_compact`.
#[test]
fn update_gleicht_einem_vollen_lauf() {
    for stufe in ["good", "maximal_compact"] {
        update_gleicht_einem_vollen_lauf_mit(stufe);
    }
}

/// [`update_gleicht_einem_vollen_lauf`] mit dieser Stufe.
fn update_gleicht_einem_vollen_lauf_mit(stufe: &str) {
    for fall in [
        &["--scale", "16"][..],
        &["--scale", "12"],
        &["--scale", "16", "--cinematic"],
        &["--scale", "12", "--cinematic"],
        &["--scale", "8", "--camera", "top-north"],
    ] {
        let extra: Vec<&str> = fall.iter().copied().chain(["--quality", stufe]).collect();
        let extra = &extra[..];
        let welt = tempdir();
        baue_gelaende(welt.path());
        let name = baum_name(extra);
        let baum = neuer_baum(&name);
        gelungen(&tiles(welt.path(), baum.path(), extra));
        altern(baum.path());
        let basis = max_zoom(baum.path());
        let damals = zeit_von(kacheln(baum.path(), basis).values().next().unwrap());

        baue_aenderungen(welt.path());
        let update: Vec<&str> = extra.iter().copied().chain(["--update"]).collect();
        let ausgabe = tiles(welt.path(), baum.path(), &update);
        gelungen(&ausgabe);
        let log = String::from_utf8_lossy(&ausgabe.stdout);
        assert!(
            log.contains("Update:     3 Chunks geändert"),
            "{extra:?}: {log}"
        );
        assert!(log.contains("Stand:      4 Chunks ->"), "{extra:?}: {log}");

        let voll = neuer_baum(&name);
        gelungen(&tiles(welt.path(), voll.path(), extra));
        gleiche_baeume(baum.path(), voll.path(), &format!("{extra:?}"));

        if !extra.contains(&"--cinematic") {
            let fern = tempdir();
            common::write_world_sections(fern.path(), &[(28, 0)], 0..=7, mit_dach, |_, _| None);
            let nur_fern = neuer_baum(&name);
            gelungen(&tiles(fern.path(), nur_fern.path(), extra));
            let alle = kacheln(baum.path(), basis);
            let fern_kacheln: Vec<TileId> = kacheln(nur_fern.path(), basis).into_keys().collect();
            assert!(!fern_kacheln.is_empty(), "{extra:?}");
            for tile in &fern_kacheln {
                assert_eq!(
                    zeit_von(&alle[tile]),
                    damals,
                    "{extra:?}: {tile:?} neu geschrieben"
                );
            }
            assert!(
                alle.values().any(|pfad| zeit_von(pfad) != damals),
                "{extra:?}: nichts geschrieben"
            );
        }

        let ausgabe = tiles(welt.path(), baum.path(), &update);
        gelungen(&ausgabe);
        let log = String::from_utf8_lossy(&ausgabe.stdout);
        assert!(log.contains("nichts zu zeichnen"), "{extra:?}: {log}");
        gleiche_baeume(baum.path(), voll.path(), &format!("{extra:?}"));

        baue_update_welt(welt.path(), mit_dach, &GEAENDERT, 3);
        gelungen(&tiles(welt.path(), baum.path(), &update));
        let ohne = neuer_baum(&name);
        gelungen(&tiles(welt.path(), ohne.path(), extra));
        gleiche_baeume(baum.path(), ohne.path(), &format!("{extra:?}: abgerissen"));
    }
}

/// Ein Update ohne Änderung schreibt `stand.bin` nicht neu und öffnet keine
/// Grafikkarte: Der Stand behält Bytes und Zeit, und das Log nennt keine
/// Karte. Was ein abgebrochener Lauf hinterliess, räumt es trotzdem weg.
/// Ein neuer Stempel ohne neuen Inhalt ist keine Änderung zum Zeichnen,
/// aber eine am Stand: Den schreibt das Update dann.
/// Siehe docs/benutzung/updates.md, „Der Stand“.
#[test]
fn update_ohne_aenderung_schreibt_den_stand_nicht() {
    let welt = tempdir();
    baue_gelaende(welt.path());
    let baum = neuer_baum("2x1-se");
    let extra = ["--scale", "16"];
    let update = ["--scale", "16", "--update"];
    let log = String::from_utf8_lossy(&gelungen(&export(welt.path(), baum.path(), &extra)).stdout)
        .into_owned();
    assert_eq!(log.matches("GPU:").count(), 1, "{log}");
    let stand = baum.path().join("stand.bin");
    let damals = SystemTime::now() - Duration::from_secs(3600);
    setze_zeit(&stand, damals);
    let bytes = std::fs::read(&stand).unwrap();
    // Ein abgebrochenes Update liess seinen Stand liegen.
    std::fs::copy(&stand, baum.path().join("stand-neu.bin")).unwrap();

    let log = String::from_utf8_lossy(&gelungen(&export(welt.path(), baum.path(), &update)).stdout)
        .into_owned();
    assert!(log.contains("Update:     nichts zu zeichnen"), "{log}");
    assert!(log.contains("Stand:      unverändert"), "{log}");
    assert!(!log.contains("GPU:"), "{log}");
    assert_eq!(zeit_von(&stand), damals);
    assert_eq!(std::fs::read(&stand).unwrap(), bytes);
    assert!(!baum.path().join("stand-neu.bin").exists());

    common::setze_stempel(welt.path(), 0, 0, 7);
    let log = String::from_utf8_lossy(&gelungen(&export(welt.path(), baum.path(), &update)).stdout)
        .into_owned();
    assert!(log.contains("Update:     nichts zu zeichnen"), "{log}");
    assert!(log.contains("Stand:      4 Chunks ->"), "{log}");
    assert_ne!(std::fs::read(&stand).unwrap(), bytes);
    assert_ne!(zeit_von(&stand), damals);
}

/// Eine Reihe aus acht Chunks und der ferne Chunk (28, 0).
const REIHE: [(i32, i32); 9] = [
    (0, 0),
    (1, 0),
    (2, 0),
    (3, 0),
    (4, 0),
    (5, 0),
    (6, 0),
    (7, 0),
    (28, 0),
];

/// Das Gelände mit einem Leuchtstein mitten in der Reihe, im Chunk (4, 0).
fn reihe_mit_block(x: i32, y: i32, z: i32) -> &'static str {
    match (x, y, z) {
        (67, 9, 3) => "minecraft:glowstone",
        _ => gelaende(x, y, z),
    }
}

/// Dasselbe ohne den fernen Chunk: Er ist fertig, aber leer.
fn reihe_ohne_fernen(x: i32, y: i32, z: i32) -> &'static str {
    if x >= 28 * 16 {
        "minecraft:air"
    } else {
        reihe_mit_block(x, y, z)
    }
}

/// Ein Update liest die Basis nur in seinem Gebiet und führt die Grenzen
/// in `map.json` fort, die Zeile `Karte:` sagt es; es kennt dann weniger
/// Basiskacheln als der volle Lauf. Eine Elternkachel am Rand des Gebiets
/// hat Kinder ausserhalb, die dastehen. Wird der ferne Chunk (28, 0) leer,
/// verschwinden Kacheln am Rand: Dann liest es die Basis ganz, und die
/// Grenzen schrumpfen. Kommt er wieder, wachsen sie mit den neuen Kacheln.
/// Nach jedem Schritt gleicht der Baum samt `map.json` einem vollen Lauf,
/// mit nativen Stufen bei scale 16 und ohne bei 12.
/// Siehe docs/benutzung/updates.md, „Die Liste der Basis“.
#[test]
fn update_liest_die_basis_nur_im_gebiet() {
    let grenzen = |baum: &Path| {
        let text = std::fs::read_to_string(baum.join("map.json")).unwrap();
        serde_json::from_str::<serde_json::Value>(&text).unwrap()["bounds"].clone()
    };
    let basiskacheln = |log: &str| -> usize {
        log.lines()
            .find_map(|z| z.strip_prefix("Karte:      Zoom "))
            .and_then(|z| z.split(", ").nth(1)?.split(' ').next()?.parse().ok())
            .unwrap_or_else(|| panic!("Zeile Karte: {log}"))
    };
    let baue = |welt: &Path, block: fn(i32, i32, i32) -> &'static str, zeit: u32| {
        common::write_world_sections(welt, &REIHE, 0..=7, block, |_, _| None);
        for (cx, cz) in [(4, 0), (28, 0)] {
            common::setze_stempel(welt, cx, cz, zeit);
        }
    };
    type Schritt = (&'static str, fn(i32, i32, i32) -> &'static str, bool);
    let schritte: [Schritt; 3] = [
        ("ein Block", reihe_mit_block, true),
        ("ferner Chunk leer", reihe_ohne_fernen, false),
        ("ferner Chunk wieder da", reihe_mit_block, true),
    ];
    for scale in ["16", "12"] {
        let welt = tempdir();
        baue(welt.path(), gelaende, 1);
        let baum = neuer_baum("2x1-se");
        let extra = ["--scale", scale];
        gelungen(&export(welt.path(), baum.path(), &extra));
        let vorher = grenzen(baum.path());
        for (i, (was, block, im_gebiet)) in schritte.into_iter().enumerate() {
            let was = format!("scale {scale}, {was}");
            baue(welt.path(), block, i as u32 + 2);
            let log = String::from_utf8_lossy(
                &gelungen(&export(
                    welt.path(),
                    baum.path(),
                    &["--scale", scale, "--update"],
                ))
                .stdout,
            )
            .into_owned();
            assert_eq!(
                log.contains(" Basiskacheln im Gebiet,"),
                im_gebiet,
                "{was}: {log}"
            );
            let voll = neuer_baum("2x1-se");
            let voller_lauf = String::from_utf8_lossy(
                &gelungen(&export(welt.path(), voll.path(), &extra)).stdout,
            )
            .into_owned();
            gleiche_baeume(baum.path(), voll.path(), &was);
            assert_eq!(
                basiskacheln(&log) < basiskacheln(&voller_lauf),
                im_gebiet,
                "{was}: {log}"
            );
            assert_eq!(grenzen(baum.path()) == vorher, im_gebiet, "{was}: Grenzen");
        }
    }
}

/// Die Welt nach dem Gelände mit einem Leuchtstein mehr im Chunk (0, 0).
fn mit_einem_block(x: i32, y: i32, z: i32) -> &'static str {
    match (x, y, z) {
        (3, 9, 3) => "minecraft:glowstone",
        _ => mit_dach(x, y, z),
    }
}

/// Die Welt mit einem Block im Chunk (0, 0), dessen Modell um einen Punkt
/// 24 Blöcke ausserhalb um 22,5° gedreht ist und so rund 10 Würfel weit
/// ragt, vor und nach den Änderungen.
fn mit_weitem_modell(x: i32, y: i32, z: i32) -> &'static str {
    match (x, y, z) {
        (6, 21, 6) => "minecraft:weit",
        _ => mit_dach(x, y, z),
    }
}

fn mit_weitem_modell_und_aenderungen(x: i32, y: i32, z: i32) -> &'static str {
    match (x, y, z) {
        (6, 21, 6) => "minecraft:weit",
        _ => mit_aenderungen(x, y, z),
    }
}

/// Ragt ein Modell weiter als 7 Würfel, zeichnet ein Update mit Cinematic
/// im Rechteck um die Strahlen zur Sonne statt am Weg des Schattens, liest
/// die Welt dafür noch einmal und sagt es. Danach gleicht der Baum einem
/// vollen Lauf.
/// Siehe docs/benutzung/updates.md, „Der Weg des Schattens“.
#[test]
fn update_mit_weit_ragendem_modell_nimmt_das_rechteck() {
    let welt = tempdir();
    baue_update_welt(welt.path(), mit_weitem_modell, &[], 1);
    let extra = ["--scale", "16", "--cinematic"];
    let baum = neuer_baum(&baum_name(&extra));
    gelungen(&tiles(welt.path(), baum.path(), &extra));
    baue_update_welt(
        welt.path(),
        mit_weitem_modell_und_aenderungen,
        &UPDATE_CHUNKS,
        2,
    );
    let update = [&extra[..], &["--update"]].concat();
    let log = String::from_utf8_lossy(&gelungen(&tiles(welt.path(), baum.path(), &update)).stdout)
        .into_owned();
    assert!(log.contains("Würfel weit, mehr als 7"), "{log}");
    let voll = neuer_baum(&baum_name(&extra));
    gelungen(&tiles(welt.path(), voll.path(), &extra));
    gleiche_baeume(baum.path(), voll.path(), "weit ragendes Modell");
}

/// Ein Lauf mit dem Testhaken `HEROIC_ABBRUCH`, siehe
/// docs/entwicklung/tests.md, „Testhaken“.
fn update_mit_abbruch(welt: &Path, baum: &Path, extra: &[&str], wann: &str) -> Output {
    Command::new(env!("CARGO_BIN_EXE_heroic-map-renderer"))
        .arg("--world")
        .arg(welt)
        .arg("--assets")
        .arg(assets_ref())
        .arg("--tiles")
        .arg(wurzel_von(baum, extra))
        .args(extra)
        .env("HEROIC_ABBRUCH", wann)
        .output()
        .expect("heroic-map-renderer starten")
}

/// Ein Update baut die Pyramide nur über Kindern ohne Treffer im Hash: Nach
/// einem Block mehr meldet es Kacheln mit gleichen Pixeln, über denen es
/// keine Eltern baut, und gleicht danach einem vollen Lauf.
/// Siehe docs/entscheidungen/0124-pyramide-nur-ueber-neuen-kindern.md.
#[test]
fn update_baut_eltern_nur_ueber_neuen_kindern() {
    let welt = tempdir();
    baue_gelaende(welt.path());
    let baum = neuer_baum("2x1-se");
    let extra = ["--scale", "16"];
    gelungen(&export(welt.path(), baum.path(), &extra));
    baue_update_welt(welt.path(), mit_einem_block, &[(0, 0)], 2);
    let log = String::from_utf8_lossy(
        &gelungen(&export(
            welt.path(),
            baum.path(),
            &["--scale", "16", "--update"],
        ))
        .stdout,
    )
    .into_owned();
    assert!(log.contains("Update:     1 Chunks geändert"), "{log}");
    assert!(
        log.contains("Kacheln mit gleichen Pixeln nicht neu gebaut"),
        "{log}"
    );
    let voll = neuer_baum("2x1-se");
    gelungen(&export(welt.path(), voll.path(), &extra));
    gleiche_baeume(baum.path(), voll.path(), "ein Block mehr");
}

/// Bricht ein Update ab, mitten in der Basis nach neuen Kacheln oder nach
/// der Basis vor der Pyramide, baut das nächste die Eltern über den Kindern,
/// die der abgebrochene schrieb, auch wenn sie jetzt dieselben Pixel zeigen:
/// Ihre Einträge im Hash gelten nicht mehr. Ebenso mit `--resume` über
/// Kindern, die es liegen lässt: Der abgebrochene Lauf begann vor einer
/// Stunde, seine neuen Kacheln bis auf die jüngste sind eine halbe alt, also
/// seit seinem Stand geschrieben und älter als die zwei Minuten vor der
/// jüngsten.
/// Danach gleicht der Baum einem vollen Lauf. Ein Thread, damit der Abbruch
/// immer dieselben Kacheln trifft.
/// Siehe docs/entscheidungen/0124-pyramide-nur-ueber-neuen-kindern.md.
#[test]
fn update_nach_abbruch_gleicht_einem_vollen_lauf() {
    for (wann, resume) in [
        ("basis-1", false),
        ("vor-pyramide", false),
        ("basis-9", true),
        ("vor-pyramide", true),
    ] {
        let welt = tempdir();
        baue_gelaende(welt.path());
        let baum = neuer_baum("2x1-se");
        let extra = ["--scale", "16"];
        gelungen(&export(welt.path(), baum.path(), &extra));
        baue_aenderungen(welt.path());
        let update = ["--scale", "16", "--update", "--threads", "1"];
        let z = max_zoom(baum.path());
        let vorher: BTreeMap<TileId, SystemTime> = kacheln(baum.path(), z)
            .iter()
            .map(|(tile, pfad)| (*tile, zeit_von(pfad)))
            .collect();
        let abbruch = update_mit_abbruch(welt.path(), baum.path(), &update, wann);
        let fehler = String::from_utf8_lossy(&abbruch.stderr);
        assert!(
            !abbruch.status.success()
                && fehler.contains("Abbruch")
                && fehler.contains("HEROIC_ABBRUCH"),
            "{wann}: {fehler}"
        );
        let mut weiter = update.to_vec();
        if resume {
            let neu: Vec<PathBuf> = kacheln(baum.path(), z)
                .into_iter()
                .filter(|(tile, pfad)| vorher.get(tile) != Some(&zeit_von(pfad)))
                .map(|(_, pfad)| pfad)
                .collect();
            assert!(neu.len() >= 2, "{wann}: {neu:?}");
            // Der abgebrochene Lauf begann vor einer Stunde und schrieb vor
            // einer halben, bis auf die jüngste Kachel.
            let damals = SystemTime::now() - Duration::from_secs(3600);
            setze_zeit(&baum.path().join("stand-neu.bin"), damals);
            for pfad in &neu[1..] {
                setze_zeit(pfad, damals + Duration::from_secs(1800));
            }
            weiter.push("--resume");
        }
        let log =
            String::from_utf8_lossy(&gelungen(&export(welt.path(), baum.path(), &weiter)).stdout)
                .into_owned();
        if resume {
            let liegen: usize = log
                .lines()
                .find_map(|z| {
                    z.trim()
                        .strip_suffix(" vorhandene Kacheln übersprungen (--resume)")
                })
                .and_then(|n| n.parse().ok())
                .expect("Zeile zu --resume");
            assert!(liegen > 0, "{wann}: {log}");
        }
        let voll = neuer_baum("2x1-se");
        gelungen(&export(welt.path(), voll.path(), &extra));
        gleiche_baeume(
            baum.path(),
            voll.path(),
            &format!("{wann}, --resume {resume}"),
        );
    }
}

/// Leert ein Lauf Basiskacheln, die Spitzen der Türme, oder den Rest der
/// Schicht des Reliefs und bricht vor der Pyramide ab, stehen sie
/// durchsichtig da (`verblasse`). `--resume` behält keine davon, auch wenn
/// sie seit dem angefangenen Stand und mehr als zwei Minuten vor der
/// jüngsten Kachel geschrieben sind, und auch nach einem zweiten Abbruch:
/// Danach gleicht der Baum einem Lauf in einem Stück. Als Update und als
/// voller Lauf, ein Thread.
/// Siehe docs/benutzung/kacheln.md, „Wann entfernt wird“.
#[test]
fn resume_behaelt_keine_durchsichtigen_kacheln() {
    type Bloecke = fn(i32, i32, i32) -> &'static str;
    /// Welt vorher und nachher, Schalter, Name des Baums, Art des Laufs.
    type Fall<'a> = (Bloecke, Bloecke, &'a [&'a str], &'a str, &'a [&'a str]);
    let durchsichtig = encode_webp(&RgbaImage::new(TILE, TILE), Packen::Schnell).unwrap();
    let iso = ["--scale", "16"];
    let relief = ["--camera", "top-north", "--scale", "8", "--relief", "slope"];
    let faelle: [Fall; 3] = [
        (mit_aenderungen, mit_dach, &iso, "2x1-se", &["--update"]),
        (mit_aenderungen, mit_dach, &iso, "2x1-se", &[]),
        (
            hell_am_hang,
            mit_aenderungen,
            &relief,
            "top-north-s",
            &["--update"],
        ),
    ];
    for (vorher, nachher, extra, name, lauf) in faelle {
        let was = format!("{name} {lauf:?}");
        let welt = tempdir();
        baue_update_welt(welt.path(), vorher, &[], 1);
        let baum = neuer_baum(name);
        gelungen(&export(welt.path(), baum.path(), extra));
        baue_update_welt(welt.path(), nachher, &UPDATE_CHUNKS, 2);
        let z = max_zoom(baum.path());
        let rest = baum.path().join("relief/rest");
        let mut weiter = [extra, lauf, &["--threads", "1"][..]].concat();
        let leer = |pfad: &Path| pfad.is_file() && std::fs::read(pfad).unwrap() == durchsichtig;
        // Was vor dem ersten Abbruch dastand, ist eine Stunde alt.
        altern(baum.path());
        for abbruch in 0..2 {
            let beginn = SystemTime::now();
            let ausgabe = update_mit_abbruch(welt.path(), baum.path(), &weiter, "vor-pyramide");
            assert!(!ausgabe.status.success(), "{was}, Abbruch {abbruch}");
            // Der abgebrochene Lauf begann vor einer Stunde und schrieb vor
            // einer halben. Die jüngste Kachel ist eine, unter der nichts
            // verblasst ist: Nur was in den zwei Minuten vor ihr liegt, ist
            // frisch.
            let damals = SystemTime::now() - Duration::from_secs(3600);
            setze_zeit(&baum.path().join("stand-neu.bin"), damals);
            let basis = kacheln(baum.path(), z);
            for pfad in basis.values().filter(|pfad| zeit_von(pfad) >= beginn) {
                setze_zeit(pfad, damals + Duration::from_secs(1800));
            }
            let verblasst = |(tile, pfad): &(&TileId, &PathBuf)| {
                leer(pfad) || leer(&kachel_pfad(&rest, z, **tile))
            };
            assert!(
                basis.iter().any(|k| verblasst(&k)),
                "{was}, Abbruch {abbruch}: nichts verblasst"
            );
            let (_, juengste) = basis
                .iter()
                .find(|k| !verblasst(k))
                .expect("eine Kachel ohne Verblasstes");
            setze_zeit(juengste, SystemTime::now());
            if abbruch == 0 {
                weiter.push("--resume");
            }
        }
        gelungen(&export(welt.path(), baum.path(), &weiter));
        let voll = neuer_baum(name);
        gelungen(&export(welt.path(), voll.path(), extra));
        gleiche_baeume(baum.path(), voll.path(), &was);
    }
}

/// Entfernt ein Update den einzigen Inhalt von Basiskacheln, die Spitzen
/// der Türme über dem Gelände, baut es deren Eltern neu, auch wenn ihre
/// Geschwister Treffer haben: Danach gleicht der Baum einem vollen Lauf, auch
/// in den Eltern.
/// Siehe docs/entscheidungen/0124-pyramide-nur-ueber-neuen-kindern.md.
#[test]
fn update_baut_die_eltern_entfernter_kinder() {
    let welt = tempdir();
    baue_aenderungen(welt.path());
    let baum = neuer_baum("2x1-se");
    let extra = ["--scale", "16"];
    gelungen(&export(welt.path(), baum.path(), &extra));
    let vorher = schnappschuss(baum.path());
    baue_update_welt(welt.path(), mit_dach, &GEAENDERT, 3);
    let log = String::from_utf8_lossy(
        &gelungen(&export(
            welt.path(),
            baum.path(),
            &["--scale", "16", "--update"],
        ))
        .stdout,
    )
    .into_owned();
    let leer: usize = log
        .lines()
        .find_map(|z| z.strip_prefix("Kacheln:    "))
        .and_then(|z| {
            z.split(", ")
                .find_map(|t| t.strip_suffix(" leer")?.parse().ok())
        })
        .expect("Zeile Kacheln");
    assert!(leer > 0, "{log}");
    let voll = neuer_baum("2x1-se");
    gelungen(&export(welt.path(), voll.path(), &extra));
    gleiche_baeume(baum.path(), voll.path(), "Türme entfernt");
    let z = max_zoom(baum.path());
    let nachher = schnappschuss(baum.path());
    assert!(
        nachher
            .iter()
            .any(|(pfad, bytes)| !pfad.starts_with(&format!("{z}/"))
                && pfad.ends_with(".webp")
                && vorher.get(pfad) != Some(bytes)),
        "keine Elternkachel geändert"
    );
}

/// Chunks in vier Regionen, zwei davon an der Grenze zwischen (0, 0) und
/// (1, 0).
const VIER_REGIONEN: [(i32, i32); 5] = [(-1, -1), (0, 0), (31, 0), (32, 0), (0, 32)];

/// Die Chunks aus [`VIER_REGIONEN`], die sich ändern, in drei Regionen.
const DREI_GEAENDERT: [(i32, i32); 3] = [(0, 0), (32, 0), (0, 32)];

/// Das Gelände mit je einem Turm bis y = 39 in den Chunks aus
/// [`DREI_GEAENDERT`].
fn mit_drei_tuermen(x: i32, y: i32, z: i32) -> &'static str {
    let chunk = (x.div_euclid(16), z.div_euclid(16));
    if DREI_GEAENDERT.contains(&chunk) && x.rem_euclid(16) == 8 && z.rem_euclid(16) == 8 && y < 40 {
        "minecraft:einfarbig"
    } else {
        gelaende(x, y, z)
    }
}

/// Schreibt die Chunks aus [`VIER_REGIONEN`] mit diesen Blöcken, Region für
/// Region.
fn baue_vier_regionen(welt: &Path, block: fn(i32, i32, i32) -> &'static str) {
    for region in [(-1, -1), (0, 0), (1, 0), (0, 1)] {
        let chunks: Vec<(i32, i32)> = VIER_REGIONEN
            .into_iter()
            .filter(|&(cx, cz)| (cx >> 5, cz >> 5) == region)
            .collect();
        common::write_world_sections(welt, &chunks, 0..=7, block, |_, _| None);
    }
}

/// Die Namen der Dateien in einem Ordner, sortiert; leer ohne den Ordner.
fn namen_in(ordner: &Path) -> Vec<String> {
    let mut namen: Vec<String> = std::fs::read_dir(ordner)
        .into_iter()
        .flatten()
        .flatten()
        .map(|e| e.file_name().into_string().unwrap())
        .collect();
    namen.sort();
    namen
}

/// Der Stand liegt je Region in `stand/`: Ein Update schreibt nur die
/// Regionen, die sich geändert haben, und der angefangene Stand hat in
/// `stand-neu/` nur sie. Bricht das Schreiben nach der Hälfte der Regionen
/// ab, vor dem Kopf, gleicht danach ein Update einem vollen Lauf, auch mit
/// `--resume`, das die übrigen Regionen aus `stand/` liest. Eine Region,
/// die weg ist, fällt aus `stand/`.
/// Siehe docs/benutzung/updates.md, „Der Stand“.
#[test]
fn stand_je_region_nach_abbruch() {
    for resume in [false, true] {
        let welt = tempdir();
        baue_vier_regionen(welt.path(), gelaende);
        let baum = neuer_baum("2x1-se");
        let extra = ["--scale", "16"];
        gelungen(&export(welt.path(), baum.path(), &extra));
        let stand = baum.path().join("stand");
        let alle = ["-1.-1.bin", "0.0.bin", "0.1.bin", "1.0.bin"];
        assert_eq!(namen_in(&stand), alle);
        let damals = SystemTime::now() - Duration::from_secs(3600);
        for name in alle {
            setze_zeit(&stand.join(name), damals);
        }
        let kopf = std::fs::read(baum.path().join("stand.bin")).unwrap();
        assert_eq!(&kopf[..13], b"HMRSTAND\x02\x00\x00\x00\x00");

        baue_vier_regionen(welt.path(), mit_drei_tuermen);
        for (cx, cz) in DREI_GEAENDERT {
            common::setze_stempel(welt.path(), cx, cz, 2);
        }
        let update = ["--scale", "16", "--update"];
        let abbruch = update_mit_abbruch(welt.path(), baum.path(), &update, "stand-haelfte");
        let fehler = String::from_utf8_lossy(&abbruch.stderr);
        assert!(
            !abbruch.status.success() && fehler.contains("Hälfte der Regionen"),
            "{fehler}"
        );
        let geaendert = ["0.0.bin", "0.1.bin", "1.0.bin"];
        assert_eq!(namen_in(&baum.path().join("stand-neu")), geaendert);
        let neu: Vec<&str> = alle
            .into_iter()
            .filter(|name| zeit_von(&stand.join(name)) != damals)
            .collect();
        assert_eq!(neu, ["0.0.bin"], "die erste Hälfte der drei");
        assert_eq!(
            std::fs::read(baum.path().join("stand.bin")).unwrap(),
            kopf,
            "der alte Kopf"
        );

        let mut weiter = update.to_vec();
        if resume {
            weiter.push("--resume");
        } else {
            // Ein neuer Lauf räumt `stand-neu/` vorher: (0, 0) gleicht jetzt
            // schon `stand/`.
            let abbruch = update_mit_abbruch(welt.path(), baum.path(), &update, "vor-pyramide");
            assert!(!abbruch.status.success());
            assert_eq!(
                namen_in(&baum.path().join("stand-neu")),
                ["0.1.bin", "1.0.bin"]
            );
        }
        gelungen(&export(welt.path(), baum.path(), &weiter));
        let voll = neuer_baum("2x1-se");
        gelungen(&export(welt.path(), voll.path(), &extra));
        gleiche_baeume(baum.path(), voll.path(), &format!("--resume {resume}"));
        assert_eq!(namen_in(&stand), alle);
        assert_eq!(zeit_von(&stand.join("-1.-1.bin")), damals, "unverändert");
        for name in geaendert {
            assert_ne!(zeit_von(&stand.join(name)), damals, "{name}");
        }
        assert!(!baum.path().join("stand-neu.bin").exists());
        assert!(!baum.path().join("stand-neu").exists());
        // Nach dem Update nennt der Stand dieselben Chunks wie der volle Lauf.
        for name in alle {
            let (ist, soll) = (
                std::fs::read(stand.join(name)).unwrap(),
                std::fs::read(voll.path().join("stand").join(name)).unwrap(),
            );
            assert!(ist == soll, "--resume {resume}: {name}");
        }
    }

    let welt = tempdir();
    baue_vier_regionen(welt.path(), gelaende);
    let baum = neuer_baum("2x1-se");
    gelungen(&export(welt.path(), baum.path(), &["--scale", "16"]));
    std::fs::remove_file(welt.path().join("region").join("r.0.1.mca")).unwrap();
    gelungen(&export(
        welt.path(),
        baum.path(),
        &["--scale", "16", "--update"],
    ));
    assert_eq!(
        namen_in(&baum.path().join("stand")),
        ["-1.-1.bin", "0.0.bin", "1.0.bin"]
    );
}

/// Ein Stand der Fassung 1, alles in `stand.bin`, gilt weiter: Ein Update
/// ohne Änderung zeichnet nichts und schreibt ihn in Fassung 2, jede Region
/// in ihre Datei. Das nächste lässt ihn, wie er ist.
/// Siehe docs/benutzung/updates.md, „Der Stand“.
#[test]
fn stand_der_fassung_1_gilt_weiter() {
    let welt = tempdir();
    baue_vier_regionen(welt.path(), gelaende);
    let baum = neuer_baum("2x1-se");
    gelungen(&export(welt.path(), baum.path(), &["--scale", "16"]));
    let kopf_pfad = baum.path().join("stand.bin");
    let kopf = std::fs::read(&kopf_pfad).unwrap();
    let ordner = baum.path().join("stand");
    let zwei = schnappschuss_des_stands(baum.path());

    // Fassung 1: der Kopf mit Fassung 1, dahinter je Region ihre Lage und je
    // Chunk die ersten 19 der 28 Bytes.
    let mut alt = kopf[..33].to_vec();
    alt[8..12].copy_from_slice(&1u32.to_le_bytes());
    for lage in kopf[33..].chunks(8) {
        alt.extend_from_slice(lage);
        let rx = i32::from_le_bytes(lage[..4].try_into().unwrap());
        let rz = i32::from_le_bytes(lage[4..].try_into().unwrap());
        let region = std::fs::read(ordner.join(format!("{rx}.{rz}.bin"))).unwrap();
        for eintrag in region[12..].chunks(28) {
            alt.extend_from_slice(&eintrag[..19]);
        }
    }
    std::fs::write(&kopf_pfad, &alt).unwrap();
    for name in namen_in(&ordner) {
        std::fs::remove_file(ordner.join(name)).unwrap();
    }
    std::fs::remove_dir(&ordner).unwrap();

    let update = ["--scale", "16", "--update"];
    let log = String::from_utf8_lossy(&gelungen(&export(welt.path(), baum.path(), &update)).stdout)
        .into_owned();
    assert!(log.contains("Update:     nichts zu zeichnen"), "{log}");
    assert!(log.contains("Stand:      "), "{log}");
    assert!(!log.contains("Stand:      unverändert"), "{log}");
    let mut erwartet = zwei.clone();
    // Der Kopf nennt jetzt ein Update. Die Tiefe kennt Fassung 1 nicht; sie
    // kommt erst wieder, wenn ein Lauf den Chunk liest.
    erwartet.get_mut("stand.bin").unwrap()[12] = 1;
    assert!(
        erwartet["stand/1.0.bin"][12..]
            .chunks(28)
            .any(|eintrag| eintrag[19] != 0x80),
        "der volle Lauf kennt die Tiefe"
    );
    for (_, daten) in erwartet
        .iter_mut()
        .filter(|(name, _)| name.starts_with("stand/"))
    {
        for eintrag in daten[12..].chunks_mut(28) {
            eintrag[19] = 0x80;
            eintrag[20..].fill(0);
        }
    }
    assert!(
        schnappschuss_des_stands(baum.path()) == erwartet,
        "Fassung 2"
    );

    let log = String::from_utf8_lossy(&gelungen(&export(welt.path(), baum.path(), &update)).stdout)
        .into_owned();
    assert!(log.contains("Stand:      unverändert"), "{log}");
}

/// `stand.bin` und die Dateien in `stand/`, je mit Inhalt.
fn schnappschuss_des_stands(baum: &Path) -> BTreeMap<String, Vec<u8>> {
    let ordner = baum.join("stand");
    namen_in(&ordner)
        .into_iter()
        .map(|name| {
            (
                format!("stand/{name}"),
                std::fs::read(ordner.join(&name)).unwrap(),
            )
        })
        .chain([(
            "stand.bin".to_string(),
            std::fs::read(baum.join("stand.bin")).unwrap(),
        )])
        .collect()
}

/// Was in der Welt der Grenze nach unten steht, [`berg`].
#[derive(Clone, Copy, Default, Debug)]
struct Berg {
    /// Ein Block Stein auf dem Berg.
    block: bool,
    /// Glas, Wasser und Laub direkt auf dem Berg, über E.
    glas: bool,
    wasser: bool,
    laub: bool,
    /// Leuchtstein unten im Schacht, unter K.
    glut: bool,
    /// Der Schacht ohne Deckel.
    offen: bool,
    /// Der Schacht auch ohne Boden: eine Spalte ohne dichten Block.
    ohne_boden: bool,
}

/// Die Welt der Grenze nach unten, 4 × 4 Chunks auf einem Boden aus Stein
/// bis y = 4:
/// - Der Chunk (1, 1) ist ein Berg aus Stein bis y = 100, E und K
///   also 100 und 6. In seiner Spalte (31, 24) steht ein Schacht von y = 5
///   bis 99 unter einem Deckel bei y = 100.
/// - Der Chunk (2, 1) daneben hat unter einem Dach von y = 20 bis 100 eine
///   Halle, die nach Osten offen ist. Unten geht der Schacht in sie auf.
fn berg(b: Berg, x: i32, y: i32, z: i32) -> &'static str {
    let im_berg = (16..32).contains(&x) && (16..32).contains(&z);
    let in_der_halle = (32..48).contains(&x) && (16..32).contains(&z);
    let schacht = (x, z) == (31, 24);
    match y {
        ..=4 if schacht && b.ohne_boden => "minecraft:air",
        ..=4 => "minecraft:stone",
        5 if schacht && b.glut => "minecraft:glowstone",
        100 if schacht && !b.offen => "minecraft:stone",
        ..=100 if schacht => "minecraft:air",
        ..=100 if im_berg => "minecraft:stone",
        20..=100 if in_der_halle => "minecraft:stone",
        101 if b.block && (x, z) == (20, 20) => "minecraft:stone",
        101 if b.glas && (x, z) == (26, 18) => "minecraft:glass_pane",
        101 if b.wasser && (x, z) == (18, 26) => "minecraft:water",
        101 if b.laub && (22..26).contains(&x) && (22..26).contains(&z) => "minecraft:oak_leaves",
        _ => "minecraft:air",
    }
}

/// Die Kacheln im Gebiet aus der Zeile `Update:`.
fn kacheln_im_gebiet(log: &str) -> usize {
    log.lines()
        .find_map(|z| z.strip_prefix("Update:     "))
        .and_then(|z| z.split(", ").nth(1)?.split(' ').next()?.parse().ok())
        .unwrap_or_else(|| panic!("Zeile Update: {log}"))
}

/// Die Grenze nach unten: Ein Update auf der Karte zeichnet erst ab
/// `min(16·K_alt, E_neu) − 16`, wenn sich unter K nichts geändert hat, und
/// gleicht danach einem vollen Lauf. Der Reihe nach:
/// 1. ein Block auf dem Berg, mit Grenze;
/// 2. bis 5. Glas, Wasser und Laub direkt über E, dann je eins weg;
/// 6. und 7. Leuchtstein unter K: ohne Grenze, sein Licht zeigt die Halle;
/// 8. der Schacht geht auf: E_neu liegt unten, das Himmelslicht fällt durch
///    ihn in die Halle des Nachbarchunks;
/// 9. der Schacht geht zu;
/// 10. und 11. eine Spalte ganz ohne dichten Block, dann der Block auf dem
///     Berg weg: ohne Grenze und mit mehr Kacheln als in 1.
///
/// Siehe docs/entscheidungen/0127-grenze-nach-unten.md.
#[test]
fn grenze_nach_unten_gleicht_einem_vollen_lauf() {
    let chunks: Vec<(i32, i32)> = (0..4).flat_map(|x| (0..4).map(move |z| (x, z))).collect();
    let baue = |welt: &Path, b: Berg, zeit: u32| {
        common::write_world_sections(
            welt,
            &chunks,
            0..=7,
            |x, y, z| berg(b, x, y, z),
            |_, _| None,
        );
        for (cx, cz) in [(1, 1), (2, 1)] {
            common::setze_stempel(welt, cx, cz, zeit);
        }
    };
    let welt = tempdir();
    let mut b = Berg::default();
    baue(welt.path(), b, 1);
    let baum = neuer_baum("2x1-se");
    let extra = ["--scale", "16"];
    gelungen(&export(welt.path(), baum.path(), &extra));
    type Schritt = (&'static str, fn(&mut Berg));
    let schritte: [Schritt; 11] = [
        ("Block", |b| b.block = true),
        ("Glas, Wasser, Laub", |b| {
            (b.glas, b.wasser, b.laub) = (true, true, true)
        }),
        ("Glas weg", |b| b.glas = false),
        ("Wasser weg", |b| b.wasser = false),
        ("Laub weg", |b| b.laub = false),
        ("Leuchtstein unter K", |b| b.glut = true),
        ("Leuchtstein weg", |b| b.glut = false),
        ("Schacht auf", |b| b.offen = true),
        ("Schacht zu", |b| b.offen = false),
        ("ohne dichten Block", |b| {
            (b.offen, b.ohne_boden) = (true, true)
        }),
        ("Block weg", |b| b.block = false),
    ];
    let mut gebiet = Vec::new();
    for (i, (was, schritt)) in schritte.into_iter().enumerate() {
        schritt(&mut b);
        baue(welt.path(), b, i as u32 + 2);
        let log = String::from_utf8_lossy(
            &gelungen(&export(
                welt.path(),
                baum.path(),
                &["--scale", "16", "--update"],
            ))
            .stdout,
        )
        .into_owned();
        gebiet.push(kacheln_im_gebiet(&log));
        let voll = neuer_baum("2x1-se");
        gelungen(&export(welt.path(), voll.path(), &extra));
        gleiche_baeume(
            baum.path(),
            voll.path(),
            &format!("{}. {was}, {b:?}", i + 1),
        );
    }
    assert!(
        gebiet[0] < gebiet[10],
        "derselbe Block mit Grenze und ohne: {gebiet:?}"
    );
}

/// Boden aus einer Lage, für die Tests des Reliefs.
fn boden(_: i32, y: i32, _: i32) -> &'static str {
    if y == 0 {
        "minecraft:einfarbig"
    } else {
        "minecraft:air"
    }
}

/// Der Boden mit einem Turm bis y = 60 in der Ecke (15, 15) des Chunks
/// (0, 0): Sein Schatten fällt 32 Blöcke diagonal nach Südosten, bis in den
/// Chunk (2, 2).
fn boden_mit_turm(x: i32, y: i32, z: i32) -> &'static str {
    if (x, z) == (15, 15) && y <= 60 {
        "minecraft:einfarbig"
    } else {
        boden(x, y, z)
    }
}

/// Mit Relief zeichnet ein Update auch, wohin der Schatten einer Änderung
/// fällt, über den Chunk daneben hinaus, und gleicht danach einem vollen
/// Lauf. Mit `slope` auch: Die Schicht trägt den Schatten. Die Schicht der
/// Kachel dort hat sich wirklich geändert, mit `shadows` auch die Kachel:
/// Bei scale 32 ist eine Kachel 8 Blöcke breit, und die Kachel (5, 5) liegt
/// ausserhalb der 16 Blöcke um den Chunk samt der Reserve von 3 Blöcken
/// für überstehende Sprites.
/// Siehe docs/benutzung/updates.md, „Wo ein Update zeichnet“.
#[test]
fn relief_update_reicht_so_weit_wie_der_schatten() {
    let chunks = [(0, 0), (1, 1), (2, 2)];
    for relief in ["slope", "shadows"] {
        let welt = tempdir();
        let baue = |block: fn(i32, i32, i32) -> &'static str, zeit: u32| {
            common::write_world_sections(welt.path(), &chunks, 0..=3, block, |_, _| None);
            common::setze_stempel(welt.path(), 0, 0, zeit);
        };
        let extra = ["--camera", "top-north", "--scale", "32", "--relief", relief];
        baue(boden, 1);
        let baum = neuer_baum("top-north-s");
        gelungen(&export(welt.path(), baum.path(), &extra));
        let vorher = schnappschuss(baum.path());

        baue(boden_mit_turm, 2);
        let update: Vec<&str> = extra.iter().copied().chain(["--update"]).collect();
        let log =
            String::from_utf8_lossy(&gelungen(&export(welt.path(), baum.path(), &update)).stdout)
                .into_owned();
        assert!(
            log.contains("Update:     1 Chunks geändert"),
            "{relief}: {log}"
        );
        let voll = neuer_baum("top-north-s");
        gelungen(&export(welt.path(), voll.path(), &extra));
        gleiche_baeume(
            baum.path(),
            voll.path(),
            &format!("--relief {relief} --update"),
        );
        let nachher = schnappschuss(voll.path());
        let fern = format!("{}/5/5.webp", max_zoom(voll.path()));
        let schicht = format!("relief/{fern}");
        assert_ne!(
            vorher.get(&schicht),
            nachher.get(&schicht),
            "{relief}: {schicht}"
        );
        assert_eq!(
            vorher.get(&fern) != nachher.get(&fern),
            relief == "shadows",
            "{relief}: {fern}"
        );
    }
}

/// Das Gelände nach den Änderungen, mit hellen Blöcken an den Hängen: Dort
/// schneidet das Relief bei 255 ab.
fn hell_am_hang(x: i32, y: i32, z: i32) -> &'static str {
    match mit_aenderungen(x, y, z) {
        "minecraft:blauwuerfel" if (x + z).rem_euclid(3) == 0 => "minecraft:shroomlight",
        block => block,
    }
}

/// Die Schicht trägt beide Reliefs: Die Kachel ohne Relief mal den Faktor
/// aus dem Code ihrer Schicht ist auf jeder Stufe die Kachel mit `slope`
/// und die mit `shadows`, Pixel für Pixel, gerechnet wie im Renderer. Beide
/// Läufe schreiben dieselben Codes, und `map.json` nennt sie. Der Rest
/// liegt genau, wo das eingebackene Relief bei 255 abschneidet, mit der
/// Farbe ohne Relief; mit ihm rechnet ein Client die Kachel ohne Relief auf
/// ±1 zurück, wie `map.json` es beschreibt.
/// Siehe docs/renderer/relief.md, „Die Schicht“.
#[test]
fn relief_schicht_ergibt_das_relief() {
    let welt = tempdir();
    baue_update_welt(welt.path(), hell_am_hang, &[], 1);
    let baum = |relief: Option<&str>| {
        let baum = neuer_baum("top-north-s");
        let mut extra = vec![
            "--quality",
            "maximal",
            "--camera",
            "top-north",
            "--scale",
            "8",
        ];
        extra.extend(
            relief
                .map(|relief| ["--relief", relief])
                .into_iter()
                .flatten(),
        );
        gelungen(&export(welt.path(), baum.path(), &extra));
        baum
    };
    let (ohne, slope, shadows) = (baum(None), baum(Some("slope")), baum(Some("shadows")));
    let info = |baum: &Path| -> serde_json::Value {
        serde_json::from_str(&std::fs::read_to_string(baum.join("map.json")).unwrap()).unwrap()
    };
    assert!(info(ohne.path()).get("reliefTiles").is_none());
    assert_eq!(info(slope.path())["reliefTiles"], "relief/{z}/{x}/{y}.webp");
    let codes_von = |baum: &Path| -> BTreeMap<String, Vec<u8>> {
        schnappschuss(baum)
            .into_iter()
            .filter(|(rel, _)| rel.starts_with("relief/") && !rel.starts_with("relief/rest/"))
            .collect()
    };
    assert!(
        dateien(ohne.path())
            .iter()
            .all(|rel| !rel.starts_with("relief/"))
    );
    assert_eq!(codes_von(slope.path()), codes_von(shadows.path()));

    let (mut kacheln_geprueft, mut geneigt, mut im_schatten) = (0, 0, 0);
    let mut geschnitten = [0, 0];
    for z in 0..=max_zoom(ohne.path()) {
        for (tile, pfad) in kacheln(ohne.path(), z) {
            let rel = format!("{z}/{}/{}.webp", tile.x, tile.y);
            let plain = image::open(&pfad).unwrap().into_rgba8();
            let codes = image::open(slope.path().join("relief").join(&rel))
                .unwrap()
                .into_rgba8();
            geneigt += codes.pixels().filter(|c| c[3] > 0 && c[0] % 9 != 4).count();
            im_schatten += codes.pixels().filter(|c| c[3] > 0 && c[0] >= 9).count();
            for (i, (schatten, baum)) in [(false, &slope), (true, &shadows)].into_iter().enumerate()
            {
                let mit = image::open(baum.path().join(&rel)).unwrap().into_rgba8();
                let rest = std::fs::metadata(baum.path().join("relief/rest").join(&rel))
                    .is_ok()
                    .then(|| {
                        image::open(baum.path().join("relief/rest").join(&rel))
                            .unwrap()
                            .into_rgba8()
                    });
                for (x, y, p) in plain.enumerate_pixels() {
                    if p[3] == 0 {
                        continue;
                    }
                    let c = codes.get_pixel(x, y)[0];
                    let n = f32::from(c % 9) - 4.0;
                    let mut faktor = (1.0f32 + 0.12 * (n / 2.0)).clamp(1.0 - 0.24, 1.0 + 0.24);
                    if schatten && c >= 9 {
                        faktor *= 0.75;
                    }
                    let roh = p.0.map(|k| (f32::from(k) * faktor).round());
                    let k = mit.get_pixel(x, y);
                    for j in 0..3 {
                        assert_eq!(
                            k[j],
                            roh[j].min(255.0) as u8,
                            "{rel} ({x}, {y}), Schatten {schatten}"
                        );
                    }
                    let abgeschnitten = roh[..3].iter().any(|&v| v > 255.0);
                    let r = rest.as_ref().map(|rest| *rest.get_pixel(x, y));
                    assert_eq!(
                        r.is_some_and(|r| r[3] == 255),
                        abgeschnitten,
                        "Rest {rel} ({x}, {y}), Schatten {schatten}"
                    );
                    geschnitten[i] += usize::from(abgeschnitten);
                    // Zurück wie im Client: der Rest, sonst durch den Faktor.
                    for j in 0..3 {
                        let zurueck = match r {
                            Some(r) if r[3] == 255 => r[j],
                            _ => (f32::from(k[j]) / faktor).round().min(255.0) as u8,
                        };
                        assert!(
                            zurueck.abs_diff(p[j]) <= 1,
                            "zurück {rel} ({x}, {y}), Schatten {schatten}"
                        );
                    }
                }
            }
            kacheln_geprueft += 1;
        }
    }
    assert!(
        kacheln_geprueft > 0 && geneigt > 0 && im_schatten > 0 && geschnitten[0] > 0,
        "{kacheln_geprueft}, {geneigt}, {im_schatten}, {geschnitten:?}"
    );
}

/// Das Relief wechselt nur ein voller Lauf. Ein Update oder ein Ausschnitt
/// mit einem anderen bricht ab und schreibt nichts. Ein voller Lauf zeichnet
/// den Baum ganz neu, auch mit `--resume`, und `map.json` nennt danach das
/// neue; ohne Relief fehlt das Feld. Zurück ohne Relief gleicht der Baum
/// wieder dem von vorher, und ein Update hat nichts zu zeichnen.
/// Siehe docs/benutzung/updates.md, „Relief wechseln“.
#[test]
fn relief_wechselt_nur_mit_vollem_lauf() {
    let welt = tempdir();
    baue_gelaende(welt.path());
    let baum = neuer_baum("top-north-s");
    let info = |baum: &Path| -> serde_json::Value {
        serde_json::from_str(&std::fs::read_to_string(baum.join("map.json")).unwrap()).unwrap()
    };
    let oben = ["--camera", "top-north", "--scale", "8"];
    let lauf = |dazu: &[&str]| {
        let extra: Vec<&str> = oben.iter().chain(dazu).copied().collect();
        export(welt.path(), baum.path(), &extra)
    };
    gelungen(&lauf(&[]));
    assert!(info(baum.path()).get("relief").is_none());
    let ohne = schnappschuss(baum.path());

    // Das Plugin erkennt den Wechsel am Satz „Das Relief wechselt nur ein
    // voller Lauf“: den Wortlaut nur zusammen mit dem Plugin ändern.
    // Siehe docs/plugin.md, „Was das Plugin vom Renderer nutzt“.
    for dazu in [
        &["--relief", "slope", "--update"][..],
        &["--relief", "slope", "--size", "64"],
    ] {
        let ausgabe = lauf(dazu);
        let meldung = String::from_utf8_lossy(&ausgabe.stderr);
        assert!(
            !ausgabe.status.success()
                && meldung.contains(
                    "gehört zu einem Baum ohne Relief, dieser Lauf zeichnet mit Relief slope"
                )
                && meldung.contains("Das Relief wechselt nur ein voller Lauf"),
            "{dazu:?}: {meldung}"
        );
        assert_eq!(schnappschuss(baum.path()), ohne, "{dazu:?}");
    }

    // Die Kacheln sind eine Stunde alt, eine zehn Minuten jünger: Ein
    // --resume ohne Wechsel behielte alle bis auf diese.
    let basis = kacheln(baum.path(), max_zoom(baum.path()));
    let damals = SystemTime::now() - Duration::from_secs(3600);
    for pfad in basis.values() {
        setze_zeit(pfad, damals);
    }
    setze_zeit(
        basis.values().next().unwrap(),
        damals + Duration::from_secs(600),
    );
    let ausgabe = lauf(&["--relief", "slope", "--resume"]);
    let log = String::from_utf8_lossy(&gelungen(&ausgabe).stdout).into_owned();
    assert!(
        log.contains("dieser Lauf zeichnet mit Relief slope und jede Kachel neu"),
        "{log}"
    );
    assert_eq!(info(baum.path())["relief"], "slope");
    let frisch = neuer_baum("top-north-s");
    let mit: Vec<&str> = oben.iter().copied().chain(["--relief", "slope"]).collect();
    gelungen(&export(welt.path(), frisch.path(), &mit));
    gleiche_baeume(
        baum.path(),
        frisch.path(),
        "--relief slope über einen Baum ohne",
    );
    assert_ne!(
        schnappschuss(baum.path()),
        ohne,
        "das Relief zeichnet nichts"
    );

    let ausgabe = lauf(&["--update"]);
    let meldung = String::from_utf8_lossy(&ausgabe.stderr);
    assert!(
        !ausgabe.status.success()
            && meldung.contains(
                "gehört zu einem Baum mit Relief slope, dieser Lauf zeichnet ohne Relief"
            )
            && meldung.contains("Das Relief wechselt nur ein voller Lauf"),
        "{meldung}"
    );
    gelungen(&lauf(&[]));
    assert_eq!(schnappschuss(baum.path()), ohne);
    let log = String::from_utf8_lossy(&gelungen(&lauf(&["--update"])).stdout).into_owned();
    assert!(log.contains("nichts zu zeichnen"), "{log}");
}

/// Ebener Boden mit einem Kreuz, einer Pflanze aus dem Paket der Tests und
/// einer hohen Pflanze aus zwei Blöcken, wie Gras und Gestrüpp, und einer
/// Stufe aus Laub drei Blöcke hoch, je wenn `laub`. Die Pflanzen stehen weit
/// genug von Rand und Stufe.
fn boden_mit_pflanzen(laub: bool) -> impl Fn(i32, i32, i32) -> &'static str {
    move |x, y, z| match (y, x, z) {
        (0, _, _) => "minecraft:einfarbig",
        (1, 3, 3) => "minecraft:kreuz",
        (1, 3, 8) => "minecraft:pflanze",
        (1, 8, 3) => "minecraft:tall_grass[half=lower]",
        (2, 8, 3) => "minecraft:tall_grass[half=upper]",
        (1..=3, 12, 12) if laub => "minecraft:oak_leaves",
        _ => "minecraft:air",
    }
}

/// Das Relief liest die Heightmap `MOTION_BLOCKING`: Pflanzen auf ebenem Boden
/// ändern keinen Pixel der Kachel und keinen Code der Schicht, mit `slope` und
/// `shadows`. Eine Stufe aus Laub, die die Heightmap zählt, ändert sie
/// weiterhin. Fehlt die Heightmap, gilt die Oberfläche, und die Pflanzen zählen
/// mit. Gezeichnet werden sie in jedem Fall.
/// Siehe docs/renderer/relief.md, „Höhen“.
#[test]
fn relief_hoehen_ohne_pflanzen() {
    let baum = |welt: &Path, relief: Option<&str>| {
        let baum = neuer_baum("top-north-s");
        let mut extra = vec!["--camera", "top-north", "--scale", "8"];
        extra.extend(
            relief
                .map(|relief| ["--relief", relief])
                .into_iter()
                .flatten(),
        );
        gelungen(&export(welt, baum.path(), &extra));
        baum
    };
    let welt_mit = |laub: bool, mit_heightmap: bool| {
        let welt = tempdir();
        if mit_heightmap {
            common::write_world_motion_blocking(
                welt.path(),
                &[(0, 0)],
                boden_mit_pflanzen(laub),
                move |x, z| if laub && (x, z) == (12, 12) { 3 } else { 0 },
            );
        } else {
            common::write_world(welt.path(), &[(0, 0)], boden_mit_pflanzen(laub));
        }
        welt
    };
    // Die Pixel der Basis, ohne Stand und Hashes.
    let basis = |baum: &Path, unter: &str| -> BTreeMap<String, Vec<u8>> {
        let z = max_zoom(baum);
        let vorn = if unter.is_empty() {
            format!("{z}/")
        } else {
            format!("{unter}/{z}/")
        };
        schnappschuss(baum)
            .into_iter()
            .filter(|(rel, _)| rel.starts_with(&vorn))
            .collect()
    };
    let nicht_vier = |baum: &Path| -> usize {
        let z = max_zoom(baum);
        kacheln(&baum.join("relief"), z)
            .values()
            .map(|pfad| bild(pfad).pixels().filter(|c| c[0] != 4).count())
            .sum()
    };

    let welt = welt_mit(false, true);
    let ohne = baum(welt.path(), None);
    let nackt = tempdir();
    common::write_world(nackt.path(), &[(0, 0)], |_, y, _| match y {
        0 => "minecraft:einfarbig",
        _ => "minecraft:air",
    });
    assert_ne!(
        basis(baum(nackt.path(), None).path(), ""),
        basis(ohne.path(), ""),
        "die Pflanzen sind gezeichnet"
    );
    for relief in ["slope", "shadows"] {
        let mit = baum(welt.path(), Some(relief));
        assert_eq!(
            basis(mit.path(), ""),
            basis(ohne.path(), ""),
            "{relief}: Pflanzen ändern keinen Pixel"
        );
        assert_eq!(nicht_vier(mit.path()), 0, "{relief}: und keinen Code");
    }

    let stufe = baum(welt_mit(true, true).path(), Some("shadows"));
    assert!(nicht_vier(stufe.path()) > 0, "die Stufe aus Laub zählt");

    let ohne_heightmap = baum(welt_mit(false, false).path(), Some("slope"));
    assert!(
        nicht_vier(ohne_heightmap.path()) > 0,
        "ohne die Heightmap die Oberfläche"
    );
}

/// Schneidet das Relief nach einer Änderung nirgends mehr ab, verschwindet
/// der Rest: Ein Update gleicht danach Byte für Byte einem vollen Lauf.
/// Siehe docs/renderer/relief.md, „Die Schicht“.
#[test]
fn relief_rest_verschwindet_mit_dem_abschneiden() {
    let welt = tempdir();
    baue_update_welt(welt.path(), hell_am_hang, &[], 1);
    let extra = ["--camera", "top-north", "--scale", "8", "--relief", "slope"];
    let rest = |baum: &Path| {
        dateien(baum)
            .into_iter()
            .filter(|rel| rel.starts_with("relief/rest/"))
            .count()
    };
    let baum = neuer_baum("top-north-s");
    gelungen(&export(welt.path(), baum.path(), &extra));
    assert!(rest(baum.path()) > 0);

    baue_update_welt(welt.path(), mit_aenderungen, &UPDATE_CHUNKS, 2);
    let update: Vec<&str> = extra.iter().copied().chain(["--update"]).collect();
    gelungen(&export(welt.path(), baum.path(), &update));
    let voll = neuer_baum("top-north-s");
    gelungen(&export(welt.path(), voll.path(), &extra));
    assert_eq!(rest(voll.path()), 0);
    gleiche_baeume(baum.path(), voll.path(), "Rest nach dem Update");
}

/// `--relief` gibt es nur von oben, genordet aus Süden, und nicht mit
/// Cinematic oder der einfarbigen Ansicht.
#[test]
fn relief_nur_von_oben_aus_sueden() {
    let welt = tempdir();
    baue_gelaende(welt.path());
    for (extra, meldung) in [
        (
            &["--relief", "slope"][..],
            "--relief gibt es nur mit --camera top-north in Richtung s",
        ),
        (
            &[
                "--camera",
                "top-north",
                "--direction",
                "w",
                "--relief",
                "slope",
            ],
            "--relief gibt es nur mit --camera top-north in Richtung s",
        ),
        (
            &["--camera", "top", "--relief", "shadows"],
            "--relief gibt es nur mit --camera top-north",
        ),
        (
            &["--camera", "top-north", "--cinematic", "--relief", "slope"],
            "--cinematic",
        ),
        (&["--flat", "--relief", "slope"], "--flat"),
        (
            &["--camera", "top-north", "--relief", "none"],
            "unbekanntes Relief none",
        ),
    ] {
        let baum = neuer_baum(&baum_name(extra));
        let ausgabe = export(welt.path(), baum.path(), extra);
        let fehler = String::from_utf8_lossy(&ausgabe.stderr);
        assert!(
            !ausgabe.status.success() && fehler.contains(meldung),
            "{extra:?}: {fehler}"
        );
        assert!(!baum.path().exists(), "{extra:?}");
    }
}

/// Das Manifest eines Baums, entpackt.
fn manifest(baum: &Path) -> String {
    let datei = std::fs::File::open(baum.join("manifest")).unwrap();
    let mut text = String::new();
    flate2::read::GzDecoder::new(datei)
        .read_to_string(&mut text)
        .unwrap();
    text
}

/// Was das Manifest nach den Dateien des Baums sein muss: je Kachel
/// `z/x/y grösse etag`, nach z, x und y aufsteigend, das ETag aus Grösse
/// und letzter Änderung in ns, hexadezimal.
/// Siehe docs/plugin.md, „Manifest“.
fn manifest_soll(baum: &Path) -> String {
    let zahlen = |ordner: &Path| -> Vec<(i32, PathBuf)> {
        std::fs::read_dir(ordner)
            .into_iter()
            .flatten()
            .flatten()
            .filter_map(|e| Some((e.file_name().to_str()?.parse().ok()?, e.path())))
            .collect()
    };
    let mut zeilen = Vec::new();
    for (z, stufe) in zahlen(baum) {
        for (x, spalte) in zahlen(&stufe) {
            for datei in std::fs::read_dir(&spalte).unwrap().flatten() {
                let name = datei.file_name().into_string().unwrap();
                let y: i32 = name.strip_suffix(".webp").unwrap().parse().unwrap();
                let meta = std::fs::metadata(datei.path()).unwrap();
                let ns = meta
                    .modified()
                    .unwrap()
                    .duration_since(SystemTime::UNIX_EPOCH)
                    .unwrap()
                    .as_nanos();
                let zeile = format!("{z}/{x}/{y} {} \"{:x}-{ns:x}\"\n", meta.len(), meta.len());
                zeilen.push(((z, x, y), zeile));
            }
        }
    }
    zeilen.sort();
    zeilen.into_iter().map(|(_, zeile)| zeile).collect()
}

/// Die Marken laufender oder abgebrochener Läufe neben dem Manifest.
fn marken(baum: &Path) -> Vec<String> {
    std::fs::read_dir(baum)
        .unwrap()
        .flatten()
        .map(|e| e.file_name().into_string().unwrap())
        .filter(|name| name.starts_with("manifest-offen-"))
        .collect()
}

/// Die Marke eines Laufs, dessen Prozess endete, ohne sie zu entfernen.
fn verwaiste_marke(baum: &Path) {
    let mut kind = Command::new(env!("CARGO_BIN_EXE_heroic-map-renderer"))
        .arg("--version")
        .stdout(Stdio::null())
        .spawn()
        .unwrap();
    let pid = kind.id();
    kind.wait().unwrap();
    std::fs::write(baum.join(format!("manifest-offen-{pid}-1")), b"").unwrap();
}

/// Das Manifest gleicht nach jedem Lauf mit `--manifest` den Kacheln des
/// Baums: nach einem vollen Lauf, nach Updates, die zeichnen und entfernen,
/// auch mit `--prune`, und nach `--pyramid`. Ein Update ohne Änderung lässt
/// es, wie es ist. Ein Update zieht nur nach, was es anfasst; nach einem
/// Abbruch liest es den Baum ganz und räumt die verwaiste Marke weg. Ein
/// Lauf ohne `--manifest`, der zeichnet, entfernt es.
/// Siehe docs/plugin.md, „Manifest“.
#[test]
fn manifest_gleicht_dem_baum() {
    let welt = tempdir();
    baue_gelaende(welt.path());
    let baum = neuer_baum("2x1-se");
    let voll = ["--scale", "16", "--manifest"];
    let update = ["--scale", "16", "--update", "--manifest"];
    let ausgabe = tiles(welt.path(), baum.path(), &voll);
    gelungen(&ausgabe);
    assert!(String::from_utf8_lossy(&ausgabe.stdout).contains("Manifest:"));
    assert_eq!(manifest(baum.path()), manifest_soll(baum.path()), "voll");
    assert!(marken(baum.path()).is_empty());

    baue_aenderungen(welt.path());
    gelungen(&tiles(welt.path(), baum.path(), &update));
    assert_eq!(manifest(baum.path()), manifest_soll(baum.path()), "Update");

    let vorher = std::fs::read(baum.path().join("manifest")).unwrap();
    let ausgabe = tiles(welt.path(), baum.path(), &update);
    let log = String::from_utf8_lossy(&ausgabe.stdout);
    assert!(
        log.contains("nichts zu zeichnen") && !log.contains("Manifest:"),
        "{log}"
    );
    assert_eq!(std::fs::read(baum.path().join("manifest")).unwrap(), vorher);

    // Die Kachel ganz rechts auf der Basis zeigt den fernen Chunk, den kein
    // Update anfasst. Ein falsches ETag dort bleibt stehen, nach einem
    // Abbruch nicht mehr.
    let soll = manifest_soll(baum.path());
    let basis = max_zoom(baum.path());
    let fern = soll
        .lines()
        .filter(|zeile| zeile.starts_with(&format!("{basis}/")))
        .max_by_key(|zeile| zeile.split('/').nth(1).unwrap().parse::<i32>().unwrap())
        .unwrap()
        .to_string();
    let falsch = format!("{} \"0-0\"", fern.rsplit_once(' ').unwrap().0);
    let schreibe_manifest = |text: &str| {
        let mut gz = flate2::write::GzEncoder::new(Vec::new(), flate2::Compression::default());
        std::io::Write::write_all(&mut gz, text.as_bytes()).unwrap();
        std::fs::write(baum.path().join("manifest"), gz.finish().unwrap()).unwrap();
    };
    schreibe_manifest(&soll.replace(&fern, &falsch));
    baue_update_welt(welt.path(), mit_dach, &GEAENDERT, 3);
    gelungen(&tiles(welt.path(), baum.path(), &update));
    let nachgezogen = manifest(baum.path());
    assert!(
        nachgezogen.contains(&falsch),
        "die ferne Kachel wurde angefasst"
    );
    assert_eq!(
        nachgezogen.replace(&falsch, &fern),
        manifest_soll(baum.path()),
        "abgerissen"
    );

    verwaiste_marke(baum.path());
    baue_update_welt(welt.path(), mit_aenderungen, &GEAENDERT, 4);
    gelungen(&tiles(welt.path(), baum.path(), &update));
    assert_eq!(
        manifest(baum.path()),
        manifest_soll(baum.path()),
        "nach Abbruch"
    );
    assert!(marken(baum.path()).is_empty());

    // Ohne den fernen Chunk entfernt ein Update mit --prune seine Kacheln,
    // auch die, die es sonst nicht anfasst.
    common::write_world_sections(welt.path(), &GEAENDERT, 0..=7, mit_aenderungen, |_, _| None);
    let lage = format!("{} ", fern.split_once(' ').unwrap().0);
    gelungen(&tiles(
        welt.path(),
        baum.path(),
        &["--scale", "16", "--update", "--prune", "--manifest"],
    ));
    let soll = manifest_soll(baum.path());
    assert!(
        !soll.lines().any(|zeile| zeile.starts_with(&lage)),
        "die ferne Kachel steht noch da"
    );
    assert_eq!(manifest(baum.path()), soll, "--prune");

    // Zeiten, die jemand am Renderer vorbei ändert, sieht erst ein Lauf,
    // der den Baum ganz liest.
    altern(baum.path());
    gelungen(&cli(&[
        OsStr::new("--pyramid"),
        baum.path().as_os_str(),
        OsStr::new("--manifest"),
    ]));
    assert_eq!(
        manifest(baum.path()),
        manifest_soll(baum.path()),
        "--pyramid"
    );

    // Ein Lauf ohne --manifest, der zeichnet, nimmt es weg.
    baue_update_welt(welt.path(), mit_dach, &GEAENDERT, 5);
    gelungen(&tiles(
        welt.path(),
        baum.path(),
        &["--scale", "16", "--update"],
    ));
    assert!(!baum.path().join("manifest").exists());
    assert!(marken(baum.path()).is_empty());
}

/// Ein Update ohne Änderung schreibt mit `--manifest` das Manifest, wenn es
/// fehlt, etwa weil der Baum neu zum Download angeboten wird, oder wenn es
/// sich nicht lesen lässt.
/// Siehe docs/plugin.md, „Manifest“.
#[test]
fn update_ohne_aenderung_schreibt_fehlendes_manifest() {
    let welt = tempdir();
    baue_gelaende(welt.path());
    let baum = neuer_baum("2x1-se");
    gelungen(&tiles(welt.path(), baum.path(), &["--scale", "16"]));
    assert!(!baum.path().join("manifest").exists());
    let update = ["--scale", "16", "--update", "--manifest"];
    for fall in ["fehlt", "kaputt"] {
        let ausgabe = tiles(welt.path(), baum.path(), &update);
        gelungen(&ausgabe);
        let log = String::from_utf8_lossy(&ausgabe.stdout);
        assert!(
            log.contains("nichts zu zeichnen") && log.contains("Manifest:"),
            "{fall}: {log}"
        );
        assert_eq!(manifest(baum.path()), manifest_soll(baum.path()), "{fall}");
        assert!(marken(baum.path()).is_empty(), "{fall}");
        std::fs::write(baum.path().join("manifest"), b"kaputt").unwrap();
    }
}

/// Mit Relief tragen Schicht und Rest je ein eigenes Manifest, das ihren
/// Kacheln gleicht: nach einem vollen Lauf und nach einem Update, das den
/// Rest leert. Das des Baums nennt nur seine Kacheln, wie ohne Schicht. Ein
/// Update ohne Änderung schreibt ein fehlendes; ein Lauf ohne `--manifest`
/// nimmt alle drei weg.
/// Siehe docs/benutzung/server.md, „Die Schicht des Reliefs“.
#[test]
fn manifeste_der_schicht() {
    let welt = tempdir();
    baue_update_welt(welt.path(), hell_am_hang, &[], 1);
    let extra = ["--camera", "top-north", "--scale", "8", "--relief", "slope"];
    let voll = [&extra[..], &["--manifest"]].concat();
    let update = [&voll[..], &["--update"]].concat();
    let baum = neuer_baum("top-north-s");
    let schicht = baum.path().join("relief");
    let rest = schicht.join("rest");
    let ordner = [baum.path(), schicht.as_path(), rest.as_path()];
    let gleichen = |fall: &str| {
        for o in ordner {
            assert_eq!(manifest(o), manifest_soll(o), "{fall}: {}", o.display());
            assert!(marken(o).is_empty(), "{fall}: {}", o.display());
        }
    };
    gelungen(&export(welt.path(), baum.path(), &voll));
    gleichen("voll");
    assert!(!manifest(&rest).is_empty(), "der Rest hat Kacheln");

    baue_update_welt(welt.path(), mit_aenderungen, &UPDATE_CHUNKS, 2);
    gelungen(&export(welt.path(), baum.path(), &update));
    gleichen("Update");
    assert!(manifest(&rest).is_empty(), "der Rest ist leer");

    for o in [&schicht, &rest] {
        std::fs::remove_file(o.join("manifest")).unwrap();
    }
    let log = String::from_utf8_lossy(&gelungen(&export(welt.path(), baum.path(), &update)).stdout)
        .into_owned();
    assert!(log.contains("nichts zu zeichnen"), "{log}");
    gleichen("ohne Änderung");

    baue_update_welt(welt.path(), hell_am_hang, &UPDATE_CHUNKS, 3);
    let ohne = [&extra[..], &["--update"]].concat();
    gelungen(&export(welt.path(), baum.path(), &ohne));
    for o in ordner {
        assert!(!o.join("manifest").exists(), "{}", o.display());
        assert!(marken(o).is_empty(), "{}", o.display());
    }
}

/// Auch mit einer nativen Stufe und über einen Ausschnitt, der nur
/// nachzieht, gleicht das Manifest dem Baum.
/// Siehe docs/plugin.md, „Manifest“.
#[test]
fn manifest_mit_nativer_stufe_und_ausschnitt() {
    let welt = tempdir();
    baue_gelaende(welt.path());
    let baum = neuer_baum("2x1-se");
    let schalter = ["--scale", "16", "--native-levels", "1", "--manifest"];
    gelungen(&tiles(welt.path(), baum.path(), &schalter));
    assert_eq!(manifest(baum.path()), manifest_soll(baum.path()), "nativ");

    baue_aenderungen(welt.path());
    let ausschnitt = [&schalter[..], &["--center", "8", "8", "--size", "256"]].concat();
    let ausgabe = tiles(welt.path(), baum.path(), &ausschnitt);
    gelungen(&ausgabe);
    assert!(String::from_utf8_lossy(&ausgabe.stdout).contains("Manifest:"));
    assert_eq!(
        manifest(baum.path()),
        manifest_soll(baum.path()),
        "Ausschnitt"
    );
}

/// Wie viele Kacheln `gebiet-offen.bin` des Baums nennt; 0 ohne die Datei.
fn offen(baum: &Path) -> u32 {
    std::fs::read(baum.join("gebiet-offen.bin"))
        .map_or(0, |d| u32::from_le_bytes(d[16..20].try_into().unwrap()))
}

/// Bricht ein Update ab, bleibt der alte Stand, wie er war; sein Gebiet
/// liegt in `gebiet-offen.bin`, daneben der angefangene Stand. Ein neues
/// Update findet dieselbe Änderung wieder und kommt zum selben Ergebnis wie
/// ein voller Lauf; danach sind beide weg.
/// Siehe docs/benutzung/updates.md, „Das offene Gebiet“.
#[test]
fn abgebrochenes_update_legt_sein_gebiet_ab() {
    for scale in ["16", "12"] {
        let welt = tempdir();
        baue_gelaende(welt.path());
        let baum = neuer_baum("2x1-se");
        gelungen(&tiles(welt.path(), baum.path(), &["--scale", scale]));
        let stand = baum.path().join("stand.bin");
        let vorher = std::fs::read(&stand).unwrap();
        baue_aenderungen(welt.path());
        let voll = neuer_baum("2x1-se");
        gelungen(&tiles(welt.path(), voll.path(), &["--scale", scale]));

        // Eine Basiskachel, die das Update neu schreibt, wird ein Ordner:
        // dort scheitert es.
        let basis = max_zoom(baum.path());
        let neu = kacheln(voll.path(), basis);
        let (_, pfad) = kacheln(baum.path(), basis)
            .into_iter()
            .find(|(tile, pfad)| std::fs::read(pfad).unwrap() != std::fs::read(&neu[tile]).unwrap())
            .expect("eine Basiskachel ändert sich");
        std::fs::remove_file(&pfad).unwrap();
        std::fs::create_dir(&pfad).unwrap();
        let ausgabe = tiles(welt.path(), baum.path(), &["--scale", scale, "--update"]);
        assert!(!ausgabe.status.success(), "scale {scale}: kein Abbruch");
        assert_eq!(
            std::fs::read(&stand).unwrap(),
            vorher,
            "scale {scale}: der alte Stand bleibt"
        );
        assert!(offen(baum.path()) > 0, "scale {scale}: kein offenes Gebiet");
        assert!(baum.path().join("stand-neu.bin").is_file(), "scale {scale}");

        std::fs::remove_dir(&pfad).unwrap();
        gelungen(&tiles(
            welt.path(),
            baum.path(),
            &["--scale", scale, "--update"],
        ));
        gleiche_baeume(baum.path(), voll.path(), &format!("scale {scale}"));
        assert!(!baum.path().join("stand-neu.bin").exists(), "scale {scale}");
        assert_eq!(offen(baum.path()), 0, "scale {scale}: noch offen");
        assert!(
            !baum.path().join("gebiet-offen.bin").exists(),
            "scale {scale}"
        );
        assert_ne!(std::fs::read(&stand).unwrap(), vorher, "scale {scale}");
    }
}

/// Die Zahl der geänderten Chunks und der Kacheln im Gebiet aus der Zeile
/// `Update:` eines Laufs.
fn gebiet_des_updates(ausgabe: &Output) -> (usize, usize) {
    let text = String::from_utf8_lossy(&ausgabe.stdout);
    let zeile = text
        .lines()
        .find_map(|z| z.strip_prefix("Update:     "))
        .unwrap_or_else(|| panic!("keine Zeile Update: in {text}"));
    let zahl_vor = |wort: &str| -> usize {
        let vorn = &zeile[..zeile
            .find(wort)
            .unwrap_or_else(|| panic!("{wort} fehlt in {zeile}"))];
        vorn.trim_end()
            .rsplit([' ', ','])
            .next()
            .unwrap()
            .parse()
            .unwrap()
    };
    (zahl_vor(" Chunks geändert"), zahl_vor(" Kacheln von"))
}

/// Mit Cinematic zweimal hintereinander abgebrochen: Das zweite und das
/// dritte Update haben dasselbe Gebiet wie das erste. Es wächst nicht um die
/// Strahlen zur Sonne und die Nachbarn dessen, was ein abgebrochener Lauf
/// las. Das dritte gleicht einem vollen Lauf, danach ist nichts mehr offen,
/// und ein viertes hat nichts zu zeichnen.
/// Siehe docs/benutzung/updates.md, „Das offene Gebiet“.
#[test]
fn abbrueche_blaehen_das_naechste_update_nicht_auf() {
    let extra = ["--scale", "12", "--cinematic"];
    let update = ["--scale", "12", "--cinematic", "--update"];
    let welt = tempdir();
    baue_gelaende(welt.path());
    let baum = neuer_baum("2x1-se-cinematic");
    gelungen(&tiles(welt.path(), baum.path(), &extra));
    baue_aenderungen(welt.path());
    let voll = neuer_baum("2x1-se-cinematic");
    gelungen(&tiles(welt.path(), voll.path(), &extra));

    // Eine Basiskachel, die das Update neu schreibt, wird ein Ordner: dort
    // scheitert es, solange er da ist.
    let basis = max_zoom(baum.path());
    let neu = kacheln(voll.path(), basis);
    let (_, sperre) = kacheln(baum.path(), basis)
        .into_iter()
        .find(|(tile, pfad)| std::fs::read(pfad).unwrap() != std::fs::read(&neu[tile]).unwrap())
        .expect("eine Basiskachel ändert sich");
    std::fs::remove_file(&sperre).unwrap();
    std::fs::create_dir(&sperre).unwrap();
    let erstes = tiles(welt.path(), baum.path(), &update);
    assert!(!erstes.status.success(), "erstes: kein Abbruch");
    let (chunks, kacheln_im_gebiet) = gebiet_des_updates(&erstes);
    assert!(chunks > 0 && kacheln_im_gebiet > 0);
    let zweites = tiles(welt.path(), baum.path(), &update);
    assert!(!zweites.status.success(), "zweites: kein Abbruch");
    assert_eq!(
        gebiet_des_updates(&zweites),
        (chunks, kacheln_im_gebiet),
        "zweites"
    );
    let text = String::from_utf8_lossy(&zweites.stdout);
    assert!(
        text.contains(&format!(
            "dazu {kacheln_im_gebiet} Kacheln aus abgebrochenen Läufen und Ausschnitten"
        )),
        "{text}"
    );
    assert_eq!(offen(baum.path()) as usize, kacheln_im_gebiet);

    std::fs::remove_dir(&sperre).unwrap();
    let drittes = gelungen(&tiles(welt.path(), baum.path(), &update)).clone();
    assert_eq!(
        gebiet_des_updates(&drittes),
        (chunks, kacheln_im_gebiet),
        "drittes"
    );
    gleiche_baeume(baum.path(), voll.path(), "drittes");
    assert_eq!(offen(baum.path()), 0, "nach dem dritten noch offen");
    let viertes = gelungen(&tiles(welt.path(), baum.path(), &update)).clone();
    assert!(
        String::from_utf8_lossy(&viertes.stdout).contains("Update:     nichts zu zeichnen"),
        "{}",
        String::from_utf8_lossy(&viertes.stdout)
    );
}

/// Jede Änderung, die weit reicht, allein in einem Chunk: Das Update gleicht
/// Byte für Byte einem vollen Lauf, sein Gebiet reicht so weit wie sie. In
/// `update_gleicht_einem_vollen_lauf` deckt das Gebiet der Türme die übrigen
/// ab. Bei scale 12 ohne native Stufen, das Gebiet liegt auf Basiskacheln:
/// - Leuchtstein unter dem Dach in (0, 0): Licht im Chunk daneben;
/// - ein Block bei y = 60 in (0, 0): Schatten im Himmelslicht 55 Blöcke
///   tiefer;
/// - Leuchtstein bei y = 12 in (0, 1): Licht an der Seite des Dachs, über
///   dem höchsten Block seines Chunks;
/// - (1, 0) wird fertig: Die Ostseite eines Turms in (0, 0) liegt dann bis
///   oben im Licht, weit über dem höchsten Block von (1, 0);
/// - nur das Biom von (1, 0) ändert sich: Die Farbe auf einer hohen Säule
///   aus Gras in (0, 0) ändert sich mit;
/// - mit Cinematic ein Turm in (0, 4): sein Schatten bis vier Chunks
///   weiter, auch aus `nw` und aus `north-45`;
/// - mit Cinematic derselbe Turm vor einem Tal, und ein Block, dessen
///   Schatten erst kurz vor `sonne_weite` den Boden des Tals trifft: Das
///   Gebiet am Weg des Schattens reicht bis dorthin, auch tief unten.
#[test]
fn update_reicht_so_weit_wie_die_aenderung() {
    type Welt = fn(i32, i32, i32) -> &'static str;
    type Status = fn(i32, i32) -> &'static str;
    type Biom = fn(i32, i32) -> Option<&'static str>;
    fn fertig(_: i32, _: i32) -> &'static str {
        common::FULL
    }
    fn ohne_biom(_: i32, _: i32) -> Option<&'static str> {
        None
    }
    fn ostrand_unfertig(cx: i32, _: i32) -> &'static str {
        if cx == 1 {
            "minecraft:carvers"
        } else {
            common::FULL
        }
    }
    fn ebene(_: i32, _: i32) -> Option<&'static str> {
        Some("minecraft:plains")
    }
    fn ostrand_frostig(cx: i32, _: i32) -> Option<&'static str> {
        Some(if cx == 1 {
            "minecraft:frozen"
        } else {
            "minecraft:plains"
        })
    }
    fn turm_am_ostrand(x: i32, y: i32, z: i32) -> &'static str {
        match (x, y, z) {
            (15, ..120, 8) => "minecraft:einfarbig",
            _ => gelaende(x, y, z),
        }
    }
    fn gras_am_ostrand(x: i32, y: i32, z: i32) -> &'static str {
        match (x, y, z) {
            (15, ..120, 8) => "minecraft:grass_block",
            _ => gelaende(x, y, z),
        }
    }
    fn leuchte(x: i32, y: i32, z: i32) -> &'static str {
        match (x, y, z) {
            (14, 8, 8) => "minecraft:glowstone",
            _ => mit_dach(x, y, z),
        }
    }
    fn hoch(x: i32, y: i32, z: i32) -> &'static str {
        match (x, y, z) {
            (2, 60, 12) => "minecraft:einfarbig",
            _ => mit_dach(x, y, z),
        }
    }
    fn seite(x: i32, y: i32, z: i32) -> &'static str {
        match (x, y, z) {
            (8, 12, 17) => "minecraft:glowstone",
            _ => mit_dach(x, y, z),
        }
    }
    fn turm(x: i32, y: i32, z: i32) -> &'static str {
        match (x, y, z) {
            (5, ..120, 69) => "minecraft:einfarbig",
            _ => gelaende(x, y, z),
        }
    }
    // Hinter dem Turm, wohin sein Schatten fällt, ein Tal mit dem Boden bei
    // y = 1.
    fn tal(x: i32, y: i32, z: i32) -> &'static str {
        match (x, y, z) {
            (16..64, 1.., ..64) => "minecraft:air",
            (16..64, _, ..64) => "minecraft:blauwuerfel",
            _ => gelaende(x, y, z),
        }
    }
    fn turm_vor_dem_tal(x: i32, y: i32, z: i32) -> &'static str {
        match (x, y, z) {
            (5, ..120, 69) => "minecraft:einfarbig",
            _ => tal(x, y, z),
        }
    }
    // Ein Block bei y = 96: Sein Schatten trifft den Boden des Tals rund
    // 127 Blöcke entlang des Strahls entfernt, kurz vor `sonne_weite`.
    fn block_vor_der_weite(x: i32, y: i32, z: i32) -> &'static str {
        match (x, y, z) {
            (5, 96, 69) => "minecraft:einfarbig",
            _ => tal(x, y, z),
        }
    }
    // Der Schatten fällt nach +x und −z.
    let schatten: Vec<(i32, i32)> = (0..=3).flat_map(|x| (0..=4).map(move |z| (x, z))).collect();
    let daten = common::biomdaten();
    let daten = daten.to_str().unwrap();
    let ostrand = [(0, 0), (1, 0)];
    // Name, Chunks der Welt, vorher und nachher je Blöcke, Status und Biom,
    // der geänderte Chunk, Schalter.
    type Fall<'a> = (
        &'a str,
        &'a [(i32, i32)],
        (Welt, Status, Biom),
        (Welt, Status, Biom),
        (i32, i32),
        &'a [&'a str],
    );
    let faelle: [Fall; 10] = [
        (
            "Licht daneben",
            &UPDATE_CHUNKS,
            (mit_dach, fertig, ohne_biom),
            (leuchte, fertig, ohne_biom),
            (0, 0),
            &["--scale", "12"],
        ),
        (
            "Schatten tief unten",
            &UPDATE_CHUNKS,
            (mit_dach, fertig, ohne_biom),
            (hoch, fertig, ohne_biom),
            (0, 0),
            &["--scale", "12"],
        ),
        (
            "Licht darüber",
            &UPDATE_CHUNKS,
            (mit_dach, fertig, ohne_biom),
            (seite, fertig, ohne_biom),
            (0, 1),
            &["--scale", "12"],
        ),
        (
            "Turm neben einem Chunk, der fertig wird",
            &ostrand,
            (turm_am_ostrand, ostrand_unfertig, ohne_biom),
            (turm_am_ostrand, fertig, ohne_biom),
            (1, 0),
            &["--scale", "12"],
        ),
        (
            "nur das Biom neben einer hohen Säule",
            &ostrand,
            (gras_am_ostrand, fertig, ebene),
            (gras_am_ostrand, fertig, ostrand_frostig),
            (1, 0),
            &["--scale", "12", "--data", daten],
        ),
        (
            "Schatten der Sonne",
            &schatten,
            (gelaende, fertig, ohne_biom),
            (turm, fertig, ohne_biom),
            (0, 4),
            &["--scale", "12", "--cinematic"],
        ),
        (
            "Schatten der Sonne ins Tal",
            &schatten,
            (tal, fertig, ohne_biom),
            (turm_vor_dem_tal, fertig, ohne_biom),
            (0, 4),
            &["--scale", "12", "--cinematic"],
        ),
        (
            "Schatten kurz vor der Weite",
            &schatten,
            (tal, fertig, ohne_biom),
            (block_vor_der_weite, fertig, ohne_biom),
            (0, 4),
            &["--scale", "12", "--cinematic"],
        ),
        (
            "Schatten der Sonne aus nw",
            &schatten,
            (gelaende, fertig, ohne_biom),
            (turm, fertig, ohne_biom),
            (0, 4),
            &["--scale", "12", "--cinematic", "--direction", "nw"],
        ),
        (
            "Schatten der Sonne aus north-45",
            &schatten,
            (gelaende, fertig, ohne_biom),
            (turm, fertig, ohne_biom),
            (0, 4),
            &[
                "--scale",
                "12",
                "--cinematic",
                "--camera",
                "north-45",
                "--direction",
                "n",
            ],
        ),
    ];
    let bilder = |baum: &Path| -> BTreeMap<String, Vec<u8>> {
        schnappschuss(baum)
            .into_iter()
            .filter(|(rel, _)| rel.ends_with(".webp"))
            .collect()
    };
    for (was, chunks, alt, neu, (cx, cz), extra) in faelle {
        let welt = tempdir();
        let schreibe = |(welt_von, status, biom): (Welt, Status, Biom), pfad: &Path| {
            common::write_world_status_biome(pfad, chunks, 0..=7, welt_von, status, biom);
        };
        schreibe(alt, welt.path());
        let name = baum_name(extra);
        let baum = neuer_baum(&name);
        gelungen(&tiles(welt.path(), baum.path(), extra));
        let vorher = bilder(baum.path());

        schreibe(neu, welt.path());
        common::setze_stempel(welt.path(), cx, cz, 2);
        let update: Vec<&str> = extra.iter().copied().chain(["--update"]).collect();
        let ausgabe = tiles(welt.path(), baum.path(), &update);
        gelungen(&ausgabe);
        let log = String::from_utf8_lossy(&ausgabe.stdout);
        assert!(
            log.contains("Update:     1 Chunks geändert"),
            "{was}: {log}"
        );

        let voll = neuer_baum(&name);
        gelungen(&tiles(welt.path(), voll.path(), extra));
        assert!(bilder(voll.path()) != vorher, "{was}: ohne Wirkung");
        gleiche_baeume(baum.path(), voll.path(), was);
    }
}

/// Ein voller Lauf über einen Baum mit Stand weiss wie ein Update, wo ein
/// Turm stand: Die Kacheln über ihm verschwinden, der Baum gleicht einem
/// neuen. Ohne Stand bleiben sie stehen.
/// Siehe docs/benutzung/kacheln.md, „Leer gewordene Kacheln“.
#[test]
fn voller_lauf_mit_stand_raeumt_abgerissenes_weg() {
    let extra = ["--scale", "12"];
    let welt = tempdir();
    baue_aenderungen(welt.path());
    let baeume = [neuer_baum("2x1-se"), neuer_baum("2x1-se")];
    for baum in &baeume {
        gelungen(&tiles(welt.path(), baum.path(), &extra));
    }
    std::fs::remove_file(baeume[1].path().join("stand.bin")).unwrap();
    baue_update_welt(welt.path(), mit_dach, &GEAENDERT, 3);
    for baum in &baeume {
        gelungen(&tiles(welt.path(), baum.path(), &extra));
    }
    let neu = neuer_baum("2x1-se");
    gelungen(&tiles(welt.path(), neu.path(), &extra));
    gleiche_baeume(baeume[0].path(), neu.path(), "mit Stand");
    assert!(
        schnappschuss(baeume[1].path()) != schnappschuss(neu.path()),
        "ohne Stand bleibt nichts stehen"
    );
}

/// Ein voller Lauf mit `--resume`, dessen angefangener Stand von einem
/// anderen Build, anderen Assets oder einem Update stammt, läuft wie ohne
/// den Schalter. Er
/// zeichnet auch die Kachel neu, die noch die alte Welt zeigt und älter ist
/// als die zwei Minuten, gleicht danach einem neuen Baum und schreibt
/// `stand.bin`: Das nächste Update hat nichts zu zeichnen.
/// Siehe docs/benutzung/updates.md, „Abbruch und `--resume`“.
#[test]
fn resume_mit_fremdem_stand_rendert_alles() {
    let leer = tempdir();
    std::fs::write(leer.path().join("pack.mcmeta"), "{}").unwrap();
    let pack = leer.path().to_str().unwrap();
    for fall in ["anderer Build", "andere Assets", "Update"] {
        let welt = tempdir();
        baue_aenderungen(welt.path());
        let baum = neuer_baum("2x1-se");
        gelungen(&tiles(welt.path(), baum.path(), &["--scale", "12"]));
        baue_update_welt(welt.path(), mit_dach, &GEAENDERT, 3);
        let mut extra = vec!["--scale", "12"];
        if fall == "andere Assets" {
            extra.extend(["--assets", pack]);
        }
        let neu = neuer_baum("2x1-se");
        gelungen(&tiles(welt.path(), neu.path(), &extra));

        // Ein Lauf mit den alten Assets, voll oder ein Update, scheitert an
        // einer Basiskachel; eine zweite zeigt danach wieder die alte Welt.
        let basis = max_zoom(baum.path());
        let soll = kacheln(neu.path(), basis);
        let anders: Vec<PathBuf> = kacheln(baum.path(), basis)
            .into_iter()
            .filter(|(tile, pfad)| {
                soll.get(tile)
                    .is_some_and(|s| std::fs::read(pfad).unwrap() != std::fs::read(s).unwrap())
            })
            .map(|(_, pfad)| pfad)
            .collect();
        let [sperre, alt, ..] = &anders[..] else {
            panic!("nur {} Basiskacheln ändern sich", anders.len());
        };
        let vorher = std::fs::read(alt).unwrap();
        std::fs::remove_file(sperre).unwrap();
        std::fs::create_dir(sperre).unwrap();
        let abbruch: &[&str] = match fall {
            "Update" => &["--scale", "12", "--update"],
            _ => &["--scale", "12"],
        };
        assert!(!tiles(welt.path(), baum.path(), abbruch).status.success());
        std::fs::remove_dir(sperre).unwrap();
        std::fs::write(alt, vorher).unwrap();
        setze_zeit(alt, SystemTime::now() - Duration::from_secs(3600));
        if fall == "anderer Build" {
            let pfad = baum.path().join("stand-neu.bin");
            let mut bytes = std::fs::read(&pfad).unwrap();
            bytes[13] ^= 1;
            std::fs::write(&pfad, bytes).unwrap();
        }

        let resume: Vec<&str> = extra.iter().copied().chain(["--resume"]).collect();
        let ausgabe = tiles(welt.path(), baum.path(), &resume);
        let text = String::from_utf8_lossy(&gelungen(&ausgabe).stdout).into_owned();
        let woher = match fall {
            "Update" => "stammt von einem anderen Lauf, ein Update",
            _ => "der anders zeichnet, oder von anderen Assets",
        };
        assert!(text.contains(woher), "{fall}: {text}");
        assert!(text.contains("wie ohne --resume"), "{fall}: {text}");
        gleiche_baeume(baum.path(), neu.path(), fall);
        assert!(!baum.path().join("stand-neu.bin").exists(), "{fall}");
        let update: Vec<&str> = extra.iter().copied().chain(["--update"]).collect();
        let ausgabe = tiles(welt.path(), baum.path(), &update);
        let text = String::from_utf8_lossy(&gelungen(&ausgabe).stdout).into_owned();
        assert!(text.contains("nichts zu zeichnen"), "{fall}: {text}");
    }
}

/// Ein voller Lauf über einen Baum mit Stand bricht ab und geht mit
/// `--resume` weiter: Auch dann verschwinden die Kacheln über dem
/// abgerissenen Turm, und der Baum gleicht einem neuen. Eine Kachel, die
/// der abgebrochene Lauf nicht mehr schrieb, ist älter als sein
/// angefangener Stand und zeigt noch den Turm; das Fortsetzen zeichnet sie
/// neu.
#[test]
fn voller_lauf_mit_resume_raeumt_abgerissenes_weg() {
    let extra = ["--scale", "12"];
    let welt = tempdir();
    baue_aenderungen(welt.path());
    let baum = neuer_baum("2x1-se");
    gelungen(&tiles(welt.path(), baum.path(), &extra));
    baue_update_welt(welt.path(), mit_dach, &GEAENDERT, 3);
    let neu = neuer_baum("2x1-se");
    gelungen(&tiles(welt.path(), neu.path(), &extra));
    assert!(schnappschuss(baum.path()) != schnappschuss(neu.path()));

    // Der volle Lauf scheitert an einer Basiskachel, die er neu schreibt;
    // eine zweite steht danach wieder so da wie vor ihm.
    let basis = max_zoom(baum.path());
    let soll = kacheln(neu.path(), basis);
    let anders: Vec<PathBuf> = kacheln(baum.path(), basis)
        .into_iter()
        .filter(|(tile, pfad)| {
            soll.get(tile)
                .is_some_and(|s| std::fs::read(pfad).unwrap() != std::fs::read(s).unwrap())
        })
        .map(|(_, pfad)| pfad)
        .collect();
    let [sperre, alt, ..] = &anders[..] else {
        panic!("nur {} Basiskacheln ändern sich", anders.len());
    };
    let vorher = std::fs::read(alt).unwrap();
    std::fs::remove_file(sperre).unwrap();
    std::fs::create_dir(sperre).unwrap();
    assert!(!tiles(welt.path(), baum.path(), &extra).status.success());
    std::fs::remove_dir(sperre).unwrap();
    std::fs::write(alt, vorher).unwrap();
    setze_zeit(alt, SystemTime::now() - Duration::from_secs(3600));
    gelungen(&tiles(
        welt.path(),
        baum.path(),
        &["--scale", "12", "--resume"],
    ));
    gleiche_baeume(baum.path(), neu.path(), "mit --resume");
}

/// Ein abgebrochenes Update, ein abgebrochener voller Lauf und ein
/// Ausschnitt zeichnen Kacheln, ohne einen Stand zu schreiben. Wechselt ein
/// Chunk danach zurück, wie ein Ofen, der wieder ausgeht, gleicht sein
/// Inhalt wieder dem Stand. Trotzdem zeichnet ihn das nächste Update: Das
/// Gebiet eines Updates oder Ausschnitts liegt offen, und ein voller Lauf
/// hat im alten Stand unbekannt gemacht, was er liest. Der Baum gleicht
/// danach einem vollen Lauf über die Welt von jetzt, auch wo der
/// abgebrochene Lauf einen Turm zeichnete, den es nicht mehr gibt.
///
/// Welche Kacheln ein Lauf vor dem Abbruch schreibt, hängt an der
/// Reihenfolge der Threads. Eine geänderte Kachel setzt der Test darum
/// selbst, aus einem vollen Lauf über die geänderte Welt.
/// Siehe docs/benutzung/updates.md, „Das offene Gebiet“.
#[test]
fn zurueckgewechselter_chunk_wird_gezeichnet() {
    let extra = ["--scale", "12"];
    for fall in [
        "abgebrochenes Update",
        "abgebrochener voller Lauf",
        "Ausschnitt",
    ] {
        let welt = tempdir();
        baue_gelaende(welt.path());
        let baum = neuer_baum("2x1-se");
        gelungen(&tiles(welt.path(), baum.path(), &extra));
        let jetzt = neuer_baum("2x1-se");
        gelungen(&tiles(welt.path(), jetzt.path(), &extra));

        baue_aenderungen(welt.path());
        if fall == "Ausschnitt" {
            gelungen(&tiles(
                welt.path(),
                baum.path(),
                &["--scale", "12", "--center", "0", "0", "--size", "64"],
            ));
        } else {
            let voll = neuer_baum("2x1-se");
            gelungen(&tiles(welt.path(), voll.path(), &extra));
            let basis = max_zoom(baum.path());
            let neu = kacheln(voll.path(), basis);
            let anders: Vec<(PathBuf, PathBuf)> = kacheln(baum.path(), basis)
                .into_iter()
                .filter_map(|(tile, pfad)| {
                    let n = neu.get(&tile)?;
                    (std::fs::read(&pfad).unwrap() != std::fs::read(n).unwrap())
                        .then(|| (pfad, n.clone()))
                })
                .collect();
            let [(sperre, _), (geschrieben, von), ..] = &anders[..] else {
                panic!("nur {} Basiskacheln ändern sich", anders.len());
            };
            std::fs::remove_file(sperre).unwrap();
            std::fs::create_dir(sperre).unwrap();
            let lauf: &[&str] = match fall {
                "abgebrochener voller Lauf" => &extra,
                _ => &["--scale", "12", "--update"],
            };
            let ausgabe = tiles(welt.path(), baum.path(), lauf);
            assert!(!ausgabe.status.success(), "{fall}: kein Abbruch");
            std::fs::remove_dir(sperre).unwrap();
            std::fs::copy(von, geschrieben).unwrap();
        }
        // Kacheln zeigen jetzt Inhalt, den der Stand nicht kennt.
        let soll = schnappschuss(jetzt.path());
        let veraltet = schnappschuss(baum.path())
            .into_iter()
            .any(|(name, bytes)| soll.get(&name).is_some_and(|s| *s != bytes));
        assert!(veraltet, "{fall}: nichts gezeichnet");

        // Zurück zur Welt von vorher, mit neuen Stempeln.
        baue_update_welt(welt.path(), mit_dach, &UPDATE_CHUNKS, 3);
        gelungen(&tiles(
            welt.path(),
            baum.path(),
            &["--scale", "12", "--update"],
        ));
        gleiche_baeume(baum.path(), jetzt.path(), fall);
    }
}

/// Fehlt ein Chunk ganz, bleiben seine Kacheln nach einem Update stehen,
/// Byte für Byte, wie nach einem vollen Lauf. Mit `--prune` verschwinden
/// sie, und der Baum gleicht einem neuen über die Welt ohne ihn.
/// Siehe docs/benutzung/kacheln.md, „Kacheln ohne Chunk: `--prune`“.
#[test]
fn update_laesst_kacheln_fehlender_chunks_stehen() {
    let extra = ["--scale", "12"];
    let welt = tempdir();
    baue_gelaende(welt.path());
    let fern = tempdir();
    common::write_world_sections(fern.path(), &[(28, 0)], 0..=7, mit_dach, |_, _| None);
    let nur_fern = neuer_baum("2x1-se");
    gelungen(&tiles(fern.path(), nur_fern.path(), &extra));
    let fern_kacheln: Vec<String> = schnappschuss(nur_fern.path())
        .into_keys()
        .filter(|rel| rel.ends_with(".webp"))
        .collect();
    assert!(!fern_kacheln.is_empty());

    let baeume = [neuer_baum("2x1-se"), neuer_baum("2x1-se")];
    for baum in &baeume {
        gelungen(&tiles(welt.path(), baum.path(), &extra));
    }
    let vorher = schnappschuss(baeume[0].path());
    let ohne_fern = &UPDATE_CHUNKS[..3];
    common::write_world_sections(welt.path(), ohne_fern, 0..=7, mit_dach, |_, _| None);

    let ausgabe = tiles(
        welt.path(),
        baeume[0].path(),
        &["--scale", "12", "--update"],
    );
    gelungen(&ausgabe);
    let log = String::from_utf8_lossy(&ausgabe.stdout);
    assert!(log.contains("Update:     1 Chunks geändert"), "{log}");
    let nachher = schnappschuss(baeume[0].path());
    for rel in &fern_kacheln {
        assert_eq!(nachher.get(rel), vorher.get(rel), "{rel}");
    }

    gelungen(&tiles(
        welt.path(),
        baeume[1].path(),
        &["--scale", "12", "--update", "--prune"],
    ));
    let neu = neuer_baum("2x1-se");
    gelungen(&tiles(welt.path(), neu.path(), &extra));
    gleiche_baeume(baeume[1].path(), neu.path(), "mit --prune");
}

/// `--update --resume` behält nur Basiskacheln, die das abgebrochene Update
/// schrieb, also jünger als sein angefangener Stand, ohne die frischen.
/// Ältere im Gebiet zeichnet es neu. Danach gleicht der Baum einem vollen
/// Lauf. Ohne angefangenen Stand behält es keine und schreibt keinen Stand.
#[test]
fn update_setzt_mit_resume_fort() {
    let welt = tempdir();
    baue_gelaende(welt.path());
    let baum = neuer_baum("2x1-se");
    gelungen(&tiles(welt.path(), baum.path(), &["--scale", "12"]));
    baue_aenderungen(welt.path());
    let voll = neuer_baum("2x1-se");
    gelungen(&tiles(welt.path(), voll.path(), &["--scale", "12"]));
    let basis = max_zoom(baum.path());
    let neu = kacheln(voll.path(), basis);
    let anders: Vec<(TileId, PathBuf)> = kacheln(baum.path(), basis)
        .into_iter()
        .filter(|(tile, pfad)| std::fs::read(pfad).unwrap() != std::fs::read(&neu[tile]).unwrap())
        .collect();
    assert!(
        anders.len() >= 4,
        "{} Basiskacheln ändern sich",
        anders.len()
    );
    let alt = std::fs::read(&anders[3].1).unwrap();

    // Das abgebrochene Update, nachgestellt: Es scheitert an einer Kachel,
    // die es ändert, und hinterlässt den angefangenen Stand.
    let (_, sperre) = &anders[0];
    std::fs::remove_file(sperre).unwrap();
    std::fs::create_dir(sperre).unwrap();
    assert!(
        !tiles(welt.path(), baum.path(), &["--scale", "12", "--update"])
            .status
            .success()
    );
    std::fs::remove_dir(sperre).unwrap();
    // Alles vor dem angefangenen Stand, bis auf zwei Kacheln, die das
    // Update schon neu geschrieben hätte: die jüngste ist frisch, die andere
    // bleibt.
    let jetzt = SystemTime::now();
    altern(baum.path());
    setze_zeit(
        &baum.path().join("stand-neu.bin"),
        jetzt - Duration::from_secs(1800),
    );
    let schon = |i: usize, vor: u64| {
        let (tile, pfad) = &anders[i];
        std::fs::copy(&neu[tile], pfad).unwrap();
        setze_zeit(pfad, jetzt - Duration::from_secs(vor));
        pfad.clone()
    };
    let bleibt = schon(1, 900);
    let frisch = schon(2, 600);
    // Eine Kachel, die das abgebrochene Update nicht mehr erreichte: alt,
    // vor dem angefangenen Stand. Sie zeichnet es neu.
    std::fs::write(&anders[3].1, &alt).unwrap();
    setze_zeit(&anders[3].1, jetzt - Duration::from_secs(3600));
    // Wer `bleibt` neu zeichnete, schriebe dieselben Bytes; die Zeit zeigt es.
    // Ebenso bei den Kacheln, die sich nicht ändern: Auch die im Gebiet
    // entfernt es nicht vorab, sie bleiben liegen.
    let unveraendert: BTreeMap<TileId, SystemTime> = kacheln(baum.path(), basis)
        .into_iter()
        .filter(|(tile, _)| anders.iter().all(|(t, _)| t != tile))
        .map(|(tile, pfad)| (tile, zeit_von(&pfad)))
        .collect();
    gelungen(&tiles(
        welt.path(),
        baum.path(),
        &["--scale", "12", "--update", "--resume"],
    ));
    gleiche_baeume(baum.path(), voll.path(), "");
    let danach: BTreeMap<TileId, SystemTime> = kacheln(baum.path(), basis)
        .into_iter()
        .filter(|(tile, _)| unveraendert.contains_key(tile))
        .map(|(tile, pfad)| (tile, zeit_von(&pfad)))
        .collect();
    assert_eq!(danach, unveraendert, "unveränderte Kacheln neu geschrieben");
    assert_eq!(
        zeit_von(&bleibt),
        jetzt - Duration::from_secs(900),
        "neu gezeichnet"
    );
    assert_ne!(
        zeit_von(&frisch),
        jetzt - Duration::from_secs(600),
        "frisch, aber behalten"
    );
    assert!(!baum.path().join("stand-neu.bin").exists());

    // Ohne angefangenen Stand: nichts behalten, keinen Stand schreiben, das
    // Gebiet offen ablegen; der alte Stand bleibt. Zurück zur Welt ohne
    // Türme, mit den Stempeln der Bauhilfe.
    let stand = std::fs::read(baum.path().join("stand.bin")).unwrap();
    baue_gelaende(welt.path());
    altern(baum.path());
    let ausgabe = tiles(
        welt.path(),
        baum.path(),
        &["--scale", "12", "--update", "--resume"],
    );
    gelungen(&ausgabe);
    assert!(
        String::from_utf8_lossy(&ausgabe.stdout).contains("dieser Lauf schreibt keinen"),
        "{}",
        String::from_utf8_lossy(&ausgabe.stdout)
    );
    assert_eq!(std::fs::read(baum.path().join("stand.bin")).unwrap(), stand);
    assert!(offen(baum.path()) > 0, "kein offenes Gebiet");
    let ohne = neuer_baum("2x1-se");
    gelungen(&tiles(welt.path(), ohne.path(), &["--scale", "12"]));
    gleiche_baeume(baum.path(), ohne.path(), "");
}

/// `--update` braucht den Stand eines vollen Laufs, einen Renderer, der
/// gleich zeichnet, und dieselben Assets; sonst bricht es vor der ersten
/// Kachel ab und sagt, dass erst ein voller Lauf nötig ist. Auf den Wortlaut
/// „stammt von einem anderen Build des Renderers“ stützt sich das Plugin. Ein Ausschnitt schreibt
/// keinen Stand, und `--update` geht nicht mit `--size`.
#[test]
fn update_braucht_den_stand_und_dieselben_assets() {
    let welt = tempdir();
    baue_gelaende(welt.path());
    let baum = neuer_baum("2x1-se");
    gelungen(&tiles(
        welt.path(),
        baum.path(),
        &["--scale", "12", "--center", "0", "0", "--size", "64"],
    ));
    let stand = baum.path().join("stand.bin");
    assert!(!stand.exists(), "Ausschnitt mit Stand");
    let fehler = |extra: &[&str]| {
        let ausgabe = tiles(welt.path(), baum.path(), extra);
        assert!(!ausgabe.status.success(), "{extra:?}");
        String::from_utf8_lossy(&ausgabe.stderr).into_owned()
    };
    assert!(fehler(&["--scale", "12", "--update"]).contains("voller Lauf"));
    assert!(fehler(&["--scale", "12", "--update", "--size", "64"]).contains("--size"));

    gelungen(&tiles(welt.path(), baum.path(), &["--scale", "12"]));
    let vorher = schnappschuss(baum.path());
    let leer = tempdir();
    std::fs::write(leer.path().join("pack.mcmeta"), "{}").unwrap();
    let mit = |pfad: &Path| {
        [
            "--scale",
            "12",
            "--update",
            "--assets",
            pfad.to_str().unwrap(),
        ]
        .map(String::from)
    };
    let extra = mit(leer.path());
    let extra: Vec<&str> = extra.iter().map(String::as_str).collect();
    assert!(fehler(&extra).contains("anderen Assets"));
    let mut bytes = std::fs::read(&stand).unwrap();
    bytes[13] ^= 1;
    std::fs::write(&stand, bytes).unwrap();
    assert!(
        fehler(&["--scale", "12", "--update"])
            .contains("stammt von einem anderen Build des Renderers")
    );
    assert_eq!(schnappschuss(baum.path()), vorher, "trotzdem geschrieben");
}

/// Die Datapacks der Welt, wie das Spiel sie wählt (#288): drei Biome, die
/// mehrere Packs tragen; das spätere gewinnt. `rot` kommt aus dem Overlay,
/// das für das Format gilt, nicht aus `data/` und nicht aus dem fremden;
/// `blau` aus dem zweiten Pack in `Enabled`, `gruen` aus dem, das in keiner
/// Liste steht und hinten hängt. Das Pack in `Disabled` färbt nichts gelb.
/// Gras und Laub tragen die Farbe ihres Bioms, die anderen Kanäle bleiben
/// 0. Ein Pack ohne Biome, Bannermuster und Dimensionen und eine geänderte
/// Funktion lassen `--update` laufen; ein geändertes Biom verlangt erst
/// einen vollen Lauf.
/// Siehe docs/benutzung/assets.md, „Datapacks der Welt“.
#[test]
fn datapacks_der_welt() {
    let welt = tempdir();
    common::write_world_sections(
        welt.path(),
        &[(0, 0), (1, 0), (2, 0)],
        0..=0,
        |x, y, z| match y {
            0 => "minecraft:grass_block",
            1 if x % 4 == 2 && z % 4 == 2 => "minecraft:jungle_leaves",
            _ => "minecraft:air",
        },
        |cx, _| Some(["beispiel:rot", "beispiel:blau", "beispiel:gruen"][cx as usize]),
    );
    common::write_level_dat_mit_paketen(
        welt.path(),
        &["vanilla", "file/ordner", "paper", "file/spaeter"],
        &["file/aus"],
    );
    let packs = welt.path().join("datapacks");
    let schreibe = |rel: &str, inhalt: &str| {
        let pfad = packs.join(rel);
        std::fs::create_dir_all(pfad.parent().unwrap()).unwrap();
        std::fs::write(pfad, inhalt).unwrap();
    };
    let biom = |farbe: &str| {
        format!(
            r##"{{"has_precipitation": true, "temperature": 0.8, "downfall": 0.4, "effects": {{"water_color": "#3f76e4", "grass_color": "{farbe}", "foliage_color": "{farbe}"}}}}"##
        )
    };
    let meta = r#"{"pack": {"description": ""}, "overlays": {"entries": [
        {"directory": "neu", "min_format": 100, "max_format": 200},
        {"directory": "fremd", "min_format": 1, "max_format": 81}]}}"#;
    let schlicht = r#"{"pack": {"description": ""}}"#;
    let [rot, gruen, blau, gelb] = ["#ff0000", "#00ff00", "#0000ff", "#ffff00"];
    for (rel, inhalt) in [
        ("ordner/pack.mcmeta", meta.to_string()),
        ("ordner/data/beispiel/worldgen/biome/rot.json", biom(gruen)),
        (
            "ordner/neu/data/beispiel/worldgen/biome/rot.json",
            biom(rot),
        ),
        (
            "ordner/fremd/data/beispiel/worldgen/biome/rot.json",
            biom(blau),
        ),
        ("ordner/data/beispiel/worldgen/biome/blau.json", biom(rot)),
        ("ordner/data/beispiel/function/f.mcfunction", "say 1".into()),
        ("spaeter/pack.mcmeta", schlicht.to_string()),
        ("spaeter/data/beispiel/worldgen/biome/blau.json", biom(blau)),
        ("spaeter/data/beispiel/worldgen/biome/gruen.json", biom(rot)),
        ("zuletzt/pack.mcmeta", schlicht.to_string()),
        (
            "zuletzt/data/beispiel/worldgen/biome/gruen.json",
            biom(gruen),
        ),
        ("aus/pack.mcmeta", schlicht.to_string()),
        ("aus/data/beispiel/worldgen/biome/rot.json", biom(gelb)),
        ("aus/data/beispiel/worldgen/biome/blau.json", biom(gelb)),
        ("kaputt.zip", "kein Zip".into()),
    ] {
        schreibe(rel, &inhalt);
    }
    let cache = tempdir();
    let png = tempdir();
    let bild = png.path().join("bild.png");
    let ausgabe = gelungen(&cli(&[
        OsStr::new("--world"),
        welt.path().as_os_str(),
        OsStr::new("--assets"),
        assets_ref(),
        OsStr::new("--cache-dir"),
        cache.path().as_os_str(),
        OsStr::new("--render"),
        bild.as_os_str(),
        OsStr::new("--biome-blend"),
        OsStr::new("0"),
        OsStr::new("--scale"),
        OsStr::new("8"),
        OsStr::new("--center"),
        OsStr::new("24"),
        OsStr::new("8"),
        OsStr::new("--size"),
        OsStr::new("512"),
    ]))
    .stdout
    .clone();
    let ausgabe = String::from_utf8(ausgabe).unwrap();
    assert!(
        ausgabe.contains(
            "Datapacks:  3 aus der Welt: file/ordner (Ordner, Overlays neu), \
             file/spaeter (Ordner), file/zuletzt (Ordner)\n"
        ),
        "{ausgabe}"
    );
    assert!(
        ausgabe.contains("            file/kaputt.zip übergangen: "),
        "{ausgabe}"
    );
    let mut je_kanal = [0; 3];
    for p in image::open(&bild).unwrap().into_rgba8().pixels() {
        let an: Vec<usize> = (0..3).filter(|&c| p[c] > 0).collect();
        match an.as_slice() {
            [] => {}
            [kanal] => je_kanal[*kanal] += 1,
            _ => panic!("{p:?} nicht rein rot, grün oder blau"),
        }
    }
    assert!(je_kanal.iter().all(|&n| n > 1000), "{je_kanal:?}");

    let baum = neuer_baum("2x1-se");
    let lauf = |update: bool| {
        let mut extra = vec![
            "--scale",
            "12",
            "--cache-dir",
            cache.path().to_str().unwrap(),
        ];
        extra.extend(update.then_some("--update"));
        tiles(welt.path(), baum.path(), &extra)
    };
    gelungen(&lauf(false));
    gelungen(&lauf(true));
    schreibe("leer/pack.mcmeta", schlicht);
    schreibe("leer/data/beispiel/function/f.mcfunction", "say 1");
    schreibe("ordner/data/beispiel/function/f.mcfunction", "say 22");
    let ausgabe = gelungen(&lauf(true)).stdout.clone();
    assert!(
        String::from_utf8_lossy(&ausgabe)
            .contains("ohne Biome, Bannermuster und Dimensionen: file/leer\n"),
        "{}",
        String::from_utf8_lossy(&ausgabe)
    );
    schreibe(
        "spaeter/data/beispiel/worldgen/biome/blau.json",
        &format!("{} ", biom(blau)),
    );
    let ausgabe = lauf(true);
    assert!(!ausgabe.status.success());
    assert!(
        String::from_utf8_lossy(&ausgabe.stderr).contains(
            "stammt von anderen Assets oder Daten (--assets, --data, Datapacks der Welt)"
        )
    );
    gelungen(&lauf(false));
    gelungen(&lauf(true));
}

/// Ein Stand eines alten Builds trägt den Fingerabdruck seiner ausführbaren
/// Datei und gilt als Zeichenstand 1 mit den Tabellen von v0.5.0. Zeichnet
/// dieser Build noch so, geht das Update und schreibt den heutigen
/// Fingerabdruck; sonst bricht es ab wie bei jedem anderen Build.
/// Siehe docs/entscheidungen/0098-der-zeichenstand-statt-des-builds.md.
#[test]
fn update_nimmt_den_stand_alter_builds() {
    let welt = tempdir();
    baue_gelaende(welt.path());
    let baum = neuer_baum("2x1-se");
    gelungen(&tiles(welt.path(), baum.path(), &["--scale", "12"]));
    let stand = baum.path().join("stand.bin");
    let heute = std::fs::read(&stand).unwrap()[13..21].to_vec();
    let wie_die_alten = heute[..] == ZEICHENSTAND_1.to_le_bytes();
    for &alt in ALTE_BUILDS {
        let mut bytes = std::fs::read(&stand).unwrap();
        bytes[13..21].copy_from_slice(&alt.to_le_bytes());
        std::fs::write(&stand, bytes).unwrap();
        let ausgabe = tiles(welt.path(), baum.path(), &["--scale", "12", "--update"]);
        if wie_die_alten {
            let log = String::from_utf8_lossy(&gelungen(&ausgabe).stdout).into_owned();
            assert!(log.contains("nichts zu zeichnen"), "{alt:#x}: {log}");
            assert_eq!(
                std::fs::read(&stand).unwrap()[13..21],
                heute[..],
                "{alt:#x}"
            );
        } else {
            assert!(!ausgabe.status.success(), "{alt:#x}");
            let fehler = String::from_utf8_lossy(&ausgabe.stderr);
            assert!(
                fehler.contains("stammt von einem anderen Build des Renderers"),
                "{alt:#x}: {fehler}"
            );
        }
    }
}

/// Unter Windows trägt das Binär ein Manifest mit dem Segment-Heap, siehe
/// build.rs. Ohne ihn holt sich libwebp den Speicher jeder Kachel frisch
/// vom Windows-Heap, und das Kodieren staut sich auf vielen Threads.
#[cfg(all(windows, target_env = "msvc"))]
#[test]
fn binaer_bekommt_den_segment_heap() {
    let binaer = std::fs::read(env!("CARGO_BIN_EXE_heroic-map-renderer")).expect("Binär lesen");
    let eintrag = br#"<heapType xmlns="http://schemas.microsoft.com/SMI/2020/WindowsSettings">SegmentHeap</heapType>"#;
    assert!(
        binaer
            .windows(eintrag.len())
            .any(|stelle| stelle == eintrag),
        "kein Segment-Heap im Manifest des Binärs"
    );
}

/// Mit `--progress json` meldet ein Export Vorlauf, Basis, jede native Stufe,
/// die Pyramide und das Ende als JSON-Zeilen statt `n/N Kacheln`. Basis und
/// Stufen enden bei `tiles == of`, die Pyramide zählt bis Stufe 0 herunter.
/// Die Kacheln sind dieselben wie mit Text. Der Vertrag steht in
/// docs/plugin.md, „Fortschritt als JSON“.
#[test]
fn fortschritt_als_json() {
    let welt = tempdir();
    common::write_world(welt.path(), &[(0, 0), (2, 2)], gelaende);
    let text = neuer_baum("2x1-se");
    let json = neuer_baum("2x1-se");
    let aus_text = gelungen(&tiles(welt.path(), text.path(), &["--scale", "16"]))
        .stdout
        .clone();
    let aus = gelungen(&tiles(
        welt.path(),
        json.path(),
        &["--scale", "16", "--progress", "json"],
    ))
    .stdout
    .clone();
    let zeile_mit_text = |z: &str| z.trim_start().ends_with("Kacheln") && z.contains('/');
    let text_aus = String::from_utf8_lossy(&aus_text);
    assert!(text_aus.lines().any(zeile_mit_text));
    assert!(
        !text_aus.lines().any(|z| z.starts_with('{')),
        "JSON ohne --progress json"
    );
    let aus = String::from_utf8(aus).unwrap();
    assert!(!aus.lines().any(zeile_mit_text), "n/N Kacheln neben JSON");

    let zeilen: Vec<serde_json::Value> = aus
        .lines()
        .filter(|z| z.starts_with('{'))
        .map(|z| serde_json::from_str(z).unwrap_or_else(|e| panic!("{z}: {e}")))
        .collect();
    let von = |phase: &str| -> Vec<&serde_json::Value> {
        zeilen.iter().filter(|z| z["phase"] == phase).collect()
    };
    let zahl = |z: &serde_json::Value, feld: &str| {
        z[feld]
            .as_u64()
            .unwrap_or_else(|| panic!("{feld} fehlt: {z}"))
    };
    let ende = |zeilen: &[&serde_json::Value], einheit: &str| {
        let letzte = zeilen.last().expect("keine Zeile");
        assert!(zahl(letzte, "of") > 0, "{letzte}");
        assert_eq!(
            letzte[einheit], letzte["of"],
            "endet nicht bei of: {letzte}"
        );
        assert_eq!(letzte["eta_s"], 0, "{letzte}");
    };
    // Der Vorlauf meldet je Region und am Ende einmal, was er fand.
    let (regionen, vorlauf): (Vec<_>, Vec<_>) = von("prepass")
        .into_iter()
        .partition(|z| z.get("regions").is_some());
    ende(&regionen, "regions");
    for phase_zeilen in [vorlauf, von("done")] {
        let [zeile] = phase_zeilen[..] else {
            panic!("nicht genau eine Zeile:\n{aus}");
        };
        assert!(zahl(zeile, "tiles") > 0, "{zeile}");
    }
    ende(&von("base"), "tiles");
    let stufen = von("level");
    let mut je_stufe: BTreeMap<u64, Vec<&serde_json::Value>> = BTreeMap::new();
    for zeile in stufen {
        je_stufe
            .entry(zahl(zeile, "level"))
            .or_default()
            .push(zeile);
    }
    assert_eq!(je_stufe.len(), 2, "scale 16 hat zwei native Stufen:\n{aus}");
    for zeilen in je_stufe.values() {
        ende(zeilen, "tiles");
    }
    let pyramide: Vec<u64> = von("pyramid").iter().map(|z| zahl(z, "level")).collect();
    let grob = *je_stufe.keys().next().unwrap();
    assert_eq!(
        pyramide,
        (0..grob).rev().collect::<Vec<_>>(),
        "Pyramide:\n{aus}"
    );
    assert_eq!(schnappschuss(json.path()), schnappschuss(text.path()));
}

/// Mit einem Thread und niedrigster Priorität entsteht derselbe Baum wie
/// mit allen Threads, Byte für Byte, und die Ausgabe nennt beides.
#[test]
fn ein_thread_mit_niedriger_prioritaet_gleicht_dem_vollen_lauf() {
    let welt = tempdir();
    let chunks: Vec<(i32, i32)> = (0..3)
        .flat_map(|x| (0..3).map(move |z| (x * 2, z * 2)))
        .collect();
    common::write_world(welt.path(), &chunks, gelaende);
    let args = ["--scale", "8", "--native-levels", "0", "--gpu", "off"];
    let voll = neuer_baum("2x1-se");
    gelungen(&tiles(welt.path(), voll.path(), &args));
    let einer = neuer_baum("2x1-se");
    let ausgabe = tiles(
        welt.path(),
        einer.path(),
        &[&args[..], &["--threads", "1", "--low-priority"]].concat(),
    );
    let meldung = String::from_utf8_lossy(&gelungen(&ausgabe).stdout).into_owned();
    assert!(meldung.contains(", 1 Threads"), "{meldung}");
    assert!(meldung.contains("Priorität:  "), "{meldung}");
    // Das Salz der Kennung ist je Baum ein anderes.
    let ohne_karte = |dir: &Path| {
        let mut dateien = schnappschuss(dir);
        dateien.remove("map.json");
        dateien
    };
    assert_eq!(ohne_karte(einer.path()), ohne_karte(voll.path()));
}

/// Mit `--threads` nimmt auch `--gpu on` keinen Software-Adapter wie WARP
/// oder lavapipe: Der verteilt sich auf alle Kerne. Gibt es nur einen
/// solchen, wie in der CI, bricht der Lauf ab und sagt warum; mit einer
/// echten Karte zeichnet sie.
#[test]
fn mit_threads_kein_software_adapter() {
    use heroic_map_renderer::render::Gpu;
    if Gpu::new(true).ok().flatten().is_none() {
        common::ohne_gpu();
        return;
    }
    let echte_karte = Gpu::new(false).ok().flatten().is_some();
    let welt = tempdir();
    common::write_world(welt.path(), &[(0, 0)], gelaende);
    let out = neuer_baum("2x1-se");
    let args = [
        "--scale",
        "8",
        "--native-levels",
        "0",
        "--gpu",
        "on",
        "--threads",
        "1",
    ];
    let ausgabe = tiles(welt.path(), out.path(), &args);
    if echte_karte {
        gelungen(&ausgabe);
    } else {
        assert!(!ausgabe.status.success(), "lief mit einem Software-Adapter");
        let fehler = String::from_utf8_lossy(&ausgabe.stderr);
        assert!(
            fehler.contains("mit --threads zählt kein Software-Adapter"),
            "{fehler}"
        );
    }
}

/// Eigene Laubfarben aus `ChunkBukkitValues` färben das Laub an ihrer Lage,
/// Dschungellaub mit Biomfarbe wie Fichte mit fester Farbe, auf der Basis
/// wie auf einer nativen Stufe. Ohne Schlüssel und mit einer Vorgabe auf
/// Stein bleibt jede Kachel bytegleich. Nur die Vorgabe auf Fichte verlangt
/// eine Familie mit Tönungskarte. Wo genau die Pixel liegen, prüft
/// `eigene_laubfarbe_faerbt_genau_ihren_block` in `tests/metatile.rs`.
#[test]
fn eigene_laubfarben_faerben_genau_das_laub() {
    fn szene(x: i32, y: i32, z: i32) -> &'static str {
        match (x, y, z) {
            (_, 0, _) => "minecraft:stone",
            (2..=5, 1, 2..=5) => "minecraft:jungle_leaves",
            (9..=12, 1, 9..=12) => "minecraft:spruce_leaves",
            _ => "minecraft:air",
        }
    }
    let rot = 0xff_2020;
    let baum = |lage: Option<[i32; 3]>| {
        let welt = tempdir();
        common::write_world_bukkit(welt.path(), &[(0, 0)], szene, |_, _| {
            lage.map(|lage| common::laubfarben(&[(rot, &[lage])]))
        });
        let ziel = neuer_baum("2x1-se");
        gelungen(&tiles(
            welt.path(),
            ziel.path(),
            &["--scale", "16", "--native-levels", "1", "--gpu", "off"],
        ));
        let z = max_zoom(ziel.path());
        // Die Basis bei scale 16 und die native Stufe darunter bei 8.
        let bilder = [z, z - 1].map(|z| -> BTreeMap<TileId, RgbaImage> {
            kacheln(ziel.path(), z)
                .into_iter()
                .map(|(tile, pfad)| (tile, bild(&pfad)))
                .collect()
        });
        (welt, ziel, bilder)
    };
    // Je Kachel die Pixel, die um mehr als `toleranz` je Kanal abweichen.
    let abweichend =
        |a: &BTreeMap<TileId, RgbaImage>, b: &BTreeMap<TileId, RgbaImage>, toleranz: u8| {
            assert_eq!(a.keys().collect::<Vec<_>>(), b.keys().collect::<Vec<_>>());
            a.iter()
                .map(|(tile, bild)| {
                    bild.pixels()
                        .zip(b[tile].pixels())
                        .filter(|(p, q)| p.0.iter().zip(q.0).any(|(x, y)| x.abs_diff(y) > toleranz))
                        .count()
                })
                .sum::<usize>()
        };
    let ohne = baum(None);
    let stein = baum(Some([0, 0, 0]));
    for stufe in 0..2 {
        assert_eq!(
            abweichend(&ohne.2[stufe], &stein.2[stufe], 0),
            0,
            "Stufe {stufe}: eine Vorgabe auf Stein färbte"
        );
    }

    // Ein Laubblock deckt bei scale 16 höchstens 16 × 24 Pixel, bei 8
    // höchstens 8 × 12.
    let dschungel = baum(Some([3, 1, 4]));
    let fichte = baum(Some([10, 1, 12]));
    for (was, mit) in [("Dschungel", &dschungel), ("Fichte", &fichte)] {
        for (stufe, deckel) in [(0, 16 * 24), (1, 8 * 12)] {
            let gefaerbt = abweichend(&ohne.2[stufe], &mit.2[stufe], 0);
            assert!(
                0 < gefaerbt && gefaerbt <= deckel,
                "{was}, Stufe {stufe}: {gefaerbt} Pixel"
            );
        }
    }

    let fest = |welt: &TempDir| {
        let world = World::open(welt.path()).unwrap();
        let laub = survey(&world, Projection::new(16), (-64, 319), None)
            .unwrap()
            .festes_laub;
        laub.iter()
            .map(|state| state.name().to_string())
            .collect::<Vec<_>>()
    };
    assert_eq!(
        [&ohne.0, &stein.0, &dschungel.0, &fichte.0].map(fest),
        [
            vec![],
            vec![],
            vec![],
            vec!["minecraft:spruce_leaves".to_string()]
        ]
    );
}

/// Ein Update gleicht Byte für Byte einem vollen Lauf, auch mit eigenen
/// Laubfarben auf Fichte ausserhalb seines Gebiets, eine davon mit Bit 24:
/// Die Fichte im Gebiet behält ihr Bild mit fester Farbe, ob der Lauf die
/// Vorgaben sieht oder nicht. Die Textur der Fichte trägt Farben aus der
/// Tabelle für „hell“, so zeichnet das Bit wirklich anders.
#[test]
fn update_mit_laubfarbe_ausserhalb_gleicht_einem_vollen_lauf() {
    fn szene(x: i32, y: i32, z: i32) -> &'static str {
        match (x.rem_euclid(16), y, z.rem_euclid(16)) {
            (_, 0, _) => "minecraft:stone",
            (4..=7, 1, 4..=7) => "minecraft:spruce_leaves",
            _ => "minecraft:air",
        }
    }
    fn geaendert(x: i32, y: i32, z: i32) -> &'static str {
        match (x, y, z) {
            (12, 1, 12) => "minecraft:stone",
            _ => szene(x, y, z),
        }
    }
    let chunks = [(0, 0), (20, 0)];
    let fern = |cx: i32, _: i32| {
        (cx == 20).then(|| {
            common::laubfarben(&[
                (0xff_2020, &[[5, 1, 6]]),
                (0xff_2020 | 1 << 24, &[[6, 1, 5]]),
            ])
        })
    };
    let ueber = tempdir();
    let modelle = ueber.path().join("minecraft/models/block");
    std::fs::create_dir_all(&modelle).unwrap();
    std::fs::create_dir_all(ueber.path().join("minecraft/textures/block")).unwrap();
    let kreuz = std::fs::read_to_string(assets().join("minecraft/models/block/getoent_kreuz.json"))
        .unwrap()
        .replace("minecraft:block/gitter", "minecraft:block/spruce_leaves");
    std::fs::write(modelle.join("getoent_kreuz.json"), kreuz).unwrap();
    let farben = [[0x42, 0x42, 0x42], [0x8a, 0x8a, 0x8a]];
    RgbaImage::from_fn(16, 16, |x, y| {
        let [r, g, b] = farben[((x + y) % 2) as usize];
        image::Rgba([r, g, b, 255])
    })
    .save(
        ueber
            .path()
            .join("minecraft/textures/block/spruce_leaves.png"),
    )
    .unwrap();
    let ueber_text = ueber.path().to_str().unwrap();
    let args = ["--scale", "16", "--gpu", "off", "--assets", ueber_text];
    let welt = tempdir();
    common::write_world_bukkit(welt.path(), &chunks, szene, fern);
    let baum = neuer_baum("2x1-se");
    gelungen(&tiles(welt.path(), baum.path(), &args));

    common::write_world_bukkit(welt.path(), &chunks, geaendert, fern);
    common::setze_stempel(welt.path(), 0, 0, 2);
    let update: Vec<&str> = args.iter().copied().chain(["--update"]).collect();
    let ausgabe = tiles(welt.path(), baum.path(), &update);
    gelungen(&ausgabe);
    let log = String::from_utf8_lossy(&ausgabe.stdout);
    assert!(log.contains("Update:     1 Chunks geändert"), "{log}");

    let voll = neuer_baum("2x1-se");
    gelungen(&tiles(welt.path(), voll.path(), &args));
    gleiche_baeume(baum.path(), voll.path(), "Laub");
}

/// `--estimate` schreibt nichts unter `--tiles` und meldet mit
/// `--progress json` eine Zeile `estimate`: die Chunks aus den Köpfen, alle
/// fertig erzeugt, und für Kacheln, Bytes und Dauer je eine Spanne.
#[test]
fn schaetzung_schreibt_nichts() {
    let welt = tempdir();
    common::write_world(welt.path(), &[(0, 0), (2, 2), (5, 1)], gelaende);
    let wurzel = tempdir();
    let ziel = wurzel.path().join("ziel");
    let ausgabe = gelungen(&cli(&[
        OsStr::new("--world"),
        welt.path().as_os_str(),
        OsStr::new("--assets"),
        assets_ref(),
        OsStr::new("--tiles"),
        ziel.as_os_str(),
        OsStr::new("--scale"),
        OsStr::new("16"),
        OsStr::new("--estimate"),
        OsStr::new("--progress"),
        OsStr::new("json"),
    ]))
    .stdout
    .clone();
    let aus = String::from_utf8(ausgabe).unwrap();
    assert!(!ziel.exists(), "--estimate hat unter --tiles geschrieben");
    let liegen: Vec<_> = std::fs::read_dir(wurzel.path())
        .unwrap()
        .flatten()
        .collect();
    assert!(liegen.is_empty(), "liegen geblieben: {liegen:?}");
    let zeilen: Vec<serde_json::Value> = aus
        .lines()
        .filter(|z| z.starts_with('{'))
        .map(|z| serde_json::from_str(z).unwrap())
        .collect();
    let [schaetzung] = &zeilen[..] else {
        panic!("nicht genau eine JSON-Zeile:\n{aus}");
    };
    assert_eq!(schaetzung["phase"], "estimate", "{schaetzung}");
    assert_eq!(schaetzung["chunks"], 3, "{schaetzung}");
    assert_eq!(schaetzung["finished"], 1.0, "{schaetzung}");
    for feld in ["tiles", "bytes", "files", "s"] {
        let [unten, oben] = [0, 1].map(|i| schaetzung[feld][i].as_u64().unwrap());
        // Die Dauer einer so kleinen Welt rundet auf 0 s.
        assert!(
            unten <= oben && (feld == "s" || unten > 0),
            "{feld}: {schaetzung}"
        );
    }
    assert!(
        schaetzung["free_bytes"].as_u64().unwrap() > 0,
        "{schaetzung}"
    );
    assert_eq!(schaetzung["enough"], true, "{schaetzung}");
}

/// Über einem bestehenden Baum schätzt `--estimate` mit dessen nativen
/// Stufen, auch wenn der Aufruf keine nennt, und nennt seine Bytes als
/// Bestand. Mit `--size` zählt es höchstens die Kacheln des Fensters, und
/// der echte Lauf über dasselbe Fenster plant nicht mehr.
#[test]
fn schaetzung_ueber_bestand_und_fenster() {
    let welt = tempdir();
    common::write_world(welt.path(), &[(0, 0), (2, 2), (5, 1)], gelaende);
    let baum = neuer_baum("2x1-se");
    gelungen(&tiles(
        welt.path(),
        baum.path(),
        &["--scale", "16", "--native-levels", "1"],
    ));
    let wurzel = baum.path().parent().unwrap();
    let json = |ausgabe: &Output, phase: &str| -> serde_json::Value {
        let aus = String::from_utf8_lossy(&ausgabe.stdout);
        let zeile = aus
            .lines()
            .filter(|z| z.starts_with('{'))
            .map(|z| serde_json::from_str::<serde_json::Value>(z).unwrap())
            .rfind(|z| z["phase"] == phase && (phase != "prepass" || z.get("chunks").is_some()));
        zeile.unwrap_or_else(|| panic!("keine Zeile {phase}:\n{aus}"))
    };
    let lauf = |ziel: &Path, extra: &[&str]| {
        let mut args: Vec<&OsStr> = vec![
            OsStr::new("--world"),
            welt.path().as_os_str(),
            OsStr::new("--assets"),
            assets_ref(),
            OsStr::new("--tiles"),
            ziel.as_os_str(),
            OsStr::new("--scale"),
            OsStr::new("16"),
            OsStr::new("--progress"),
            OsStr::new("json"),
        ];
        args.extend(extra.iter().map(OsStr::new));
        gelungen(&cli(&args)).clone()
    };

    let ueber = json(&lauf(wurzel, &["--estimate"]), "estimate");
    assert_eq!(ueber["levels"], 1, "{ueber}");
    assert!(ueber["existing_bytes"].as_u64().unwrap() > 0, "{ueber}");

    // Ein Fenster aus einer Kachel, gerundet auf die gröbste native Stufe.
    let fenster = [
        "--center",
        "8",
        "8",
        "--size",
        "256",
        "--native-levels",
        "1",
    ];
    let neu = tempdir();
    let geschaetzt = json(
        &lauf(neu.path(), &[&fenster[..], &["--estimate"]].concat()),
        "estimate",
    );
    let [unten, oben] = [0, 1].map(|i| geschaetzt["tiles"][i].as_u64().unwrap());
    assert!(unten <= oben && oben <= 4 * 4, "{geschaetzt}");
    let geplant = json(&lauf(neu.path(), &fenster), "prepass")["tiles"]
        .as_u64()
        .unwrap();
    assert!(geplant <= oben, "geplant {geplant}, geschätzt {geschaetzt}");
}

/// Kopiert einen Ordner samt Unterordnern.
fn kopiere_ordner(von: &Path, nach: &Path) {
    std::fs::create_dir_all(nach).unwrap();
    for eintrag in std::fs::read_dir(von).unwrap().flatten() {
        let ziel = nach.join(eintrag.file_name());
        if eintrag.file_type().unwrap().is_dir() {
            kopiere_ordner(&eintrag.path(), &ziel);
        } else {
            std::fs::copy(eintrag.path(), &ziel).unwrap();
        }
    }
}

/// Ohne `--assets` nur mit Zustimmung: Die Meldung nennt den Text mit
/// Version und Grösse und den Schalter. Mit `--download-client-jar` und
/// einem Cache, in dem das Jar schon ausgepackt liegt, geht der Lauf nicht
/// ins Netz und nimmt Assets und Daten von dort, vor weiteren `--assets`.
/// Ein Cache unter `--tiles` bricht ab, bevor etwas geladen wird. Die
/// Schätzung geht mit der Zustimmung und dem Cache allein durch, wie aus
/// dem Assistenten.
#[test]
fn client_jar_nur_mit_zustimmung() {
    let welt = tempdir();
    common::write_world(welt.path(), &[(0, 0)], gelaende);
    // DataVersion 4903: ohne --client-version gilt 26.2.
    common::write_level_dat(welt.path());
    let baum = neuer_baum("2x1-se");
    let lauf = |extra: &[&OsStr]| {
        let mut args: Vec<&OsStr> = vec![
            OsStr::new("--world"),
            welt.path().as_os_str(),
            OsStr::new("--tiles"),
            baum.wurzel().as_os_str(),
            OsStr::new("--scale"),
            OsStr::new("8"),
            OsStr::new("--native-levels"),
            OsStr::new("9"),
        ];
        args.extend_from_slice(extra);
        cli(&args)
    };

    let ohne = lauf(&[]);
    assert!(!ohne.status.success());
    let fehler = String::from_utf8_lossy(&ohne.stderr);
    for teil in [
        "--download-client-jar",
        "Java Edition",
        "Minecraft 26.2 (39,2 MB)",
    ] {
        assert!(fehler.contains(teil), "{teil}: {fehler}");
    }
    assert!(
        !baum.path().exists(),
        "ohne Zustimmung schreibt der Lauf nichts"
    );

    let cache = tempdir();
    let jar = cache
        .path()
        .join("client-26.3-e877b6a07acd633fb3bb475002175cec036e7b87");
    kopiere_ordner(&assets(), &jar.join("assets"));
    kopiere_ordner(
        &PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("tests/fixtures/data-base"),
        &jar.join("data"),
    );
    let zustimmung = [
        OsStr::new("--download-client-jar"),
        OsStr::new("--client-version"),
        OsStr::new("26.3"),
        OsStr::new("--cache-dir"),
    ];
    let eigene = [OsStr::new("--assets"), assets_ref()];
    let mit = lauf(&[&zustimmung[..], &[cache.path().as_os_str()], &eigene[..]].concat());
    let ausgabe = String::from_utf8_lossy(&gelungen(&mit).stdout).into_owned();
    assert!(!ausgabe.contains("lade von"), "{ausgabe}");
    assert!(ausgabe.contains("Assets:     2 Wurzeln"), "{ausgabe}");
    let basis = ausgabe.find(&jar.join("assets").display().to_string());
    let eigen = ausgabe.find(&assets().display().to_string());
    assert!(basis.is_some() && basis < eigen, "{ausgabe}");
    assert!(baum.path().join("map.json").is_file());

    // Wie der Assistent: nur die Zustimmung und der Cache, ohne `--assets`
    // und ohne `--client-version`, also 26.2 aus level.dat. Die Schätzung
    // reicht beides an ihren Probelauf weiter (#202). Ohne Ordner für einen
    // Cache in der Umgebung, damit auch ein Probelauf ohne `--cache-dir`
    // nicht ins Netz geht.
    kopiere_ordner(
        &jar,
        &cache
            .path()
            .join("client-26.2-2dc72797acbc1b63fc16a11c4ac393605f453754"),
    );
    let schaetzung = Command::new(env!("CARGO_BIN_EXE_heroic-map-renderer"))
        .args([
            OsStr::new("--world"),
            welt.path().as_os_str(),
            OsStr::new("--tiles"),
            baum.wurzel().as_os_str(),
            OsStr::new("--scale"),
            OsStr::new("8"),
            OsStr::new("--gpu"),
            OsStr::new("off"),
            OsStr::new("--download-client-jar"),
            OsStr::new("--cache-dir"),
            cache.path().as_os_str(),
            OsStr::new("--estimate"),
        ])
        .env_remove("LOCALAPPDATA")
        .env_remove("XDG_CACHE_HOME")
        .env_remove("HOME")
        .output()
        .unwrap();
    let ausgabe = String::from_utf8_lossy(&gelungen(&schaetzung).stdout).into_owned();
    assert!(!ausgabe.contains("lade von"), "{ausgabe}");

    // Auch dort liegt das Jar schon: Kein Test darf ins Netz, auch nicht,
    // wenn die Prüfung fehlte.
    // Ebenso über `..` und unter Windows in anderer Schreibung.
    let mut unter = vec![
        baum.wurzel().join("cache"),
        baum.wurzel().join("x").join("..").join("cache2"),
    ];
    if cfg!(windows) {
        let gross = baum.wurzel().display().to_string().to_uppercase();
        unter.push(PathBuf::from(gross).join("cache3"));
    }
    for unter in unter {
        kopiere_ordner(cache.path(), &unter);
        let falsch = lauf(&[&zustimmung[..], &[unter.as_os_str()]].concat());
        assert!(!falsch.status.success(), "{}", unter.display());
        let fehler = String::from_utf8_lossy(&falsch.stderr);
        assert!(fehler.contains("liegt unter --tiles"), "{fehler}");
    }
}

/// `--flat` ist die einfarbige Ansicht: top-north bei scale 1 im eigenen
/// Ordner `top-north-s-flat` mit `look` `"flat"`, in `trees.json` neben
/// top-north bei scale 16, auf der CPU auch mit `--gpu on`, und `--resume`
/// geht. scale 1 gibt es nur so: `--scale 1` lehnt der Lauf ab, mit und
/// ohne top-north, und `--flat` geht weder mit `--scale` noch mit
/// `--camera`, `--direction`, `--cinematic` oder `--native-levels`.
/// Siehe docs/renderer/einfarbig.md.
#[test]
fn flat_ist_ein_eigener_baum() {
    let welt = tempdir();
    // Zwei Kacheln: Bei scale 1 trägt eine 16 × 16 Chunks.
    common::write_world(welt.path(), &[(15, 0), (16, 0)], gelaende);
    let flach = neuer_baum("top-north-s-flat");
    let wurzel = flach.wurzel();
    let lauf = export(welt.path(), flach.path(), &["--flat", "--gpu", "on"]);
    let log = String::from_utf8_lossy(&gelungen(&lauf).stdout).into_owned();
    assert!(
        log.contains("GPU:        aus, die einfarbige Ansicht zeichnet die CPU"),
        "{log}"
    );
    let info: serde_json::Value =
        serde_json::from_str(&std::fs::read_to_string(flach.path().join("map.json")).unwrap())
            .unwrap();
    assert_eq!(info["scale"], 1);
    assert_eq!(info["camera"], "top-north");
    assert_eq!(info["look"], "flat");
    gelungen(&export(
        welt.path(),
        &wurzel.join("top-north-s"),
        &["--camera", "top-north"],
    ));
    let liste: serde_json::Value =
        serde_json::from_str(&std::fs::read_to_string(wurzel.join("trees.json")).unwrap()).unwrap();
    assert_eq!(
        liste["trees"],
        serde_json::json!([
            {"path": "top-north-s", "camera": "top-north", "direction": "s", "look": "map"},
            {"path": "top-north-s-flat", "camera": "top-north", "direction": "s", "look": "flat"}
        ])
    );
    // Fortsetzen mit Inhalt: Der Lauf brach vor einer Stunde ab, zuletzt
    // schrieb er die erste Basiskachel. Die andere ist älter als die zwei
    // Minuten davor und bleibt stehen; der Baum gleicht danach einem neuen.
    let basis = kacheln(flach.path(), max_zoom(flach.path()));
    assert_eq!(basis.len(), 2, "zwei Basiskacheln");
    let damals = SystemTime::now() - Duration::from_secs(3600);
    for (i, pfad) in basis.values().enumerate() {
        setze_zeit(
            pfad,
            damals + Duration::from_secs(if i == 0 { 600 } else { 0 }),
        );
    }
    let lauf = export(welt.path(), flach.path(), &["--flat", "--resume"]);
    let log = String::from_utf8_lossy(&gelungen(&lauf).stdout).into_owned();
    assert!(
        log.contains("1 vorhandene Kacheln übersprungen (--resume)"),
        "{log}"
    );
    let neu = neuer_baum("top-north-s-flat");
    gelungen(&export(welt.path(), neu.path(), &["--flat"]));
    gleiche_baeume(flach.path(), neu.path(), "--flat --resume");

    let abgelehnt = |extra: &[&str]| {
        let mut args: Vec<&OsStr> = vec![
            OsStr::new("--world"),
            welt.path().as_os_str(),
            OsStr::new("--assets"),
            assets_ref(),
            OsStr::new("--tiles"),
            wurzel.as_os_str(),
        ];
        args.extend(extra.iter().map(OsStr::new));
        let ausgabe = cli(&args);
        assert!(!ausgabe.status.success(), "{extra:?}");
        String::from_utf8_lossy(&ausgabe.stderr).into_owned()
    };
    for extra in [
        &["--scale", "1"][..],
        &["--scale", "1", "--camera", "top-north"],
    ] {
        let meldung = abgelehnt(extra);
        assert!(
            meldung.contains("1 ist kleiner als 4"),
            "{extra:?}: {meldung}"
        );
    }
    for extra in [
        &["--flat", "--scale", "4"][..],
        &["--flat", "--camera", "top-north"],
        &["--flat", "--direction", "s"],
        &["--flat", "--cinematic"],
        &["--flat", "--native-levels", "0"],
    ] {
        let meldung = abgelehnt(extra);
        assert!(
            meldung.contains("cannot be used with"),
            "{extra:?}: {meldung}"
        );
    }
}

/// `--flat --update` zeichnet das Relief auch über den Rand einer Kachel:
/// Ein Block in der südlichen Reihe des Chunks (0, 15), z = 255, steigt; der
/// Pixel südlich davon, z = 256, liegt in der Kachel darunter und wird
/// dunkel. Danach gleicht der Baum einem neuen.
#[test]
fn flat_update_ueber_den_kachelrand() {
    let welt = tempdir();
    let chunks = [(0, 15), (0, 16)];
    let schreibe = |hoch: bool, stempel: u32| {
        common::write_world(welt.path(), &chunks, move |x, y, z| {
            match (y, hoch && x == 5 && z == 255) {
                (0, _) | (1, true) => "minecraft:stone",
                _ => "minecraft:air",
            }
        });
        common::setze_stempel(welt.path(), 0, 15, stempel);
        common::setze_stempel(welt.path(), 0, 16, 1);
    };
    schreibe(false, 1);
    let baum = neuer_baum("top-north-s-flat");
    gelungen(&export(welt.path(), baum.path(), &["--flat"]));
    let vorher = schnappschuss(baum.path());
    schreibe(true, 2);
    let lauf = export(welt.path(), baum.path(), &["--flat", "--update"]);
    let log = String::from_utf8_lossy(&gelungen(&lauf).stdout).into_owned();
    assert!(log.contains("Update:     1 Chunks geändert"), "{log}");
    let neu = neuer_baum("top-north-s-flat");
    gelungen(&export(welt.path(), neu.path(), &["--flat"]));
    gleiche_baeume(baum.path(), neu.path(), "--flat --update");
    // Gegenprobe: Die Kachel unter dem Rand hat sich wirklich geändert.
    let basis = max_zoom(neu.path());
    let unten = format!("{basis}/0/1.webp");
    assert_ne!(
        vorher.get(&unten),
        schnappschuss(neu.path()).get(&unten),
        "{unten}"
    );
}

/// `map.json` eines Baums als JSON.
fn karte_des_baums(dir: &Path) -> serde_json::Value {
    let text = std::fs::read_to_string(dir.join("map.json")).expect("map.json lesen");
    serde_json::from_str(&text).expect("map.json auswerten")
}

/// Alle Ausgabedateien ohne `map.json`.
fn ohne_map_json(dir: &Path) -> BTreeMap<String, Vec<u8>> {
    let mut alles = schnappschuss(dir);
    alles.remove("map.json");
    alles
}

/// Ohne `--quality` packt ein neuer Baum `good`, und `map.json` nennt es.
/// Jede Kachel bleibt verlustfreies WebP. An der Basis weicht je Kanal kein
/// Wert mehr als 2 von `maximal` ab, Alpha bleibt überall Bit für Bit, und
/// es wird wirklich zusammengelegt. Schicht und Rest des Reliefs bleiben
/// Pixel für Pixel, sie sind Daten für den Mod.
/// Siehe docs/entscheidungen/0143-stufen-farben-zusammenlegen.md.
#[test]
fn neuer_baum_ist_good() {
    let welt = tempdir();
    baue_update_welt(welt.path(), hell_am_hang, &[], 1);
    let oben = ["--camera", "top-north", "--scale", "8", "--relief", "slope"];
    let good = neuer_baum("top-north-s");
    let lauf = export(welt.path(), good.path(), &oben);
    let log = String::from_utf8_lossy(&gelungen(&lauf).stdout).into_owned();
    assert!(
        log.contains("Packen:     good, Farben je Kanal höchstens 2 daneben"),
        "{log}"
    );
    assert_eq!(karte_des_baums(good.path())["quality"], "good");
    let maximal = neuer_baum("top-north-s");
    let mit: Vec<&str> = oben
        .iter()
        .copied()
        .chain(["--quality", "maximal"])
        .collect();
    gelungen(&export(welt.path(), maximal.path(), &mit));
    assert_eq!(karte_des_baums(maximal.path())["quality"], "maximal");

    assert_eq!(dateien(good.path()), dateien(maximal.path()));
    let basis = format!("{}/", max_zoom(good.path()));
    let (mut geaendert, mut rest) = (0, 0);
    for rel in dateien(good.path()) {
        let pfad = good.path().join(&rel);
        assert_eq!(&std::fs::read(&pfad).unwrap()[12..16], b"VP8L", "{rel}");
        let (ist, soll) = (bild(&pfad), bild(&maximal.path().join(&rel)));
        if rel.starts_with("relief/") {
            assert_eq!(ist, soll, "{rel}");
            rest += usize::from(rel.starts_with("relief/rest/"));
            continue;
        }
        for (p, q) in ist.pixels().zip(soll.pixels()) {
            assert_eq!(p.0[3], q.0[3], "Alpha in {rel}");
            if rel.starts_with(&basis) {
                assert!(
                    (0..3).all(|k| p.0[k].abs_diff(q.0[k]) <= 2),
                    "{rel}: {:?} statt {:?}",
                    p.0,
                    q.0
                );
            }
            geaendert += usize::from(p != q);
        }
    }
    assert!(rest > 0, "kein Rest");
    assert!(geaendert > 0, "nichts zusammengelegt");
}

/// Ein Baum, dessen `map.json` keine Stufe nennt, stammt von vor den Stufen
/// und packt wie damals: schnell als `maximal`, mit `"compact": true` als
/// `maximal_compact`. Ein voller Lauf, ein Update und `--resume` ohne
/// `--quality` lassen ihn Byte für Byte wie einen neuen Baum dieser Stufe,
/// und `map.json` bekommt das Feld nicht.
/// Siehe docs/benutzung/map-json.md, „Packen“.
#[test]
fn alter_baum_bleibt_verlustfrei() {
    let welt = tempdir();
    baue_gelaende(welt.path());
    for stufe in ["maximal", "maximal_compact"] {
        let anlegen = ["--scale", "16", "--quality", stufe];
        let alt = neuer_baum("2x1-se");
        gelungen(&export(welt.path(), alt.path(), &anlegen));
        let mut info = karte_des_baums(alt.path());
        info.as_object_mut().unwrap().remove("quality");
        std::fs::write(
            alt.path().join("map.json"),
            serde_json::to_string_pretty(&info).unwrap(),
        )
        .unwrap();
        for extra in [
            &["--scale", "16"][..],
            &["--scale", "16", "--update"],
            &["--scale", "16", "--resume"],
        ] {
            gelungen(&export(welt.path(), alt.path(), extra));
            let karte = karte_des_baums(alt.path());
            assert_eq!(karte.get("quality"), None, "{stufe} {extra:?}");
            assert_eq!(
                karte.get("compact").is_some(),
                stufe == "maximal_compact",
                "{stufe} {extra:?}"
            );
        }
        let soll = neuer_baum("2x1-se");
        gelungen(&export(welt.path(), soll.path(), &anlegen));
        assert_eq!(
            ohne_map_json(alt.path()),
            ohne_map_json(soll.path()),
            "{stufe}"
        );
    }
}

/// `--compact` und `--quality` schliessen sich aus: zusammen lehnt der
/// Renderer sie ab, bevor er etwas schreibt.
/// Siehe docs/benutzung/map-json.md, „Die Stufe“.
#[test]
fn compact_und_quality_zusammen_abgelehnt() {
    let welt = tempdir();
    baue_gelaende(welt.path());
    let baum = neuer_baum("2x1-se");
    let lauf = export(
        welt.path(),
        baum.path(),
        &["--scale", "16", "--compact", "--quality", "good"],
    );
    let fehler = String::from_utf8_lossy(&lauf.stderr);
    assert!(!lauf.status.success(), "{fehler}");
    assert!(
        fehler.contains("--compact") && fehler.contains("--quality"),
        "{fehler}"
    );
    assert!(!baum.path().join("map.json").exists());
}

/// Ein Lauf schreibt `map.json` vor der ersten Kachel: Bricht der erste Lauf
/// eines Baums nach seiner ersten neuen Kachel ab, steht seine Stufe schon
/// dort. `--resume` ohne `--quality` packt dann weiter verlustfrei, nicht die
/// Vorgabe, und der Baum gleicht danach einem vollen Lauf mit `--quality
/// maximal`.
/// Siehe docs/benutzung/map-json.md, „Packen“.
#[test]
fn abbruch_nach_der_ersten_kachel_behaelt_die_stufe() {
    let welt = tempdir();
    baue_gelaende(welt.path());
    let maximal = ["--scale", "16", "--quality", "maximal"];
    let baum = neuer_baum("2x1-se");
    let abbruch = update_mit_abbruch(welt.path(), baum.path(), &maximal, "basis-1");
    assert!(
        !abbruch.status.success(),
        "{}",
        String::from_utf8_lossy(&abbruch.stderr)
    );
    assert_eq!(karte_des_baums(baum.path())["quality"], "maximal");
    gelungen(&export(
        welt.path(),
        baum.path(),
        &["--scale", "16", "--resume"],
    ));
    assert_eq!(karte_des_baums(baum.path())["quality"], "maximal");
    let soll = neuer_baum("2x1-se");
    gelungen(&export(welt.path(), soll.path(), &maximal));
    gleiche_baeume(baum.path(), soll.path(), "fortgesetzt");
}

/// Eine andere Stufe nimmt nur ein voller Lauf: Ein Update mit anderem
/// `--quality` bricht vor der ersten Kachel ab und sagt es mit dem Satz,
/// den das Plugin liest; ohne den Schalter behält der Baum seine Stufe. Ein
/// voller Lauf stellt um, zeichnet jede Kachel neu und gleicht danach einem
/// neuen Baum. `--compact-tree` lehnt einen Baum unter `maximal_compact` ab.
/// Siehe docs/benutzung/map-json.md, „Packen“.
#[test]
fn qualitaet_wechselt_nur_im_vollen_lauf() {
    let welt = tempdir();
    baue_gelaende(welt.path());
    let baum = neuer_baum("2x1-se");
    gelungen(&export(
        welt.path(),
        baum.path(),
        &["--scale", "16", "--quality", "maximal"],
    ));

    let update = export(
        welt.path(),
        baum.path(),
        &["--scale", "16", "--update", "--quality", "good"],
    );
    let fehler = String::from_utf8_lossy(&update.stderr);
    assert!(!update.status.success(), "{fehler}");
    assert!(
        fehler.contains("Error: Qualität:")
            && fehler.contains("packt maximal, dieser Lauf will good")
            && fehler.contains("stellt nicht um"),
        "{fehler}"
    );
    gelungen(&export(
        welt.path(),
        baum.path(),
        &["--scale", "16", "--update"],
    ));
    assert_eq!(karte_des_baums(baum.path())["quality"], "maximal");

    let voll = export(
        welt.path(),
        baum.path(),
        &["--scale", "16", "--quality", "good"],
    );
    let log = String::from_utf8_lossy(&gelungen(&voll).stdout).into_owned();
    assert!(
        log.contains("packt maximal, dieser Lauf packt good und jede Kachel neu"),
        "{log}"
    );
    assert_eq!(karte_des_baums(baum.path())["quality"], "good");
    let neu = neuer_baum("2x1-se");
    gelungen(&export(welt.path(), neu.path(), &["--scale", "16"]));
    gleiche_baeume(baum.path(), neu.path(), "umgestellt");

    let verdichten = cli(&[OsStr::new("--compact-tree"), baum.path().as_os_str()]);
    let fehler = String::from_utf8_lossy(&verdichten.stderr);
    assert!(!verdichten.status.success(), "{fehler}");
    assert!(
        fehler.contains(
            "packt good: --repack und --compact-tree packen nur einen Baum mit maximal oder maximal_compact um"
        ),
        "{fehler}"
    );
}

/// Die Stadt: Sie packt die Chunks am Ursprung mit `maximal_compact`, mit
/// einem Loch über dem fernen Chunk (28, 0); so, wie das Plugin sie schreibt.
const STADT: &str = r#"{"id":"test:staedte/stadt","quality":"maximal_compact","polygons":[{"outer":[[0,0],[464,0],[464,32],[0,32]],"holes":[[[448,0],[464,0],[464,16],[448,16]]]}]}"#;

/// Ein Vorort in der Stadt, über dem Chunk (0, 1), mit `good`; sortiert
/// steht er vor der Stadt.
const VORORT: &str = r#"{"id":"test:staedte/vorort","quality":"good","polygons":[{"outer":[[0,16],[16,16],[16,32],[0,32]]}]}"#;

/// Derselbe Vorort mit `small`; sortiert steht er hinter der Stadt.
const VORORT_KLEIN: &str = r#"{"id":"test:staedte/klein","quality":"small","polygons":[{"outer":[[0,16],[16,16],[16,32],[0,32]]}]}"#;

/// Die Stadt, verschoben auf den fernen Chunk.
const VERSCHOBEN: &str = r#"{"id":"test:staedte/stadt","quality":"maximal_compact","polygons":[{"outer":[[448,0],[464,0],[464,16],[448,16]]}]}"#;

/// Ein Gebiet nur über dem Chunk (0, 0).
const ECKE: &str = r#"{"id":"test:staedte/ecke","quality":"maximal_compact","polygons":[{"outer":[[0,0],[16,0],[16,16],[0,16]]}]}"#;

/// Die Treppen aus [`gelaende`] ganz aus Stein, denn nur dichte Blöcke geben
/// ein K. Mit `schacht` einer in (1, 0), neben der Ecke, bis auf Stein bei
/// y = −60: Das K des Chunks sinkt von 0 auf −4, der Kasten über der Ecke
/// reicht 64 Blöcke tiefer. Der Schacht bekommt einen neuen Stempel.
fn baue_stein(welt: &Path, schacht: bool) {
    fn stein(x: i32, y: i32, z: i32) -> &'static str {
        match gelaende(x, y, z) {
            "minecraft:air" => "minecraft:air",
            _ if y < 0 => "minecraft:air",
            _ => "minecraft:stone",
        }
    }
    fn mit_schacht(x: i32, y: i32, z: i32) -> &'static str {
        match (x, y, z) {
            (30, -60, 8) => "minecraft:stone",
            (30, -59.., 8) => "minecraft:air",
            _ => stein(x, y, z),
        }
    }
    let block: fn(i32, i32, i32) -> &'static str = if schacht { mit_schacht } else { stein };
    common::write_world_sections(welt, &UPDATE_CHUNKS, -4..=7, block, |_, _| None);
    if schacht {
        common::setze_stempel(welt, 1, 0, 2);
    }
}

/// Legt in `dir` eine Datei mit diesen Gebieten an.
fn gebiete_datei(dir: &Path, name: &str, gebiete: &[&str]) -> String {
    let pfad = dir.join(name);
    std::fs::write(
        &pfad,
        format!(r#"{{"v":1,"areas":[{}]}}"#, gebiete.join(",")),
    )
    .unwrap();
    pfad.to_str().unwrap().to_string()
}

/// Ein Gebiet hebt die Kacheln, die es zeigen, auf seine Stufe, je Kachel
/// die höchste: In einem Baum `minimal` mit der Stadt und zwei Vororten
/// darin, einer sortiert davor und einer dahinter, gleicht jede Kachel der
/// Basis und der nativen Stufen der eines Baums ganz in `maximal_compact`
/// oder ganz in `minimal`, keine einem in `good` oder `small`.
/// Die Kacheln des fernen Chunks im Loch packen wie der Baum. Eine Kachel
/// der nativen Stufen packt wie die höchste Basiskachel unter ihr. Im iso
/// und von oben.
/// Siehe docs/entscheidungen/0145-gebiete-mit-eigener-stufe.md.
#[test]
fn gebiet_packt_mit_seiner_stufe() {
    let welt = tempdir();
    baue_gelaende(welt.path());
    let fern = tempdir();
    common::write_world_sections(fern.path(), &[(28, 0)], 0..=7, mit_dach, |_, _| None);
    let ablage = tempdir();
    let datei = gebiete_datei(
        ablage.path(),
        "gebiete.json",
        &[VORORT_KLEIN, STADT, VORORT],
    );
    for kamera in [
        &["--scale", "16"][..],
        &["--scale", "8", "--camera", "top-north"],
    ] {
        let mit = |stufe: &'static str| -> Vec<&str> {
            kamera.iter().copied().chain(["--quality", stufe]).collect()
        };
        let name = baum_name(kamera);
        let baum = neuer_baum(&name);
        let mut args = mit("minimal");
        args.extend(["--quality-areas", datei.as_str()]);
        let log =
            String::from_utf8_lossy(&gelungen(&tiles(welt.path(), baum.path(), &args)).stdout)
                .into_owned();
        assert!(
            log.contains("Basiskacheln packen besser als minimal"),
            "{log}"
        );
        let soll = |welt: &Path, stufe| {
            let b = neuer_baum(&name);
            gelungen(&tiles(welt, b.path(), &mit(stufe)));
            b
        };
        let kompakt = soll(welt.path(), "maximal_compact");
        let klein = soll(welt.path(), "minimal");
        let nur_fern = soll(fern.path(), "minimal");
        let basis = max_zoom(baum.path());
        let nativ = karte_des_baums(baum.path())["nativeLevels"]
            .as_u64()
            .unwrap() as u32;
        assert!(nativ > 0, "{name}: keine native Stufe zu prüfen");
        let alle: Vec<TileId> = kacheln(baum.path(), basis).into_keys().collect();
        let (mut gehoben, mut nicht) = (Vec::new(), Vec::new());
        for z in (basis - nativ..=basis).rev() {
            let auf = |menge: &[TileId]| -> std::collections::BTreeSet<TileId> {
                menge
                    .iter()
                    .map(|t| (z..basis).fold(*t, |t, _| t.parent()))
                    .collect()
            };
            let hoch = auf(&gehoben);
            let offen: Vec<TileId> = alle
                .iter()
                .filter(|t| !nicht.contains(*t))
                .copied()
                .collect();
            let offen = auf(&offen);
            let (k, s) = (kacheln(kompakt.path(), z), kacheln(klein.path(), z));
            for (tile, pfad) in kacheln(baum.path(), z) {
                let bytes = std::fs::read(&pfad).unwrap();
                let wie = |soll: &BTreeMap<TileId, PathBuf>| {
                    soll.get(&tile)
                        .is_some_and(|p| std::fs::read(p).unwrap() == bytes)
                };
                let (wie_k, wie_s) = (wie(&k), wie(&s));
                assert!(
                    wie_k || wie_s,
                    "{name}: Zoom {z}, {tile:?} packt weder wie maximal_compact noch wie minimal"
                );
                if z == basis {
                    if !wie_s {
                        gehoben.push(tile);
                    } else if !wie_k {
                        nicht.push(tile);
                    }
                } else {
                    assert!(
                        !hoch.contains(&tile) || wie_k,
                        "{name}: Zoom {z}, {tile:?} nicht gehoben"
                    );
                    assert!(
                        offen.contains(&tile) || wie_s,
                        "{name}: Zoom {z}, {tile:?} gehoben"
                    );
                }
            }
        }
        assert!(!gehoben.is_empty(), "{name}: nichts gehoben");
        assert!(!nicht.is_empty(), "{name}: alles gehoben");
        for tile in kacheln(nur_fern.path(), basis).keys() {
            assert!(!gehoben.contains(tile), "{name}: {tile:?} im Loch gehoben");
        }
    }
}

/// Ein Update mit Gebieten gleicht Byte für Byte einem vollen Lauf mit
/// denselben Gebieten: wenn sich die Stadt verschiebt, wenn sie wegfällt,
/// wenn sie neu kommt, wenn sich Chunks in ihr ändern, ohne den Schalter
/// mit den gemerkten Gebieten, und wenn ein Chunk neben einem Gebiet tiefer
/// wird und dessen Kasten mitzieht. Ändert sich nur die Datei, zeichnet
/// das Update nur die Kacheln mit neuer Stufe. Die Kopie im Baum hat keine
/// `id`; ohne Gebiete fällt sie weg. Im iso und von oben.
/// Siehe docs/entscheidungen/0145-gebiete-mit-eigener-stufe.md.
#[test]
fn update_mit_gebieten_gleicht_einem_vollen_lauf() {
    let ablage = tempdir();
    let stadt = gebiete_datei(ablage.path(), "stadt.json", &[STADT]);
    let verschoben = gebiete_datei(ablage.path(), "verschoben.json", &[VERSCHOBEN]);
    let keine = gebiete_datei(ablage.path(), "keine.json", &[]);
    let ecke = gebiete_datei(ablage.path(), "ecke.json", &[ECKE]);
    for kamera in [
        &["--scale", "16"][..],
        &["--scale", "8", "--camera", "top-north"],
    ] {
        let welt = tempdir();
        baue_gelaende(welt.path());
        let name = baum_name(kamera);
        fn mit<'a>(kamera: &[&'a str], datei: Option<&'a str>, update: bool) -> Vec<&'a str> {
            let mut args: Vec<&str> = kamera
                .iter()
                .copied()
                .chain(["--quality", "small"])
                .collect();
            args.extend(datei.into_iter().flat_map(|d| ["--quality-areas", d]));
            args.extend(update.then_some("--update"));
            args
        }
        let voll = |welt: &Path, datei: Option<&str>| {
            let b = neuer_baum(&name);
            gelungen(&tiles(welt, b.path(), &mit(kamera, datei, false)));
            b
        };
        // Ein Chunk neben dem Gebiet wird tiefer: Sein K sinkt, und der
        // Kasten über (0, 0) reicht tiefer. Das Update gleicht einem vollen
        // Lauf, denn sein Gebiet fasst die Kästen der Nachbarn.
        let tief = tempdir();
        baue_stein(tief.path(), false);
        let baum = neuer_baum(&name);
        gelungen(&tiles(
            tief.path(),
            baum.path(),
            &mit(kamera, Some(&ecke), false),
        ));
        baue_stein(tief.path(), true);
        gelungen(&tiles(tief.path(), baum.path(), &mit(kamera, None, true)));
        let soll = voll(tief.path(), Some(&ecke));
        gleiche_baeume(baum.path(), soll.path(), &format!("{name}, Nachbar tiefer"));

        let baum = neuer_baum(&name);
        gelungen(&tiles(
            welt.path(),
            baum.path(),
            &mit(kamera, Some(&stadt), false),
        ));
        let kopie = std::fs::read_to_string(baum.path().join("gebiete.json")).unwrap();
        assert!(
            !kopie.contains("id") && kopie.contains("maximal_compact"),
            "{kopie}"
        );

        for (datei, was) in [
            (&verschoben, "verschoben"),
            (&keine, "weg"),
            (&stadt, "neu"),
        ] {
            let log = String::from_utf8_lossy(
                &gelungen(&tiles(
                    welt.path(),
                    baum.path(),
                    &mit(kamera, Some(datei), true),
                ))
                .stdout,
            )
            .into_owned();
            assert!(
                log.contains("Update:     0 Chunks geändert, dazu ")
                    && log.contains("Basiskacheln mit neuer Stufe aus den Gebieten"),
                "{name}, {was}: {log}"
            );
            let soll = voll(welt.path(), (was != "weg").then_some(datei.as_str()));
            gleiche_baeume(baum.path(), soll.path(), &format!("{name}, {was}"));
            assert_eq!(
                baum.path().join("gebiete.json").exists(),
                was != "weg",
                "{name}, {was}"
            );
        }

        baue_aenderungen(welt.path());
        gelungen(&tiles(welt.path(), baum.path(), &mit(kamera, None, true)));
        let soll = voll(welt.path(), Some(&stadt));
        gleiche_baeume(
            baum.path(),
            soll.path(),
            &format!("{name}, Chunks geändert"),
        );
        let log = String::from_utf8_lossy(
            &gelungen(&tiles(
                welt.path(),
                baum.path(),
                &mit(kamera, Some(&stadt), true),
            ))
            .stdout,
        )
        .into_owned();
        assert!(
            log.contains("Update:     nichts zu zeichnen"),
            "{name}: {log}"
        );
        gleiche_baeume(
            baum.path(),
            soll.path(),
            &format!("{name}, gleiche Gebiete"),
        );
    }
}

/// Ohne Gebiete tut ein Lauf nichts dafür: Er legt keine `gebiete*.json` an
/// und nennt keine Gebiete, im vollen Lauf wie im Update.
#[test]
fn ohne_gebiete_nichts_dafuer() {
    let welt = tempdir();
    baue_gelaende(welt.path());
    let baum = neuer_baum("2x1-se");
    for extra in [&["--scale", "16"][..], &["--scale", "16", "--update"]] {
        let log =
            String::from_utf8_lossy(&gelungen(&export(welt.path(), baum.path(), extra)).stdout)
                .into_owned();
        assert!(!log.contains("Gebiete:"), "{extra:?}: {log}");
        baue_aenderungen(welt.path());
    }
    let namen: Vec<String> = std::fs::read_dir(baum.path())
        .unwrap()
        .flatten()
        .map(|e| e.file_name().to_string_lossy().into_owned())
        .collect();
    assert!(!namen.iter().any(|n| n.starts_with("gebiete")), "{namen:?}");
}

/// Ein abgebrochener Lauf hält seine Gebiete fest: `--resume` ohne den
/// Schalter setzt mit ihnen fort, mit anderen setzt er nicht fort und
/// zeichnet wie ohne `--resume`. Ein abgebrochenes Update hinterlässt seine
/// Kacheln mit neuer Stufe im offenen Gebiet; das nächste Update ohne
/// Schalter nimmt die Gebiete des abgebrochenen. Danach gleicht der Baum
/// jeweils einem vollen Lauf mit den Gebieten, die zuletzt galten.
#[test]
fn gebiete_nach_abbruch() {
    let welt = tempdir();
    baue_gelaende(welt.path());
    let ablage = tempdir();
    let stadt = gebiete_datei(ablage.path(), "stadt.json", &[STADT]);
    let verschoben = gebiete_datei(ablage.path(), "verschoben.json", &[VERSCHOBEN]);
    fn mit<'a>(datei: Option<&'a str>, weiter: &[&'a str]) -> Vec<&'a str> {
        let mut args = vec!["--scale", "16", "--quality", "small"];
        args.extend(datei.into_iter().flat_map(|d| ["--quality-areas", d]));
        args.extend(weiter);
        args
    }
    let voll = |datei: &str| {
        let b = neuer_baum("2x1-se");
        gelungen(&export(welt.path(), b.path(), &mit(Some(datei), &[])));
        b
    };
    let abbrechen = |baum: &Path, args: &[&str]| {
        let aus = update_mit_abbruch(welt.path(), baum, args, "basis-1");
        assert!(
            !aus.status.success(),
            "{}",
            String::from_utf8_lossy(&aus.stdout)
        );
        assert!(baum.join("gebiete-neu.json").exists());
    };

    let baum = neuer_baum("2x1-se");
    abbrechen(baum.path(), &mit(Some(&stadt), &[]));
    gelungen(&export(welt.path(), baum.path(), &mit(None, &["--resume"])));
    gleiche_baeume(
        baum.path(),
        voll(&stadt).path(),
        "fortgesetzt ohne Schalter",
    );
    assert!(!baum.path().join("gebiete-neu.json").exists());

    let baum = neuer_baum("2x1-se");
    abbrechen(baum.path(), &mit(Some(&stadt), &[]));
    let log = String::from_utf8_lossy(
        &gelungen(&export(
            welt.path(),
            baum.path(),
            &mit(Some(&verschoben), &["--resume"]),
        ))
        .stdout,
    )
    .into_owned();
    assert!(
        log.contains("nennt andere Gebiete als der abgebrochene Lauf"),
        "{log}"
    );
    gleiche_baeume(
        baum.path(),
        voll(&verschoben).path(),
        "fortgesetzt mit anderen",
    );

    let baum = voll(&stadt);
    abbrechen(baum.path(), &mit(Some(&verschoben), &["--update"]));
    gelungen(&export(welt.path(), baum.path(), &mit(None, &["--update"])));
    gleiche_baeume(baum.path(), voll(&verschoben).path(), "Update nach Abbruch");
}

/// Fehlt die Datei mit Gebieten, ist sie kaputt, grösser als 64 MiB oder
/// nennt sie eine Stufe, die es nicht gibt, bricht der Lauf ab, bevor er
/// etwas schreibt. `--compact-tree` lehnt einen Baum mit Gebieten ab,
/// `--pyramid` einen mit Gebieten ohne `stand.bin`.
#[test]
fn gebiete_datei_bricht_ab() {
    let welt = tempdir();
    baue_gelaende(welt.path());
    let ablage = tempdir();
    let kaputt = ablage.path().join("kaputt.json");
    std::fs::write(&kaputt, b"{\"v\":1,\"areas\":[").unwrap();
    let gross = ablage.path().join("gross.json");
    std::fs::File::create(&gross)
        .unwrap()
        .set_len((64 << 20) + 1)
        .unwrap();
    let unbekannt = gebiete_datei(
        ablage.path(),
        "unbekannt.json",
        &[r#"{"id":"x","quality":"besser","polygons":[]}"#],
    );
    let fehlt = ablage.path().join("fehlt.json");
    for (datei, grund) in [
        (fehlt.to_str().unwrap(), "lesen"),
        (kaputt.to_str().unwrap(), "ist keine Datei mit Gebieten"),
        (gross.to_str().unwrap(), "mehr als 64 MiB"),
        (unbekannt.as_str(), "die Stufe „besser“ gibt es nicht"),
    ] {
        let baum = neuer_baum("2x1-se");
        let aus = export(
            welt.path(),
            baum.path(),
            &["--scale", "16", "--quality-areas", datei],
        );
        let fehler = String::from_utf8_lossy(&aus.stderr);
        assert!(!aus.status.success(), "{datei}: {fehler}");
        assert!(
            fehler.contains("Error: Gebiete:") && fehler.contains(grund),
            "{datei}: {fehler}"
        );
        assert!(!baum.path().exists(), "{datei}: geschrieben");
    }

    let stadt = gebiete_datei(
        ablage.path(),
        "stadt.json",
        &[STADT.replace("maximal_compact", "maximal").as_str()],
    );
    let baum = neuer_baum("2x1-se");
    gelungen(&export(
        welt.path(),
        baum.path(),
        &[
            "--scale",
            "16",
            "--quality",
            "maximal_compact",
            "--quality-areas",
            &stadt,
        ],
    ));
    // --compact-tree packt nach den Gebieten: Die Stadt in `maximal` bleibt
    // schnell gepackt, der Rest ist schon kompakt.
    let vorher = schnappschuss(baum.path());
    gelungen(&cli(&[
        OsStr::new("--compact-tree"),
        baum.path().as_os_str(),
    ]));
    assert_eq!(schnappschuss(baum.path()), vorher);
    std::fs::remove_file(baum.path().join("stand.bin")).unwrap();
    for schalter in [
        &[OsStr::new("--pyramid"), baum.path().as_os_str()][..],
        &[
            OsStr::new("--repack"),
            baum.path().as_os_str(),
            OsStr::new("--quality"),
            OsStr::new("good"),
        ],
    ] {
        let aus = cli(schalter);
        let fehler = String::from_utf8_lossy(&aus.stderr);
        assert!(!aus.status.success(), "{fehler}");
        assert!(
            fehler.contains("Error: Gebiete:")
                && fehler.contains("--pyramid und --repack kennen ohne Stand"),
            "{fehler}"
        );
    }
}

/// Auch mit einem Gebiet ist, was im Speicher entsteht, Byte für Byte, was
/// `--pyramid` von der Platte baut: Es kennt die Stufen aus `gebiete.json`
/// und dem Stand.
#[test]
fn feine_stufen_im_speicher_mit_gebiet() {
    let welt = weite_welt();
    let ablage = tempdir();
    let stadt = gebiete_datei(
        ablage.path(),
        "stadt.json",
        &[r#"{"quality":"maximal_compact","polygons":[{"outer":[[0,0],[40,0],[40,40],[0,40]]}]}"#],
    );
    let args = [
        "--scale",
        "32",
        "--native-levels",
        "0",
        "--quality",
        "small",
        "--quality-areas",
        &stadt,
    ];
    let out = neuer_baum("2x1-se");
    let meldung =
        String::from_utf8_lossy(&gelungen(&export_auf(1, welt.path(), out.path(), &args)).stdout)
            .into_owned();
    assert!(meldung.contains(IM_SPEICHER), "{meldung}");
    assert!(
        meldung.contains("Basiskacheln packen besser als small"),
        "{meldung}"
    );
    assert_eq!(
        schnappschuss(out.path()),
        von_der_platte(out.path(), max_zoom(out.path()))
    );
}

/// Schicht und Rest des Reliefs bleiben auch in einem Gebiet, wie sie ohne
/// wären: In einem Baum `small` mit der Stadt in `maximal` gleichen sie Byte
/// für Byte denen desselben Baums ohne Gebiet, die Basis nicht.
#[test]
fn schicht_bleibt_in_gebieten_wie_ohne() {
    let welt = tempdir();
    baue_gelaende(welt.path());
    let ablage = tempdir();
    let maximal = STADT.replace("maximal_compact", "maximal");
    let stadt = gebiete_datei(ablage.path(), "stadt.json", &[maximal.as_str()]);
    let extra = [
        "--scale",
        "8",
        "--camera",
        "top-north",
        "--relief",
        "slope",
        "--quality",
        "small",
    ];
    let mit: Vec<&str> = extra
        .iter()
        .copied()
        .chain(["--quality-areas", stadt.as_str()])
        .collect();
    let (baum, ohne) = (neuer_baum("top-north-s"), neuer_baum("top-north-s"));
    gelungen(&tiles(welt.path(), baum.path(), &mit));
    gelungen(&tiles(welt.path(), ohne.path(), &extra));
    let teile = |b: &Path| -> (BTreeMap<String, Vec<u8>>, BTreeMap<String, Vec<u8>>) {
        schnappschuss(b)
            .into_iter()
            .partition(|(rel, _)| rel.starts_with("relief/"))
    };
    let ((schicht, basis), (schicht_ohne, basis_ohne)) = (teile(baum.path()), teile(ohne.path()));
    assert!(!schicht.is_empty());
    assert_eq!(schicht, schicht_ohne);
    assert_ne!(basis, basis_ohne);
}

/// Ein Gebiet für die Tests von `--repack`: der Chunk (2, 2) in
/// `maximal_compact`. Es endet nicht an den Grenzen der nativen Kacheln:
/// Eine native Kachel über ihm bleibt verlustfrei, während Kinder von ihr
/// Farben zusammenlegen.
const MITTE: &str =
    r#"{"quality":"maximal_compact","polygons":[{"outer":[[32,32],[48,32],[48,48],[32,48]]}]}"#;

/// `--repack` mit `--quality`: packt den Baum in `baum` um.
fn umpacken(baum: &Path, stufe: &str, abbruch: Option<&str>) -> Output {
    let mut befehl = Command::new(env!("CARGO_BIN_EXE_heroic-map-renderer"));
    befehl.arg("--repack").arg(baum).args(["--quality", stufe]);
    if let Some(wann) = abbruch {
        befehl.env("HEROIC_ABBRUCH", wann);
    }
    befehl.output().expect("heroic-map-renderer starten")
}

/// `--repack` packt einen Baum in `maximal_compact` auf jede Stufe um und
/// einen in `maximal` auf `good` und `maximal_compact`: Danach gleicht er
/// Byte für Byte einem vollen Lauf mit dieser Stufe, im iso und von oben,
/// je mit einer nativen Stufe, ohne und mit einem Gebiet. Die Datei des
/// Umpackens ist danach weg.
/// Siehe docs/entscheidungen/0146-umpacken.md.
#[test]
fn umpacken_gleicht_einem_vollen_lauf() {
    let welt = weite_welt();
    let ablage = tempdir();
    let mitte = gebiete_datei(ablage.path(), "mitte.json", &[MITTE]);
    for kamera in [
        &["--scale", "16", "--native-levels", "1"][..],
        &[
            "--scale",
            "8",
            "--camera",
            "top-north",
            "--native-levels",
            "1",
        ],
    ] {
        let name = baum_name(kamera);
        for gebiet in [None, Some(mitte.as_str())] {
            let lauf = |stufe: &str| {
                let b = neuer_baum(&name);
                let mut args: Vec<&str> = kamera.to_vec();
                args.extend(["--quality", stufe]);
                args.extend(gebiet.into_iter().flat_map(|d| ["--quality-areas", d]));
                gelungen(&tiles(welt.path(), b.path(), &args));
                b
            };
            for (quelle, ziele) in [
                (
                    "maximal_compact",
                    &["minimal", "small", "good", "maximal", "maximal_compact"][..],
                ),
                ("maximal", &["good", "maximal_compact"]),
            ] {
                let ausgang = lauf(quelle);
                for ziel in ziele {
                    let baum = neuer_baum(&name);
                    // Die ganze Wurzel, mit den Höhen neben dem Baum.
                    kopiere_ordner(
                        ausgang.path().parent().unwrap(),
                        baum.path().parent().unwrap(),
                    );
                    gelungen(&umpacken(baum.path(), ziel, None));
                    let was = format!("{name}, {quelle} nach {ziel}, Gebiet {}", gebiet.is_some());
                    gleiche_baeume(baum.path(), lauf(ziel).path(), &was);
                    assert!(!baum.path().join("repack-offen.json").exists(), "{was}");
                }
            }
        }
    }
}

/// Ein Baum mit `good` nach dem Update eines Renderers von vor den Stufen:
/// Jede Kachel mit geradem x ist verlustfrei ohne Vorstufe gepackt,
/// `map.json` nennt keine Stufe mehr. `--repack --quality good` macht ihn
/// Byte für Byte zu einem vollen Lauf mit `good`; ein zweites Zusammenlegen
/// ändert keinen Pixel.
/// Siehe docs/entscheidungen/0146-umpacken.md, „Folgen“.
#[test]
fn umpacken_nach_einem_aelteren_renderer() {
    let welt = weite_welt();
    let kamera = ["--scale", "16", "--native-levels", "1"];
    let name = baum_name(&kamera);
    let lauf = |stufe: &str| {
        let b = neuer_baum(&name);
        let args: Vec<&str> = kamera.iter().copied().chain(["--quality", stufe]).collect();
        gelungen(&tiles(welt.path(), b.path(), &args));
        b
    };
    let (gut, roh) = (lauf("good"), lauf("maximal"));
    let baum = neuer_baum(&name);
    kopiere_ordner(gut.path().parent().unwrap(), baum.path().parent().unwrap());
    let kacheln = dateien(roh.path());
    let gerade = |rel: &String| rel.split('/').nth(1).unwrap().parse::<i32>().unwrap() % 2 == 0;
    for rel in kacheln.iter().filter(|rel| gerade(rel)) {
        std::fs::copy(roh.path().join(rel), baum.path().join(rel)).unwrap();
    }
    let karte = baum.path().join("map.json");
    let mut info: serde_json::Value =
        serde_json::from_slice(&std::fs::read(&karte).unwrap()).unwrap();
    assert_eq!(
        info.as_object_mut().unwrap().remove("quality"),
        Some("good".into())
    );
    std::fs::write(&karte, serde_json::to_vec_pretty(&info).unwrap()).unwrap();
    // Gemischt: Kacheln ohne Vorstufe und welche, deren Farben schon
    // zusammengelegt sind.
    let (ist, soll, ohne) = (
        schnappschuss(baum.path()),
        schnappschuss(gut.path()),
        schnappschuss(roh.path()),
    );
    let anders = |rel: &&String| soll[*rel] != ohne[*rel];
    assert!(
        kacheln
            .iter()
            .filter(anders)
            .any(|rel| gerade(rel) && ist[rel] != soll[rel])
    );
    assert!(
        kacheln
            .iter()
            .filter(anders)
            .any(|rel| !gerade(rel) && ist[rel] == soll[rel])
    );

    gelungen(&umpacken(baum.path(), "good", None));
    gleiche_baeume(baum.path(), gut.path(), "nach einem älteren Renderer");
}

/// Bricht `--repack` mitten in einem Block ab, setzt ein neuer Aufruf fort:
/// Was seit dem Beginn geschrieben wurde, gilt als umgepackt, auch ohne
/// Hashes. Danach gleicht der Baum einem vollen Lauf. Ebenso, wenn
/// zwischen Abbruch und Fortsetzen ein Update Chunks neu zeichnet, und wenn
/// der Baum keine Hashes hat. Ein voller Lauf räumt ein offenes Umpacken
/// weg, ein Aufruf mit anderem Ziel bricht ab.
/// Siehe docs/entscheidungen/0146-umpacken.md.
#[test]
fn umpacken_nach_abbruch() {
    let kamera = ["--scale", "16", "--native-levels", "1"];
    let name = baum_name(&kamera);
    let mit = |stufe: &'static str, extra: &[&'static str]| -> Vec<&'static str> {
        kamera
            .iter()
            .copied()
            .chain(["--quality", stufe])
            .chain(extra.iter().copied())
            .collect()
    };
    for (fall, ohne_hashes, update) in [
        ("fortsetzen", false, false),
        ("ohne Hashes", true, false),
        ("Update dazwischen", false, true),
    ] {
        let welt = tempdir();
        baue_gelaende(welt.path());
        let baum = neuer_baum(&name);
        gelungen(&tiles(
            welt.path(),
            baum.path(),
            &mit("maximal_compact", &[]),
        ));
        if ohne_hashes {
            std::fs::remove_dir_all(baum.path().join("pixel")).unwrap();
        }
        let ab = umpacken(baum.path(), "good", Some("umpacken-3"));
        let fehler = String::from_utf8_lossy(&ab.stderr);
        assert!(
            !ab.status.success() && fehler.contains("HEROIC_ABBRUCH"),
            "{fall}: {fehler}"
        );
        assert!(baum.path().join("repack-offen.json").exists(), "{fall}");
        let anders = umpacken(baum.path(), "small", None);
        assert!(
            !anders.status.success()
                && String::from_utf8_lossy(&anders.stderr)
                    .contains("abgebrochenes Umpacken nach good"),
            "{fall}"
        );
        if update {
            baue_aenderungen(welt.path());
            gelungen(&tiles(
                welt.path(),
                baum.path(),
                &mit("good", &["--update"]),
            ));
        }
        // Was vor dem Abbruch umgepackt wurde, ist jünger als der Beginn und
        // bleibt: Ein zweites Zusammenlegen könnte andere Bytes geben.
        let weiter =
            String::from_utf8_lossy(&gelungen(&umpacken(baum.path(), "good", None)).stdout)
                .into_owned();
        let uebergangen: usize = weiter
            .lines()
            .find_map(|z| {
                let (_, rest) = z.strip_prefix("Umgepackt:")?.split_once("schon so, ")?;
                rest.split_once(" übergangen")?.0.parse().ok()
            })
            .unwrap_or(0);
        assert!(uebergangen >= 3, "{fall}: {weiter}");
        assert!(!baum.path().join("repack-offen.json").exists(), "{fall}");
        let soll = neuer_baum(&name);
        gelungen(&tiles(welt.path(), soll.path(), &mit("good", &[])));
        gleiche_baeume(baum.path(), soll.path(), fall);
        if !update {
            // Die Hashes gelten den Pixeln vor der Vorstufe, mit dem Präfix
            // des Ziels: Ein voller Lauf danach kodiert gleiche Pixel nicht neu.
            let log = String::from_utf8_lossy(
                &gelungen(&tiles(welt.path(), baum.path(), &mit("good", &[]))).stdout,
            )
            .into_owned();
            let gleich: usize = log
                .lines()
                .find_map(|z| {
                    z.strip_prefix("Pixel:")?
                        .trim()
                        .split_once(" Kacheln mit gleichen Pixeln")?
                        .0
                        .parse()
                        .ok()
                })
                .unwrap_or(0);
            assert!(gleich > 0, "{fall}: {log}");
        }
    }

    // Ein voller Lauf nach einem Abbruch räumt die Datei weg.
    let welt = tempdir();
    baue_gelaende(welt.path());
    let baum = neuer_baum(&name);
    gelungen(&tiles(
        welt.path(),
        baum.path(),
        &mit("maximal_compact", &[]),
    ));
    assert!(
        !umpacken(baum.path(), "good", Some("umpacken-3"))
            .status
            .success()
    );
    gelungen(&tiles(welt.path(), baum.path(), &mit("small", &[])));
    assert!(!baum.path().join("repack-offen.json").exists());
}

/// Endet `--repack` zwischen `repack-offen.json` und `map.json`, nennt der
/// Baum noch die Quelle. Ein Update danach packt mit ihr, und seine Kacheln
/// sind jünger als der Beginn in der Datei. Das Fortsetzen beginnt dann neu
/// und gleicht danach einem vollen Lauf.
/// Siehe docs/entscheidungen/0146-umpacken.md.
#[test]
fn umpacken_endet_zwischen_den_dateien() {
    fn mit<'a>(stufe: &'a str, extra: &[&'a str]) -> Vec<&'a str> {
        ["--scale", "16", "--native-levels", "1", "--quality", stufe]
            .into_iter()
            .chain(extra.iter().copied())
            .collect()
    }
    let name = baum_name(&mit("good", &[]));
    let welt = tempdir();
    baue_gelaende(welt.path());
    let baum = neuer_baum(&name);
    gelungen(&tiles(
        welt.path(),
        baum.path(),
        &mit("maximal_compact", &[]),
    ));
    std::fs::write(
        baum.path().join("repack-offen.json"),
        r#"{"quelle":"maximal_compact","ziel":"good","beginn":1}"#,
    )
    .unwrap();
    baue_aenderungen(welt.path());
    gelungen(&tiles(
        welt.path(),
        baum.path(),
        &mit("maximal_compact", &["--update"]),
    ));
    gelungen(&umpacken(baum.path(), "good", None));
    assert!(!baum.path().join("repack-offen.json").exists());
    let soll = neuer_baum(&name);
    gelungen(&tiles(welt.path(), soll.path(), &mit("good", &[])));
    gleiche_baeume(baum.path(), soll.path(), "zwischen den Dateien");
}

/// `--repack` lehnt ab, bevor es etwas schreibt: einen Baum unter
/// `maximal_compact`, auch wenn die Datei eines Umpackens eine andere
/// Quelle nennt, einen mit `gebiete-neu.json` und mit `stand-neu.bin`
/// eines abgebrochenen Laufs ein Ziel mit zusammengelegten Farben; ohne
/// `--quality` sagt es clap.
#[test]
fn umpacken_lehnt_ab() {
    let welt = tempdir();
    baue_gelaende(welt.path());
    let kamera = ["--scale", "16"];
    let name = baum_name(&kamera);
    let baum = |stufe: &str| {
        let b = neuer_baum(&name);
        let args: Vec<&str> = kamera.iter().copied().chain(["--quality", stufe]).collect();
        gelungen(&tiles(welt.path(), b.path(), &args));
        b
    };
    let fehler = |aus: Output| {
        assert!(!aus.status.success());
        String::from_utf8_lossy(&aus.stderr).into_owned()
    };
    let gut = baum("good");
    let vorher = schnappschuss(gut.path());
    assert!(
        fehler(umpacken(gut.path(), "small", None)).contains("packt good: --repack und --compact-tree packen nur einen Baum mit maximal oder maximal_compact um")
    );
    assert_eq!(schnappschuss(gut.path()), vorher);
    // Ein voller Lauf endete zwischen map.json und dem Wegräumen der Datei
    // des Umpackens: Die Stufe sagt map.json, nicht die Datei.
    std::fs::write(
        gut.path().join("repack-offen.json"),
        r#"{"quelle":"maximal_compact","ziel":"small","beginn":1}"#,
    )
    .unwrap();
    let vorher = schnappschuss(gut.path());
    assert!(fehler(umpacken(gut.path(), "small", None)).contains("packt good:"));
    assert_eq!(schnappschuss(gut.path()), vorher);

    let kompakt = baum("maximal_compact");
    std::fs::write(
        kompakt.path().join("gebiete-neu.json"),
        r#"{"v":1,"areas":[]}"#,
    )
    .unwrap();
    assert!(fehler(umpacken(kompakt.path(), "good", None)).contains("gebiete-neu.json liegt da"));
    std::fs::remove_file(kompakt.path().join("gebiete-neu.json")).unwrap();
    std::fs::write(kompakt.path().join("stand-neu.bin"), b"").unwrap();
    let vorher = schnappschuss(kompakt.path());
    assert!(fehler(umpacken(kompakt.path(), "good", None)).contains("stand-neu.bin liegt da"));
    assert_eq!(schnappschuss(kompakt.path()), vorher);

    let ohne = cli(&[OsStr::new("--repack"), kompakt.path().as_os_str()]);
    assert!(!ohne.status.success());
}

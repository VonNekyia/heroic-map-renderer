import { expect, test, type Page } from './test';
import { DEMO, fuss, HAFEN, staedte, welt } from './ebenen-welt';

test.use({ hasTouch: true });

const REGION = { id: 'gebiet', type: 'region', polygons: [{ outer: [[16, -32], [48, -32], [48, 0], [16, 0]] }], fill: '#40E53F55' };
const zoomDerAdresse = (page: Page) => Number(new URL(page.url()).searchParams.get('zoom'));
/** Der Demobaum reicht von −2 bis 2; die Adresse nennt die Stufe nur mit Höhen, darum die Welt. */
const aufStufe = async (page: Page, zoom: number) => {
  await welt(page, staedte([REGION, HAFEN]));
  await page.goto(`${DEMO}&at=35,0,-15&zoom=${zoom}`);
  await page.waitForSelector('.kacheln img.leaflet-tile', { state: 'attached' });
  await page.waitForSelector('path[data-fill="#40E53F55"]', { state: 'attached' });
};

/**
 * Zwei Finger um (x, y), erst 200 px auseinander, am Ende `faktor`-mal so weit,
 * je Schritt ein Bild. `Input.synthesizePinchGesture` taugt hier nicht: Es
 * spreizt die Finger weiter als `scaleFactor`, aus 1,2 wird über eine halbe Stufe.
 * Nennt die kleinste und grösste Breite einer Region gegen den Anfang,
 * solange die Finger liegen, und die Stufe danach.
 */
const geste = async (page: Page, faktor: number, x = 640, y = 360) => {
  const cdp = await page.context().newCDPSession(page);
  const finger = (f: number) => [{ x: x - 100 * f, y, id: 0 }, { x: x + 100 * f, y, id: 1 }];
  // Nicht die Breite einer Kachel: Kacheln wechseln unterwegs die Stufe.
  const breite = () => page.evaluate(() => new Promise<number>((fertig) => requestAnimationFrame(() => requestAnimationFrame(() => fertig(document.querySelector('path[data-fill="#40E53F55"]')!.getBoundingClientRect().width)))));
  const anfang = await breite();
  const reihe: number[] = [];
  await cdp.send('Input.dispatchTouchEvent', { type: 'touchStart', touchPoints: finger(1) });
  for (let i = 1; i <= 10; i++) {
    await cdp.send('Input.dispatchTouchEvent', { type: 'touchMove', touchPoints: finger(1 + ((faktor - 1) * i) / 10) });
    reihe.push((await breite()) / anfang);
  }
  await cdp.send('Input.dispatchTouchEvent', { type: 'touchEnd', touchPoints: [] });
  await page.waitForTimeout(1000);
  return { klein: Math.min(...reihe), gross: Math.max(...reihe), ende: (await breite()) / anfang, stufe: zoomDerAdresse(page) };
};

for (const [faktor, stufe] of [[1.5, 1], [0.6, -1]] as const)
  test(`eine Geste von ${faktor}, über einer halben Stufe, folgt den Fingern und endet auf der nächsten Stufe`, async ({ page }) => {
    await aufStufe(page, 0);
    const g = await geste(page, faktor);
    expect(faktor > 1 ? g.gross : g.klein).toBeCloseTo(faktor, 2);
    expect(g.stufe).toBe(stufe);
    expect(g.ende).toBeCloseTo(2 ** stufe, 2);
  });

for (const [grenze, faktor] of [[2, 2], [-2, 0.5]] as const)
  test(`an der Grenze, Stufe ${grenze}, bleibt die Karte bei einer Geste von ${faktor} stehen und federt nicht`, async ({ page }) => {
    await aufStufe(page, grenze);
    const vorher = await fuss(page, 'Hafenstadt');
    // Neben der Mitte: Dort verrutschte die Karte beim Zurückfedern auch noch.
    const g = await geste(page, faktor, 740, 300);
    expect(g.klein).toBeGreaterThan(0.99);
    expect(g.gross).toBeLessThan(1.01);
    expect(g.stufe).toBe(grenze);
    const nachher = await fuss(page, 'Hafenstadt');
    expect(Math.abs(nachher[0]! - vorher[0]!)).toBeLessThanOrEqual(1);
    expect(Math.abs(nachher[1]! - vorher[1]!)).toBeLessThanOrEqual(1);
  });

test('eine Geste über die Grenze hinaus hält genau auf ihr an', async ({ page }) => {
  await aufStufe(page, 1);
  const g = await geste(page, 3);
  expect(g.gross).toBeCloseTo(2, 2);
  expect(g.stufe).toBe(2);
});

test('nach der Geste liegen Region und Nadel zueinander wie frisch geladen', async ({ page }) => {
  const lage = async () => {
    const r = (await page.locator('path[data-fill="#40E53F55"]').boundingBox())!;
    const [x, y] = await fuss(page, 'Hafenstadt');
    return [r.width, r.height, r.x - x!, r.y - y!];
  };
  await aufStufe(page, 0);
  await geste(page, 1.8, 740, 300);
  const nachher = await lage();
  await aufStufe(page, 1);
  const frisch = await lage();
  nachher.forEach((w, i) => expect(Math.abs(w - frisch[i]!), `${i}: ${w} statt ${frisch[i]}`).toBeLessThanOrEqual(1));
});

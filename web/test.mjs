// Uses the browser version as a visitor would, in a real browser without a window.
//
//   node web/test.mjs [target/page] [chromium|firefox|webkit]
//
// Needs `playwright-core` and its browser. PLAYWRIGHT can say where the first is, and
// SHOTS a folder for pictures of what it saw (not in webkit, where taking them breaks the rules of the page).
import assert from 'node:assert/strict';
import { createServer } from 'node:http';
import { readFile } from 'node:fs/promises';
import { extname, join, normalize } from 'node:path';
import { deflateSync, crc32 } from 'node:zlib';

const [root = 'target/page', kind = 'chromium'] = process.argv.slice(2);
const playwright = (await import(process.env.PLAYWRIGHT ?? 'playwright-core')).default;
const TYPES = { '.html': 'text/html; charset=utf-8', '.js': 'text/javascript', '.css': 'text/css', '.png': 'image/png', '.wasm': 'application/wasm' };

/** For the page whose worker never starts: how often it asked for one. */
const NO_WORKER = '/no-worker';
let workersAsked = 0;
const server = createServer(async (ask, answer) => {
  if (ask.url.startsWith(NO_WORKER)) {
    if (ask.url.endsWith('worker.js')) { workersAsked += 1; answer.writeHead(404).end(); return; }
    ask.url = ask.url.slice(NO_WORKER.length);
  }
  const path = normalize(decodeURIComponent(new URL(ask.url, 'http://x').pathname)).replace(/\/$/, '/index.html');
  try {
    const body = await readFile(join(root, path));
    answer.writeHead(200, { 'Content-Type': TYPES[extname(path)] ?? 'application/octet-stream', 'X-Content-Type-Options': 'nosniff' }).end(body);
  } catch { answer.writeHead(404).end(); }
});
await new Promise(ready => server.listen(0, '127.0.0.1', ready));
const origin = `http://127.0.0.1:${server.address().port}`;

const browser = await playwright[kind].launch({ args: kind === 'chromium' ? ['--enable-unsafe-swiftshader'] : [] });
const page = await browser.newPage({ viewport: { width: 1360, height: 860 }, acceptDownloads: true });
const [outside, complaints] = [[], []];
page.on('request', r => { if (!r.url().startsWith(origin) && !r.url().startsWith('blob:')) outside.push(r.url()); });
page.on('console', m => { if (m.type() === 'error') complaints.push(m.text()); });
page.on('pageerror', e => complaints.push(String(e)));
await page.addInitScript(() => document.addEventListener('securitypolicyviolation', e => console.error(`blocked: ${e.violatedDirective} ${e.blockedURI}`)));

/** What the window shows, in words: see `shown` in app/src/web/mod.rs. */
const shown = (of = page) => of.evaluate(async () => {
  const app = document.querySelector('script[type=module]').src;
  return (await import(app.replace('app.js', 'bridgecraft.js'))).shown();
});
async function until(what, wanted) {
  const end = Date.now() + 15_000;
  let now;
  do {
    now = await shown();
    if (wanted.test(now)) return now;
    await page.waitForTimeout(50);
  } while (Date.now() < end);
  await shot('failed');
  assert.fail(`${what}: expected ${wanted}, but it shows "${now}"\n${complaints.join('\n')}`);
}
let shots = 0;
const shot = async name => { if (process.env.SHOTS) await page.screenshot({ path: join(process.env.SHOTS, `${kind}-${++shots}-${name}.png`) }); };
async function step(name, act) { const start = Date.now(); await act(); await shot(name.replaceAll(' ', '-')); console.log(`ok  ${name} (${Date.now() - start} ms)`); }

/** Where "Get the free desktop app" is in the menu of a file. */
const LINK_IN_MENU = 190;

/** Opens the menu at the top of the window. Its first frame only measures it, so one more has to follow. */
async function openMenu() {
  await click(798, 85);
  await until('the menu', /A menu is open$/);
  await page.evaluate(() => new Promise(done => requestAnimationFrame(() => requestAnimationFrame(done))));
}

/** A click at a place in the app, counted from its top left corner. */
async function click(x, y, how) { const box = await page.locator('#app').boundingBox(); await page.mouse.click(box.x + x, box.y + y, how); }
const press = keys => page.keyboard.press(keys);

/** A PNG that says how large it is, whatever is in it. */
function png(wide, high, rows = high) {
  const chunk = (name, body) => {
    const both = Buffer.concat([Buffer.from(name), body]);
    const [size, sum] = [Buffer.alloc(4), Buffer.alloc(4)];
    size.writeUInt32BE(body.length); sum.writeUInt32BE(crc32(both));
    return Buffer.concat([size, both, sum]);
  };
  const head = Buffer.alloc(13);
  head.writeUInt32BE(wide, 0); head.writeUInt32BE(high, 4); head.set([8, 2], 8);
  const row = Buffer.alloc(1 + wide * 3, 200); row[0] = 0;
  return Buffer.concat([Buffer.from([0x89, 0x50, 0x4e, 0x47, 13, 10, 26, 10]), chunk('IHDR', head), chunk('IDAT', deflateSync(Buffer.concat(Array(rows).fill(row)))), chunk('IEND', Buffer.alloc(0))]);
}
const file = (name, buffer) => ({ name, mimeType: 'application/octet-stream', buffer });

try {
  await step('starts with the samples', async () => {
    await page.goto(`${origin}/`);
    await page.locator('#cover').waitFor({ state: 'hidden', timeout: 60_000 });
    await until('the samples', /^World trip, Thumbnails\. 9 items/);
    await page.waitForTimeout(3000);
  });
  await step('sets stars and a label', async () => {
    await click(300, 250);
    await until('a click selects', /1 selected.*Now at Boats at sunset\.webp: 5 stars, Green, sea/);
    await press('3');
    await until('three stars', /Now at Boats at sunset\.webp: 3 stars, Green/);
    await press('6');
    await until('a red label', /3 stars, Red/);
  });
  await step('finds by name', async () => {
    await press('ControlOrMeta+f');
    await page.waitForTimeout(200);
    await page.keyboard.type('night');
    await until('the filter', /2 items, 7 hidden by filters/);
    await press('ControlOrMeta+a');
    await press('Backspace');
    await until('no filter', /9 items(?!, \d+ hidden)/);
    await press('Escape');
  });
  await step('renames with a preview and takes it back', async () => {
    await click(300, 250);
    await press('ControlOrMeta+a');
    await until('all', /9 selected/);
    await press('F2');
    await page.waitForTimeout(400);
    await shot('rename-box');
    await click(513, 569);
    await until('the new names', /Renamed 9 files.*_001/);
    await press('ControlOrMeta+z');
    await until('the old names', /Restored 9 files/);
  });
  await step('reviews one at a time', async () => {
    await click(300, 250);
    await press('Space');
    await until('review', /, Review\./);
    await press('ArrowRight');
    await press('4');
    await until('the next picture', /Review.*Now at Cable car\.webp: 4 stars/);
    await page.waitForTimeout(1000);
    await shot('review');
    await press('Escape');
    await until('back', /, Thumbnails\./);
  });
  await step('adds pictures and refuses what is none', async () => {
    const bad = png(8, 8); bad.fill(255, 60);
    await page.setInputFiles('#files', [file('mine.png', png(300, 200)), file('<img src=x onerror=alert(1)>.png', png(20, 20)), file('huge.png', png(60_000, 60_000, 1)), file('bad.jpg', Buffer.from('not a picture')), file('notes.txt', Buffer.from('text'))]);
    await until('the added pictures', /^Your pictures.*Pictures added: 2\. Not added: huge\.png.*and 2 more.* 2 items/);
    assert.equal(await page.locator('img[src=x]').count(), 0);
  });
  await step('takes a dropped picture', async () => {
    const data = await page.evaluateHandle(bytes => {
      const data = new DataTransfer();
      data.items.add(new File([new Uint8Array(bytes)], 'dropped.png'));
      return data;
    }, [...png(40, 30)]);
    for (const event of ['dragenter', 'dragover', 'drop']) await page.dispatchEvent('#app', event, { dataTransfer: data });
    await until('the dropped picture', /^Your pictures.*Pictures added: 1.* 3 items/);
  });
  await step('goes on after a file that goes wrong', async () => {
    await page.evaluate(() => {
      const { replace } = String.prototype;
      String.prototype.replace = function (...how) { if (String(this) === 'odd.png') throw new Error('on purpose'); return replace.apply(this, how); };
    });
    await page.setInputFiles('#files', [file('odd.png', png(8, 8)), file('fine.png', png(8, 8))]);
    await until('the other file', /Pictures added: 1\. Not added: odd\.png: something went wrong \(on purpose\).* 4 items/);
    await page.setInputFiles('#files', [file('later.png', png(8, 8))]);
    await until('a later file', /Pictures added: 1\. 5 items/);
  });
  await step('downloads a copy', async () => {
    await click(300, 250);
    await press('5');
    await until('five stars', /<img src=x onerror=alert\(1\)>\.png: 5 stars/);
    await openMenu();
    const [download] = await Promise.all([page.waitForEvent('download'), click(810, 111)]);
    const bytes = await readFile(await download.path());
    assert.match(bytes.toString('latin1'), /xmp:Rating/, 'the copy has its stars inside');
  });
  await step('shows the filmstrip and the map', async () => {
    await press('ControlOrMeta+[');
    await until('back', /^World trip/);
    await click(722, 796);
    await until('the filmstrip, with a photo selected', /^World trip, Filmstrip.*1 selected/);
    await press('ArrowRight');
    await page.waitForTimeout(2500);
    if (process.env.SHOTS) await page.screenshot({ path: join(process.env.SHOTS, `${kind}-filmstrip.png`) });
    await click(838, 796);
    await until('the map', /^World trip, Map/);
    await page.waitForTimeout(2500);
  });
  await step('starts over', async () => {
    await page.click('#again');
    await page.locator('#cover').waitFor({ state: 'visible' });
    await page.locator('#cover').waitFor({ state: 'hidden', timeout: 60_000 });
    await until('the samples', /^World trip, Thumbnails\. 9 items/);
    await click(300, 250);
    await until('as they were', /5 stars, Green/);
  });
  await step('opens a link in a tab of its own', async () => {
    await page.context().route('https://trybridgecraft.com/**', r => r.fulfill({ contentType: 'text/html', body: 'the site' }));
    await openMenu();
    const [tab] = await Promise.all([page.context().waitForEvent('page', { timeout: 5000 }), click(810, LINK_IN_MENU)]);
    await tab.waitForLoadState();
    assert.match(tab.url(), /^https:\/\/trybridgecraft\.com\//);
    assert.equal(await tab.evaluate(() => window.opener), null, 'it knows nothing of this page');
    await tab.close();
  });
  await step('speaks the language of the visitor', async () => {
    // Letters, or a word, that only this language has. Chinese shares its own with Japanese, but not the kana.
    const letters = { ja: /[\u3040-\u30ff]/, ko: /[\uac00-\ud7a3]/, zh: /[\u4e00-\u9fff]/, 'zh-TW': /[檔臺資]/, th: /[\u0e01-\u0e5b]/, lo: /[\u0e81-\u0edf]/, de: /Miniaturen/ };
    await Promise.all(Object.entries(letters).map(async ([locale, wanted]) => {
      const theirs = await browser.newPage({ locale, viewport: { width: 1360, height: 860 } });
      await theirs.goto(`${origin}/`);
      await theirs.locator('#cover').waitFor({ state: 'hidden', timeout: 60_000 });
      const end = Date.now() + 15_000;
      let now = '';
      while (!wanted.test(now) && Date.now() < end) { await theirs.waitForTimeout(100); now = await shown(theirs); }
      if (process.env.SHOTS) await theirs.screenshot({ path: join(process.env.SHOTS, `${kind}-language-${locale}.png`) });
      assert.match(now, wanted, locale);
      // The page around it too, with nothing left in English and nothing too wide.
      await theirs.locator(`html[lang=${locale.toLowerCase()}]`).waitFor({ state: 'attached', timeout: 30_000 });
      await theirs.locator('#more').click();
      if (process.env.SHOTS) await theirs.screenshot({ path: join(process.env.SHOTS, `${kind}-page-${locale}.png`) });
      const left = await theirs.evaluate(async () => {
        const english = new DOMParser().parseFromString(await (await fetch('./')).text(), 'text/html');
        const texts = root => [...root.querySelectorAll('header *, dialog *')].filter(e => !e.children.length && e.textContent.trim()).map(e => e.textContent.trim());
        const same = new Set(texts(english));
        return texts(document).filter(words => same.has(words));
      });
      assert.deepEqual(left, [], locale);
      assert.ok(await theirs.evaluate(() => document.documentElement.scrollWidth <= innerWidth), locale);
      await theirs.close();
    }));
  });
  await step('says so if files can not be opened', async () => {
    // Nor does it wait forever for the words of a language: the page stays in English then.
    const other = await browser.newPage({ locale: 'de' });
    await other.route('**/words-de.json', () => {});
    await other.goto(`${origin}${NO_WORKER}/`);
    await other.locator('#cover').waitFor({ state: 'hidden', timeout: 60_000 });
    await other.waitForTimeout(6000);
    assert.equal(workersAsked, 3, 'tried a few times and no more');
    await other.setInputFiles('#files', [file('mine.png', png(8, 8))]);
    await other.locator('#drop', { hasText: 'Pictures added: 0. Not added: mine.png: the part of BridgeCraft that opens files didn\'t start' }).waitFor({ timeout: 5000 });
    assert.equal(workersAsked, 3);
    await other.close();
  });
  assert.deepEqual(outside, [], 'asks only its own server');
  assert.deepEqual(complaints, [], 'nothing went wrong on the way');
  console.log(`ok  all of it in ${kind} ${browser.version()}, with no request to anywhere else`);
} finally {
  await browser.close();
  server.close();
}

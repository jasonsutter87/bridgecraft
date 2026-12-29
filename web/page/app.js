// Starts BridgeCraft in the page, and does for it what only a page can: choosing
// and dropping files, downloads, and a worker that opens files away from the window.
// It asks the network for BridgeCraft's own files and for nothing else.
import init, * as bridgecraft from './bridgecraft.js';

const MOST_FILES = 200;
const MOST_BYTES = 64 * 1024 * 1024;
/** How long a file may keep the worker busy. */
const PATIENCE = 20_000;
/** How often a worker that doesn't start is tried, and how long after the last time. */
const MOST_STARTS = 3;
const PAUSE = 1000;

const $ = id => document.getElementById(id);
const [canvas, cover, note, bar] = ['app', 'cover', 'note', 'bar'].map($);

/**
 * The English words stay where they are: in the page, and here inside `t`. Each other language has a
 * file, made from the app's own list.
 */
class Words {
  #own = {};
  #asked = 'en';
  #all;
  constructor() {
    const texts = document.createTreeWalker(document.body, NodeFilter.SHOW_TEXT);
    this.#all = [[document.querySelector('title').firstChild, 'data']];
    while (texts.nextNode()) if (texts.currentNode.data.trim() && texts.currentNode.parentElement.tagName !== 'NOSCRIPT') this.#all.push([texts.currentNode, 'data']);
    for (const e of document.querySelectorAll('[aria-label]')) this.#all.push([e, 'ariaLabel']);
    this.#all = this.#all.map(([at, what]) => [at, what, at[what]]);
  }

  /** The first of the visitor's languages that there is. */
  static ofVisitor() { return navigator.languages.map(Words.codeOf).find(l => l === 'en' || LANGUAGES.includes(l)) ?? 'en'; }

  /** As `code_of` in app/src/lang.rs: Chinese is written in two ways, and a browser names the way or only the place. */
  static codeOf(wanted) {
    const [code, ...rest] = wanted.toLowerCase().split('-');
    const traditional = rest.includes('hant') || !rest.includes('hans') && rest.some(p => ['tw', 'hk', 'mo'].includes(p));
    return code === 'zh' && traditional ? 'zh-tw' : code;
  }

  /** `t('Adding {name}…', { name })`. Goes through the words once, so braces in a name are left alone. */
  t(english, holes = {}) {
    const words = Object.hasOwn(this.#own, english) ? this.#own[english] : english;
    return words.replace(/\{(\w+)\}/g, (all, name) => Object.hasOwn(holes, name) ? holes[name] : all);
  }

  /** Changes the page to this language. Without its file it stays in English. */
  async speak(code) {
    if (code === this.#asked) return;
    this.#asked = code;
    // Nobody should have to wait for words: after five seconds it goes on without them.
    const own = code === 'en' ? {} : await fetch(new URL(`./words-${code}.json`, import.meta.url), { signal: AbortSignal.timeout(5000) })
      .then(a => a.ok ? a.json() : null).catch(() => null);
    // Another one may have been chosen meanwhile.
    if (!own || this.#asked !== code || Object.values(own).some(w => typeof w !== 'string')) return;
    this.#own = own;
    document.documentElement.lang = code;
    for (const [at, what, english] of this.#all) at[what] = english.replace(english.trim(), () => this.t(english.trim()));
  }
}
const LANGUAGES = document.documentElement.dataset.languages.split(' ');
const words = new Words();
const t = (english, holes) => words.t(english, holes);

/**
 * Opens files in a worker, one after the other. A file can stop the worker, and then
 * another one starts. A worker that doesn't even start is tried a few times, with a pause.
 */
class Opener {
  #jobs = [];
  #module;
  #worker;
  #timer;
  #ready = false;
  #failures = 0;
  constructor(module) { this.#module = module; this.#start(); }

  #start() {
    const worker = new Worker(new URL('./worker.js', import.meta.url), { type: 'module' });
    const from = said => { if (worker === this.#worker) this.#hear(said); };
    worker.onmessage = ({ data }) => from(data);
    worker.onerror = e => { e.preventDefault(); from({ broken: true }); };
    [this.#worker, this.#ready] = [worker, false];
    worker.postMessage({ module: this.#module });
    this.#waitFor(worker);
  }

  /** Answers with what the worker says, with `broken` if it stopped or took too long, or `gone` if there is none. */
  ask(job) {
    if (this.#failures >= MOST_STARTS) return Promise.resolve({ gone: true });
    return new Promise(answer => {
      this.#jobs.push({ job, answer });
      if (this.#ready && this.#jobs.length === 1) this.#next();
    });
  }

  #waitFor(worker) {
    clearTimeout(this.#timer);
    this.#timer = setTimeout(() => { if (worker === this.#worker) this.#hear({ broken: true }); }, PATIENCE);
  }

  #next() {
    if (!this.#jobs.length) return;
    const { job } = this.#jobs[0];
    this.#waitFor(this.#worker);
    this.#worker.postMessage(job, [job.bytes.buffer]);
  }

  #hear(said) {
    clearTimeout(this.#timer);
    if (said.broken && !this.#ready) { this.#didNotStart(); return; }
    if (said.ready) [this.#ready, this.#failures] = [true, 0];
    else this.#jobs.shift()?.answer(said);
    if (said.broken) { this.#worker.terminate(); this.#start(); } else this.#next();
  }

  #didNotStart() {
    this.#worker.terminate();
    this.#worker = null;
    this.#failures += 1;
    if (this.#failures < MOST_STARTS) setTimeout(() => this.#start(), PAUSE);
    else for (const { answer } of this.#jobs.splice(0)) answer({ gone: true });
  }
}

/** Gives a file to the visitor, as a download that the browser never opens itself. */
function save(name, bytes) {
  const url = URL.createObjectURL(new Blob([bytes], { type: 'application/octet-stream' }));
  Object.assign(document.createElement('a'), { href: url, download: name }).click();
  setTimeout(() => URL.revokeObjectURL(url), 60_000);
}

/** Opens a link of the app's own in another tab, which learns nothing about this one. */
function open(url) { if (url.startsWith('https://')) window.open(url, '_blank', 'noopener'); }

/** Adds one file, or says why not. */
async function addOne(opener, file) {
  if (file.size > MOST_BYTES) return t('it is too large to try here');
  let bytes;
  try { bytes = new Uint8Array(await file.arrayBuffer()); } catch { return t("it can't be read. Folders can't be added here"); }
  const { broken, gone, why } = await opener.ask({ what: 'check', name: file.name.replace(/.*[/\\]/, ''), bytes: bytes.slice() });
  if (gone) return t("the part of BridgeCraft that opens files didn't start. \"Start over\" tries again");
  if (broken) return t('opening it took too long or went wrong');
  return why ?? bridgecraft.add(file.name, bytes, file.lastModified);
}

async function addAll(opener, files) {
  const refused = [];
  let added = 0;
  for (const file of files.slice(0, MOST_FILES)) {
    $('said').textContent = t('Adding {name}…', { name: file.name });
    const why = await addOne(opener, file).catch(e => t('something went wrong ({why})', { why: e.message ?? e }));
    if (why) refused.push(`${file.name}: ${why}`); else added += 1;
  }
  if (files.length > MOST_FILES) refused.push(t('only {n} files can be added at once', { n: MOST_FILES }));
  const more = refused.length > 1 ? ` ${t('(and {n} more)', { n: refused.length - 1 })}` : '';
  const said = [t('Pictures added: {n}', { n: added }), ...refused.slice(0, 1).map(why => t('Not added: {why}', { why }) + more)].join('. ');
  $('said').textContent = said;
  if (added) bridgecraft.show_added(said); else if (refused.length) alertSoon(said);
}

/** Shows a short message over the app for a while. */
function alertSoon(text) {
  $('drop').textContent = text;
  $('drop').hidden = false;
  setTimeout(() => { $('drop').hidden = true; }, 5000);
}

const wentWrong = e => alertSoon(t('Something went wrong: {why}', { why: e?.message ?? e }));

function takeFiles(opener) {
  const button = $('add');
  const input = $('files');
  let last = Promise.resolve();
  const add = files => { last = last.then(() => addAll(opener, files)).catch(wentWrong); };
  button.disabled = false;
  button.onclick = () => input.click();
  input.onchange = () => { add([...input.files]); input.value = ''; };

  // Caught before BridgeCraft's own window sees them, so that every file is checked first.
  const holdsFiles = e => e.dataTransfer?.types.includes('Files');
  const on = (name, act) => window.addEventListener(name, e => { if (!holdsFiles(e)) return; e.preventDefault(); e.stopImmediatePropagation(); act(e); }, true);
  on('dragenter', () => { $('drop').textContent = t('Drop pictures to add them. They stay in this page.'); $('drop').hidden = false; });
  on('dragover', () => {});
  on('dragleave', e => { if (!e.relatedTarget) $('drop').hidden = true; });
  on('drop', e => { $('drop').hidden = true; add([...e.dataTransfer.files]); });
}

/** These would do something of the browser's, such as going back to the page before. */
function keepKeys() {
  const ours = ['[', ']', 'f', 'z', 'ArrowUp', 'Backspace'];
  canvas.ownerDocument.addEventListener('keydown', e => { if ((e.metaKey || e.ctrlKey) && ours.includes(e.key)) e.preventDefault(); });
}

/** For people who can't see the picture that the app is drawn as. */
function tellInWords() {
  let before = '';
  setInterval(() => {
    const now = bridgecraft.shown();
    if (now !== before) $('said').textContent = before = now;
    // It can be changed in the app's menu.
    words.speak(bridgecraft.language());
  }, 500);
}

/** Downloads the program, and shows how far that is. */
async function fetchProgram() {
  const answer = await fetch(new URL('./bridgecraft_bg.wasm', import.meta.url));
  if (!answer.ok) throw new Error(t('the server said {status}', { status: answer.status }));
  const all = Number(document.documentElement.dataset.size);
  let here = 0;
  const counted = answer.body.pipeThrough(new TransformStream({
    transform(piece, out) { here += piece.length; bar.value = here / all; out.enqueue(piece); },
  }));
  return WebAssembly.compileStreaming(new Response(counted, { headers: { 'Content-Type': 'application/wasm' } }));
}

function missing() {
  const can = kind => { try { return document.createElement('canvas').getContext(kind); } catch { return null; } };
  if (typeof WebAssembly !== 'object' || !WebAssembly.compileStreaming) return 'WebAssembly';
  return can('webgl2') || can('webgl') ? null : 'WebGL';
}

/** Shows a message in place of the app. */
function stop(text) {
  note.textContent = text;
  bar.hidden = true;
  cover.hidden = false;
}

async function run() {
  $('go').hidden = true;
  bar.hidden = false;
  note.textContent = t('Fetching BridgeCraft…');
  const module = await fetchProgram();
  note.textContent = t('Starting…');
  await init({ module_or_path: module });
  const opener = new Opener(module);
  await bridgecraft.start(canvas, {
    decode(id, name, bytes, side) {
      opener.ask({ what: 'picture', name, bytes, side }).then(({ width = 0, height = 0, pixels }) => bridgecraft.decoded(id, width, height, pixels));
    },
    save,
    open,
  });
  while (!bridgecraft.shown()) await new Promise(requestAnimationFrame);
  cover.hidden = true;
  takeFiles(opener);
  keepKeys();
  tellInWords();
  // If the program itself stops, all it drew stays there and answers no more.
  window.addEventListener('unhandledrejection', e => wentWrong(e.reason));
  window.addEventListener('error', () => stop(t('BridgeCraft stopped because of a mistake of ours, sorry. "Start over" opens it again.')));
}

$('again').onclick = () => location.reload();
$('more').onclick = () => $('desktop').showModal();
const lacks = missing();
const small = matchMedia('(pointer: coarse)').matches && Math.min(screen.width, screen.height) < 700;
await words.speak(Words.ofVisitor());
const tell = e => stop(t("BridgeCraft couldn't start: {why}. Loading the page again may help.", { why: e.message ?? e }));
if (lacks) stop(t("BridgeCraft needs {what}, which this browser doesn't have or has turned off. A current Chrome, Edge, Firefox or Safari will do.", { what: lacks }));
else if (small) {
  stop(t('BridgeCraft is made for a computer, with a mouse and keys. On a phone it works a little, but it is a tight fit.'));
  $('go').hidden = false;
  $('go').onclick = () => run().catch(tell);
} else run().catch(tell);

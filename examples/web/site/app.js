'use strict';

const $ = (id) => document.getElementById(id);
const form = $('settings');
const assets = JSON.parse($('assets').textContent);
const STORE = 'kumi-web-demo';
const CSS_PIXELS_PER_POINT = 96 / 72;

/** 新しい文書の、文章ごとに決める設定。 */
const FRESH = { title: '', subtitle: '', author: '', date: '', cover: false, contents: false, contentsDepth: '2', chapterBreaks: false, runningHead: 'none', facing: false, gutter: '0' };
const COMMON = { headingColor: '#000000', textColor: '#000000', accentColor: '#000000', filledHeader: false, latin: 'same', columns: '1', headings: 'same', lineHeight: '1.75', justify: true, indent: true, proportional: false, hanging: false, pageNumbers: true, width: '148', height: '210' };
/** 見出しと図表を藍にする。本文は、印刷で版がずれても見える黒だけで刷れるようにする。 */
const BLUE = { headingColor: '#1d4079', accentColor: '#1d4079', filledHeader: true };
const PRESETS = {
  booklet: { ...COMMON, direction: 'vertical', paper: '148x210', family: 'mincho', fontSize: '10', marginTop: '20', marginBottom: '20', marginSide: '18' },
  report: { ...COMMON, ...BLUE, direction: 'horizontal', paper: '210x297', family: 'gothic', fontSize: '10.5', marginTop: '25', marginBottom: '25', marginSide: '25' },
};

// ---- エンジン

let worker;
let workerUrl;
let calls = new Map();
let nextCall = 0;
let engineBytes;
const fontBytes = [];
let loadedFonts = new Map();
const outlines = new Map();
let loadedImages = new Set();
let loadedProfile;

function call(action, data = {}, transfer = []) {
  return new Promise((resolve, reject) => {
    const id = nextCall++;
    calls.set(id, { resolve, reject });
    worker.postMessage({ id, action, ...data }, transfer);
  });
}

async function download(url, label) {
  const response = await fetch(url);
  if (!response.ok) throw new Error(`${label}を読み込めませんでした（${response.status}）。`);
  const parts = [];
  let received = 0;
  const reader = response.body.getReader();
  const before = $('status').textContent;
  for (;;) {
    const { done, value } = await reader.read();
    if (done) break;
    parts.push(value);
    received += value.length;
    $('status').textContent = `${label}を読み込んでいます（${(received / 1e6).toFixed(1)} MB）`;
  }
  $('status').textContent = before;
  return new Blob(parts).arrayBuffer();
}

async function startEngine() {
  engineBytes ??= await download(assets.engine, '組版エンジン');
  worker?.terminate();
  for (const { reject } of calls.values()) reject(new Error('組版エンジンを起動し直しました。'));
  calls = new Map();
  loadedFonts = new Map();
  loadedImages = new Set();
  loadedProfile = undefined;
  outlines.clear();
  // 一つの HTML にまとめた版は data: の URL を持つ。別スレッドを data: から起動できないブラウザーがあるので移し替える。
  workerUrl ??= assets.worker.startsWith('data:') ? URL.createObjectURL(await (await fetch(assets.worker)).blob()) : assets.worker;
  worker = new Worker(workerUrl);
  worker.onmessage = ({ data }) => {
    const pending = calls.get(data.id);
    calls.delete(data.id);
    if (!pending) return;
    if (data.error === undefined) return pending.resolve(data.result);
    pending.reject(Object.assign(new Error(data.fatal ? '組版の途中で問題が起きました。文章か設定を変えてください。' : data.error), { fatal: data.fatal }));
  };
  await call('start', { bytes: engineBytes });
}

async function loadFonts(options, slots) {
  // 書体は一つ 5 MB 前後あるので、紙面に使うものだけを読み込む。
  for (const slot of bundledFonts(options)) {
    if (loadedFonts.has(slot)) continue;
    fontBytes[slot] ??= await download(assets.fonts[slot], '書体');
    await call('font', { slot, bytes: fontBytes[slot] });
    loadedFonts.set(slot, slot);
  }
  for (const [slot, { font, weight }] of Object.entries(slots)) {
    const key = `${font.file}/${font.index}/${weight}`;
    if (loadedFonts.get(slot) === key) continue;
    await call('font', { slot: Number(slot), bytes: await fontFile(font.file), index: font.index, weight });
    loadedFonts.set(slot, key);
  }
}

// ---- 追加した書体

/** 書体ごとの名前や太さと、ファイルの識別子。 */
let fonts = [];
const fontFiles = new Map();
const FONT_LIMIT = 100e6;

/** 大きいので、使うときに初めて読む。 */
async function fontFile(id) {
  if (!fontFiles.has(id)) {
    const bytes = await browserStore('font-files', 'readonly', (store) => store.get(id));
    if (!bytes) throw new Error('追加した書体を読み込めませんでした。書体を消してから、もう一度追加してください。');
    fontFiles.set(id, bytes);
  }
  return fontFiles.get(id);
}

function keepFont(id, faces) {
  fonts.push(...faces.map((face) => ({ ...face, file: id })));
  fonts.sort((a, b) => a.name.localeCompare(b.name, 'ja'));
}

async function dropFont(id) {
  fonts = fonts.filter((font) => font.file !== id);
  fontFiles.delete(id);
  await browserStore('fonts', 'readwrite', (store) => store.delete(id)).catch(() => {});
  await browserStore('font-files', 'readwrite', (store) => store.delete(id)).catch(() => {});
}

async function addFonts(files) {
  const errors = [];
  if (!worker) await refresh();
  for (const file of files) {
    try {
      if (file.size > FONT_LIMIT) throw new Error('100 MB までのファイルを選んでください。');
      const bytes = await file.arrayBuffer();
      const faces = await call('readFont', { bytes });
      // 同じ書体を追加し直したときは、新しいファイルに替える。
      const names = new Set(faces.map(({ name }) => name));
      for (const id of new Set(fonts.filter(({ name }) => names.has(name)).map(({ file }) => file))) await dropFont(id);
      const id = `${Date.now()}-${nextImage++}`;
      fontFiles.set(id, bytes);
      keepFont(id, faces);
      try {
        await browserStore('font-files', 'readwrite', (store) => store.put(bytes, id));
        await browserStore('fonts', 'readwrite', (store) => store.put(faces, id));
      } catch {
        errors.push(`「${file.name}」をブラウザーに保存できませんでした。この画面を閉じるまで使えます。`);
      }
    } catch (error) {
      errors.push(`「${file.name}」を追加できませんでした。${error.message}`);
    }
  }
  listFonts();
  notice = errors.join('　');
  changed(0);
}

/** 名前と、消すボタンのある行を作る。 */
function listItem(name, ...buttons) {
  const item = document.createElement('li');
  const label = document.createElement('span');
  label.textContent = label.title = name;
  item.append(label, ...buttons.map(([text, action]) => {
    const button = document.createElement('button');
    button.type = 'button';
    button.textContent = text;
    button.setAttribute('aria-label', `${name} を${text}`);
    button.addEventListener('click', action);
    return button;
  }));
  return item;
}

function listFonts() {
  const files = new Map();
  for (const { file, name } of fonts) files.set(file, [...(files.get(file) ?? []), name]);
  $('fonts').replaceChildren(...[...files].map(([id, names]) => listItem(names.join('、'), ['消す', async () => {
    await dropFont(id);
    listFonts();
    changed(0);
  }])));
  for (const name of ['family', 'headings', 'latin']) offerFonts(form.elements[name], form.elements[name].value);
}

/** 書体の選択肢を作り直す。ファイルがない書体を選んでいるときも、選んだ名前を失わない。 */
function offerFonts(select, value) {
  for (const option of [...select.options]) if (option.dataset.own) option.remove();
  const names = fonts.map(({ name }) => name);
  const known = [...select.options].some((option) => option.value === value);
  for (const name of known || names.includes(value) || !value ? names : [...names, value]) {
    const option = new Option(names.includes(name) ? name : `${name}（ファイルがありません）`, name);
    option.dataset.own = 'true';
    select.add(option);
  }
  select.value = value;
}

function showFontNote(slots) {
  const notes = [];
  const list = (names) => [...new Set(names)].map((name) => `「${name}」`).join('と');
  const chosen = [4, 6, 7].flatMap((slot) => slots[slot]?.font ?? []);
  const latin = [4, 6].flatMap((slot) => slots[slot]?.font ?? []).filter((font) => !font.japanese);
  if (latin.length) notes.push(`${list(latin.map(({ name }) => name))}には仮名がないので、英数字だけに使います。`);
  const thin = chosen.filter((font) => [[4, 5], [7, 8]].some(([slot, bold]) => slots[slot]?.font === font && !slots[bold]));
  if (thin.length) notes.push(`${list(thin.map(({ name }) => name))}の太字は、初めからある書体で組みます。同じ書体の太字のファイルを追加すると、それを使います。`);
  $('font-note').hidden = !notes.length;
  $('font-note').textContent = notes.join('');
}

// ---- 名前を付けた色

let swatches = [];
const COLOR_LIMIT = 20;
/** 初めからある色。engine/src/markup.rs と同じにする。 */
const COLOR_VALUES = { 赤: '#c00000', 青: '#0b4f9e', 緑: '#1b6e3c', 橙: '#c05a00', 紫: '#6b3fa0', 茶: '#7a4a1e', 灰: '#666666' };
const COLOR_NAME = /^[^[\]{}\n]{1,20}$/;
const HEX = /^#[0-9a-f]{6}$/i;

/** 原稿と表紙の文字の中の、色の名前を替える。 */
function replaceColorName(before, after) {
  for (const name of ['text', ...CONTENT_SETTINGS]) {
    const field = form.elements[name];
    const value = field.value.replace(/\]\{([^}\n]*)\}/g, (whole, found) => (found.trim() === before ? `]{${after}}` : whole));
    if (value !== field.value) field.value = value;
  }
}

function listColors() {
  $('colors').replaceChildren(...swatches.map((swatch) => {
    const item = listItem(swatch.name, ['消す', () => {
      // 使っているところの見た目が変わらないよう、名前を色の値に替える。
      replaceColorName(swatch.name, swatch.value);
      swatches = swatches.filter((other) => other !== swatch);
      listColors();
      changed(0);
    }]);
    const value = document.createElement('input');
    value.type = 'color';
    value.value = swatch.value;
    value.setAttribute('aria-label', `${swatch.name} の色`);
    value.addEventListener('input', () => {
      swatch.value = value.value;
      changed(60);
    });
    value.addEventListener('change', offerColors);
    const name = document.createElement('input');
    name.type = 'text';
    name.maxLength = 20;
    name.value = swatch.name;
    name.setAttribute('aria-label', '色の名前');
    name.addEventListener('change', () => {
      const wanted = name.value.trim();
      if (wanted === swatch.name) return;
      if (!COLOR_NAME.test(wanted) || swatches.some((other) => other.name === wanted)) {
        name.value = swatch.name;
        notice = wanted ? `「${wanted}」は、色の名前に使えません。ほかの色と違う名前にし、括弧は使わないでください。` : '色の名前を入れてください。';
      } else {
        replaceColorName(swatch.name, wanted);
        swatch.name = wanted;
        listColors();
      }
      changed(0);
    });
    item.firstChild.replaceWith(value, name);
    return item;
  }));
  offerColors();
}

/** 登録した色を、文字の色の選択肢と、色を選ぶ画面の候補に加える。 */
function offerColors() {
  for (const select of [$('frame-background'), $('frame-border')]) {
    for (const option of [...select.options]) if (option.dataset.own) option.remove();
    const first = select.options[2];
    for (const { name } of swatches) {
      const option = new Option(name, name);
      option.dataset.own = 'true';
      select.add(option, first);
    }
  }
  $('page-colors').replaceChildren(...[['', '本文の色', form.elements.textColor.value], ...swatches.map(({ name, value }) => [name, name, value]), ...Object.entries(COLOR_VALUES).map(([name, value]) => [name, name, value])].map(([value, name, shown]) => {
    const button = Object.assign(document.createElement('button'), { type: 'button', title: name });
    button.dataset.color = value;
    const chip = document.createElement('i');
    chip.style.background = shown;
    button.append(chip, name);
    return button;
  }));
  $('swatches').replaceChildren(...swatches.map(({ name, value }) => new Option(name, value)));
}

// ---- ひな形

const TEMPLATES = `${STORE}-templates`;
const TEMPLATE_NAME = /^(?!\.)[^\\/:*?"<>|\p{C}]{1,60}(?<!\.)$/u;
/** 数で保存する設定。 */
const NUMBERS = ['marginTop', 'marginBottom', 'marginSide', 'fontSize', 'lineHeight', 'columns', 'contentsDepth', 'gutter'];
/** 画面の欄と、ひな形とで名前が違う設定。 */
const RENAMED = { family: 'bodyFont', headings: 'headingFont', latin: 'latinFont' };
let templates = [];

/** 画面の値を、ひな形に保存する形に直す。 */
function settingsOf({ text, width, height, paper, colors, ...values }) {
  const settings = { colors: colors.map(({ name, value }) => ({ name, value })) };
  const size = Object.keys(PAPER_SIZES).find((name) => PAPER_SIZES[name].join('x') === paper);
  settings.paper = size ?? { width: Number(width), height: Number(height) };
  for (const [name, value] of Object.entries(values)) {
    if (!NUMBERS.includes(name)) settings[RENAMED[name] ?? name] = value;
    else if (value !== '') settings[name] = Number(value);
  }
  return settings;
}

/** ひな形の設定を画面の値に直す。形の正しくない値は使わない。 */
function valuesOf(settings) {
  const values = {};
  const { paper } = settings;
  if (typeof paper === 'string' && Object.hasOwn(PAPER_SIZES, paper)) values.paper = PAPER_SIZES[paper].join('x');
  else if (paper && [paper.width, paper.height].every(Number.isFinite)) Object.assign(values, { paper: 'custom', width: `${paper.width}`, height: `${paper.height}` });
  for (const [name, current] of Object.entries(readForm())) {
    // 用紙と色は、別の形で保存しているので、ここでは扱わない。
    if (['text', 'paper', 'width', 'height', 'colors', ...CONTENT_SETTINGS].includes(name)) continue;
    const value = settings[RENAMED[name] ?? name];
    if (NUMBERS.includes(name) ? !Number.isFinite(value) : typeof value !== typeof current) continue;
    const field = form.elements[name];
    const choices = field instanceof RadioNodeList ? [...field].map((radio) => radio.value) : [...(field.options ?? [])].map((option) => option.value);
    if (choices.length && !RENAMED[name] && !choices.includes(`${value}`)) continue;
    values[name] = NUMBERS.includes(name) ? `${value}` : value;
  }
  if (Array.isArray(settings.colors)) {
    values.colors = settings.colors.filter((color, index, all) => typeof color?.name === 'string' && COLOR_NAME.test(color.name) && typeof color.value === 'string' && HEX.test(color.value) && all.findIndex((other) => other?.name === color.name) === index).slice(0, COLOR_LIMIT);
  }
  return values;
}

function keepTemplates() {
  try {
    localStorage.setItem(TEMPLATES, JSON.stringify(templates));
  } catch {
    notice = 'ひな形をブラウザーに保存できませんでした。必要なひな形は「書き出す」でファイルに残してください。';
  }
  listTemplates();
}

function listTemplates() {
  $('templates').replaceChildren(...templates.map((template) => listItem(
    template.name,
    ['使う', () => applyStyle(template.name, valuesOf(template.settings))],
    ['書き出す', () => save({ url: URL.createObjectURL(new Blob([JSON.stringify(template, null, 2)], { type: 'application/json' })), name: `${template.name}.json` })],
    ['消す', () => {
      const before = templates;
      templates = templates.filter((other) => other !== template);
      keepTemplates();
      toast(`ひな形「${template.name}」を消しました。`, ['元に戻す', () => { templates = before; keepTemplates(); }]);
    }],
  )));
}

function saveTemplate() {
  const name = $('template-name').value.trim();
  if (!TEMPLATE_NAME.test(name)) return showWarning(name ? 'ひな形の名前に使えない記号があります。' : 'ひな形の名前を入れてください。');
  // 同じ名前のひな形は、今の書式に置き換える。
  templates = [...templates.filter((template) => template.name !== name), makeTemplate(name, settingsOf(readForm()))];
  $('template-name').value = '';
  keepTemplates();
  toast(`ひな形「${name}」を保存しました。`);
}

async function openTemplate(file) {
  let template;
  try {
    template = JSON.parse(await file.text());
  } catch {}
  if (template?.format !== 'kumi-template' || template.version !== 1 || typeof template.settings !== 'object' || !template.settings) {
    return showWarning(`「${file.name}」は、ひな形のファイルではありません。`);
  }
  const base = typeof template.name === 'string' && TEMPLATE_NAME.test(template.name) ? template.name : 'ひな形';
  let name = base;
  for (let i = 2; templates.some((other) => other.name === name); i++) name = `${base.slice(0, 55)}-${i}`;
  templates.push(makeTemplate(name, template.settings));
  keepTemplates();
  applyStyle(name, valuesOf(template.settings));
}

/** 文章を残したまま、体裁だけを替える。 */
function applyStyle(name, values) {
  stopEditing();
  const before = past.states[past.now];
  writeForm(values);
  changed(0);
  if (past.states[past.now] === before) return toast(`今の体裁は「${name}」と同じです。`);
  toast(`「${name}」の体裁にしました。`, undoLast());
}

// ---- 画像

/** 原稿に書く名前から、識別子、元のデータ、画面に描く画像を引く。 */
const images = new Map();
/** 消した画像。取り消しで戻せるよう、画面を閉じるまで残す。 */
const removedImages = new Map();
const IMAGE_LIMIT = 30e6;

const STORES = ['images', 'fonts', 'font-files', 'profiles'];

/** 画像と書体を次に開いたときも使えるよう、IndexedDB に置く。使えない設定のブラウザーでは、開いている間だけ使う。 */
function browserStore(name, mode, use) {
  return new Promise((resolve, reject) => {
    const opening = indexedDB.open(STORE, 3);
    opening.onupgradeneeded = () => {
      const known = opening.result.objectStoreNames;
      for (const store of STORES) if (!known.contains(store)) opening.result.createObjectStore(store);
    };
    opening.onerror = () => reject(opening.error);
    opening.onsuccess = () => {
      const transaction = opening.result.transaction(name, mode);
      const request = use(transaction.objectStore(name));
      transaction.oncomplete = () => { opening.result.close(); resolve(request.result); };
      const fail = () => { opening.result.close(); reject(transaction.error); };
      transaction.onerror = transaction.onabort = fail;
    };
  });
}

/** JPEG と PNG 以外の画像は、ブラウザーで読めれば PNG に直す。 */
async function readImage(blob) {
  const start = new Uint8Array(await blob.slice(0, 4).arrayBuffer());
  const kept = (start[0] === 0xff && start[1] === 0xd8) || (start[0] === 0x89 && start[1] === 0x50);
  const bitmap = await createImageBitmap(blob);
  if (kept) return { bitmap, bytes: await blob.arrayBuffer() };
  const canvas = document.createElement('canvas');
  [canvas.width, canvas.height] = [bitmap.width, bitmap.height];
  canvas.getContext('2d').drawImage(bitmap, 0, 0);
  const png = await new Promise((resolve) => canvas.toBlob(resolve, 'image/png'));
  return { bitmap, bytes: await png.arrayBuffer() };
}

let nextImage = 0;
async function keepImage(name, blob) {
  images.set(name, { key: `${nextImage++}`, ...(await readImage(blob)) });
}

/** 画像を加え、原稿に書く。`place` は、画像ごとの置き方の記述。 */
async function addImages(files, place = '', insert = insertObject) {
  const lines = [];
  for (const file of files) {
    // 記法の区切りに使う文字は、名前から除く。同じ名前の画像は、番号を付けて分ける。
    const base = file.name.normalize('NFC').replace(/[()\[\]{}\n]/g, '_') || '画像.png';
    let name = base;
    for (let i = 2; images.has(name) || removedImages.has(name); i++) name = base.replace(/(\.[^.]*)?$/, `-${i}$1`);
    try {
      if (file.size > IMAGE_LIMIT) throw new Error();
      await keepImage(name, file);
    } catch {
      showWarning(`「${file.name}」を読み込めませんでした。30 MB までの JPEG、PNG などの画像を選んでください。`);
      continue;
    }
    lines.push(`![](${name})${place}`);
    await browserStore('images', 'readwrite', (store) => store.put(images.get(name).bytes, name)).catch(() => {});
  }
  if (lines.length) insert(lines.join('\n'));
  listImages();
}

function listImages() {
  const { text: { value: written } } = form.elements;
  const unused = (name) => !written.includes(`](${name})`);
  // 見本の挿絵は、使っている間だけ並べる。
  $('images').replaceChildren(...[...images.keys()].filter((name) => name !== STATION || !unused(name)).map((name) => listItem(unused(name) ? `${name}（使っていません）` : name, ['消す', () => {
    const spare = unused(name);
    removedImages.set(name, images.get(name));
    images.delete(name);
    browserStore('images', 'readwrite', (store) => store.delete(name)).catch(() => {});
    // 原稿の中の、この画像だけの記述も消す。
    const { text } = form.elements;
    const mark = (line) => line.replace(/!\[[^\]]*\]\(([^)]*)\)(\{[^}]*\})?/g, (whole, found) => (found.trim() === name ? '' : whole));
    text.value = text.value.split('\n').flatMap((line) => {
      const rest = mark(line);
      return rest !== line && !rest.trim() ? [] : [rest];
    }).join('\n');
    listImages();
    changed(0);
    // 使っていない画像を消しても文書は変わらないので、画像だけを戻す。
    toast(`画像「${name}」を消しました。`, spare ? ['元に戻す', () => restoreImages(`](${name})`)] : undoLast());
  }])));
}

/** 取り消しで原稿に戻った画像を、使えるようにする。 */
function restoreImages(text) {
  for (const [name, image] of removedImages) {
    if (!text.includes(`](${name})`)) continue;
    images.set(name, image);
    removedImages.delete(name);
    browserStore('images', 'readwrite', (store) => store.put(image.bytes, name)).catch(() => {});
  }
  listImages();
}

async function loadImages(options) {
  options.images = {};
  for (const [name, { key }] of images) {
    if (options.text.includes(`](${name})`)) options.images[name] = key;
  }
  const needed = new Set(Object.values(options.images));
  for (const key of [...loadedImages].filter((key) => !needed.has(key))) {
    await call('forget', { key });
    loadedImages.delete(key);
  }
  for (const [name, { key, bytes }] of images) {
    if (!needed.has(key) || loadedImages.has(key)) continue;
    try {
      await call('image', { key, bytes });
      loadedImages.add(key);
    } catch (error) {
      if (error.fatal) throw error;
      delete options.images[name];
    }
  }
}

// ---- 設定

function readForm() {
  const values = { colors: swatches };
  for (const field of form.elements) {
    if (!field.name) continue;
    if (field.type === 'checkbox') values[field.name] = field.checked;
    else if (field.type !== 'radio' || field.checked) values[field.name] = field.value;
  }
  return values;
}

function writeForm(values) {
  if (values.colors) {
    swatches = values.colors.map((color) => ({ ...color }));
    listColors();
  }
  for (const [name, value] of Object.entries(values)) {
    const field = form.elements.namedItem(name);
    if (!field) continue;
    if (field.type === 'checkbox') field.checked = value;
    else if (['family', 'headings', 'latin'].includes(name)) offerFonts(field, value);
    else field.value = value;
  }
}

function engineOptions(values) {
  const [width, height] = values.paper === 'custom' ? [values.width, values.height] : values.paper.split('x');
  const number = (value) => (value === '' ? -1 : Number(value));
  return {
    text: values.text,
    vertical: values.direction === 'vertical',
    width: number(width),
    height: number(height),
    marginTop: number(values.marginTop),
    marginBottom: number(values.marginBottom),
    marginSide: number(values.marginSide),
    fontSize: number(values.fontSize),
    lineHeight: number(values.lineHeight),
    columns: Number(values.columns),
    justify: values.justify,
    indent: values.indent,
    proportional: values.proportional,
    hanging: values.hanging,
    pageNumbers: values.pageNumbers,
    headingColor: values.headingColor,
    textColor: values.textColor,
    accentColor: values.accentColor,
    filledHeader: values.filledHeader,
    colors: values.colors,
    title: values.title,
    cover: values.cover,
    subtitle: values.subtitle,
    author: values.author,
    date: values.date,
    contents: values.contents,
    contentsDepth: Number(values.contentsDepth),
    chapterBreaks: values.chapterBreaks,
    runningHead: values.runningHead,
    facing: values.facing,
    gutter: number(values.gutter),
  };
}

function remember() {
  // 保存できない設定のブラウザーでも、編集と出力は続けられるようにする。
  let kept = true;
  try { localStorage.setItem(STORE, JSON.stringify(readForm())); } catch { kept = false; }
  $('saved').hidden = false;
  $('saved').textContent = kept ? 'このブラウザーに保存済み' : 'ブラウザーに保存できません。閉じる前に PDF を保存してください';
}

function recall() {
  try {
    const values = JSON.parse(localStorage.getItem(STORE));
    // 前の版で保存した書体の名前を直す。
    const names = { serif: 'mincho', sans: 'gothic' };
    for (const key of ['family', 'headings']) if (values?.[key]) values[key] = names[values[key]] ?? values[key];
    return values;
  } catch { return null; }
}

// ---- 組版と表示

let sheet = null;
/** 今の設定では組めないので、最後に組めた紙面を見せている。 */
let broken = true;
let wanted = 0;
let running = null;
/** 次に組んだ後に、一度だけ見せる知らせ。 */
let notice = '';

/** 最新の設定で組む。組んでいる間に設定が変わったら、終わった後にもう一度だけ組む。 */
function refresh() {
  wanted++;
  running ??= (async () => {
    try {
      let done;
      do {
        done = wanted;
        await compose();
      } while (done !== wanted);
    } finally {
      running = null;
    }
  })();
  return running;
}

async function compose() {
  const [told, turn] = [notice, wanted];
  const values = readForm();
  const chosen = chooseFonts(fonts, { body: values.family, heading: values.headings, latin: values.latin });
  const options = { ...engineOptions(values), ...chosen.options, spots: true, caret: unfinishedAt() };
  try {
    const wrong = checkFields();
    if (wrong) throw new Error(wrong);
    if (!worker) await startEngine();
    showFontNote(chosen.slots);
    await loadFonts(options, chosen.slots);
    await loadImages(options);
    const result = await call('compose', { options });
    for (const [face, glyph, path] of result.outlines) outlines.set(`${face}/${glyph}`, new Path2D(path));
    sheet = { ...result, vertical: options.vertical, text: options.text, held: options.caret === undefined ? undefined : lineAt(options.text, options.caret).from };
    broken = false;
    showWarning([
      told,
      chosen.missing.length && `書体のファイルがないので、初めからある書体で組んでいます: ${chosen.missing.join('、')}`,
      result.missing.length && `書体にない文字があります: ${result.missing.slice(0, 20).join(' ')}`,
      result.missingImages.length && `画像が見つかりません: ${result.missingImages.join('、')}`,
    ].filter(Boolean).join('　'));
    // 組んでいる間に加わった知らせと、すぐに組み直すときの知らせは、次に出す。
    if (notice === told && wanted === turn) notice = '';
    $('status').textContent = '';
    $('count').textContent = `${result.pages.length} ページ`;
    showNow();
    showPages();
  } catch (error) {
    broken = true;
    $('status').textContent = '';
    markField(error.message, options);
    showWarning(error.message);
    if (error.fatal) {
      worker.terminate();
      worker = null;
    }
  }
  sheetChanged();
  $('pages').classList.toggle('stale', broken);
  $('save').disabled = $('output-open').disabled = $('print').disabled = $('press-open').disabled = broken;
}

let closedWarning = '';
function showWarning(message) {
  // 閉じた知らせは、内容が変わるまで出し直さない。
  if (message !== closedWarning) closedWarning = '';
  $('warning').hidden = !message || message === closedWarning;
  $('warning').firstElementChild.textContent = message;
}
$('warning-close').addEventListener('click', () => {
  closedWarning = $('warning').firstElementChild.textContent;
  $('warning').hidden = true;
});

// ---- 使えない値の知らせ

function clearFieldErrors() {
  for (const field of form.querySelectorAll('[aria-invalid]')) {
    field.removeAttribute('aria-invalid');
    field.closest('label').querySelector('.field-error')?.remove();
  }
}

function fieldError(name, message) {
  const field = form.elements[name];
  if (field.getAttribute('aria-invalid')) return;
  field.setAttribute('aria-invalid', 'true');
  const note = document.createElement('span');
  note.className = 'field-error';
  note.textContent = message;
  field.closest('label').append(note);
  // 畳んであると、直すところが見えない。
  for (let up = field.closest('details'); up; up = up.parentElement.closest('details')) up.open = true;
}

const labelOf = (field) => field.closest('label').firstChild.textContent.replace(/（.*/, '').trim();

/** 範囲の外の値があれば、その欄に示し、理由を返す。 */
function checkFields() {
  clearFieldErrors();
  const wrong = [...form.querySelectorAll('input[type=number][name]')].filter((field) => !field.closest('[data-custom][hidden]') && (field.value === '' || field.validity.rangeUnderflow || field.validity.rangeOverflow));
  for (const field of wrong) fieldError(field.name, `${field.min}〜${field.max} の値を入れてください`);
  return wrong.length ? `${wrong.map((field) => `${labelOf(field)}（${field.min}〜${field.max}）`).join('、')}の値を直すと、紙面を組み直します。` : '';
}

/** 組めなかった理由が設定にあるとき、直す欄を示す。 */
function markField(message, { vertical, width, height, marginTop, marginBottom, marginSide, gutter, fontSize, lineHeight, columns }) {
  for (const [words, name] of [['下の余白を', 'marginBottom'], ['上の余白を', 'marginTop']]) if (message.includes(words)) return fieldError(name, message.match(/(\d+ mm 以上)/)?.[1] ?? message);
  if (!message.startsWith('文字を置く場所')) return;
  const point = 25.4 / 72;
  const [across, along] = [3 * fontSize * lineHeight * point, (5 * columns + 2 * (columns - 1)) * fontSize * point];
  const [wide, high] = vertical ? [across, along] : [along, across];
  const most = Math.floor((width - gutter - wide) / 2);
  if (marginSide > most && most >= 0) fieldError('marginSide', `${most} mm 以下にすると収まります`);
  else if (marginTop + marginBottom > height - high) fieldError(marginTop > marginBottom ? 'marginTop' : 'marginBottom', `上と下を合わせて ${Math.max(0, Math.floor(height - high))} mm 以下にすると収まります`);
  else fieldError(columns > 1 ? 'columns' : 'fontSize', '小さくすると収まります');
}

function draw(canvas, page, cssWidth) {
  // iPhone と iPad では大きな Canvas を作れないので、画素数に上限を設ける。
  const limit = Math.sqrt(12e6 / (cssWidth * cssWidth * sheet.height / sheet.width));
  const ratio = Math.min(window.devicePixelRatio || 1, limit);
  canvas.width = Math.round(cssWidth * ratio);
  canvas.height = Math.round(cssWidth * ratio * sheet.height / sheet.width);
  const context = canvas.getContext('2d');
  const scale = canvas.width / sheet.width;
  context.fillStyle = '#fff';
  context.fillRect(0, 0, canvas.width, canvas.height);
  context.fillStyle = '#000';
  context.setTransform(scale, 0, 0, scale, 0, 0);
  const pictures = (above) => {
    for (const [key, rect, crop, raised] of page.images) {
      const image = raised === above && [...images.values()].find((image) => image.key === key);
      if (!image) continue;
      context.save();
      if (crop) {
        context.beginPath();
        context.rect(...crop);
        context.clip();
      }
      context.drawImage(image.bitmap, ...rect);
      context.restore();
    }
  };
  pictures(false);
  for (const [x, y, width, height, color] of page.rules) {
    context.fillStyle = color;
    context.fillRect(x, y, width, height);
  }
  // 囲みの地の色より上に置く画像。
  pictures(true);
  context.lineCap = context.lineJoin = 'round';
  for (const [outline, color, stroke] of page.shapes) {
    context.fillStyle = context.strokeStyle = color;
    context.lineWidth = stroke;
    context[stroke ? 'stroke' : 'fill'](new Path2D(outline));
  }
  context.fillStyle = '#000';
  const { glyphs, colors } = page;
  let nextColor = 0;
  for (let i = 0; i < glyphs.length; i += 6) {
    if (colors[nextColor]?.[0] === i / 6) context.fillStyle = colors[nextColor++][1];
    const path = outlines.get(`${glyphs[i]}/${glyphs[i + 1]}`);
    if (!path) continue;
    const [x, y] = [glyphs[i + 2] * scale, glyphs[i + 3] * scale];
    // 輪郭は 1000 分の 1 の大きさを単位にし、上向きを正とする。
    const unit = glyphs[i + 4] * scale / 1000;
    if (glyphs[i + 5]) context.setTransform(0, unit, unit, 0, x, y);
    else context.setTransform(unit, 0, 0, -unit, x, y);
    context.fill(path);
  }
}

// 見えているページだけを描き、離れたページの画像は捨てる。
const watcher = new IntersectionObserver((entries) => {
  for (const { target, isIntersecting } of entries) {
    const page = sheet?.pages[target.dataset.index];
    const canvas = target.firstChild;
    if (isIntersecting && page) draw(canvas, page, target.clientWidth);
    else canvas.width = canvas.height = 0;
  }
}, { rootMargin: '600px' });

function pageWidth() {
  const view = $('pages');
  const style = getComputedStyle(view);
  const width = view.clientWidth - parseFloat(style.paddingLeft) - parseFloat(style.paddingRight);
  const { value } = $('zoom');
  if (Number(value)) return sheet.width * CSS_PIXELS_PER_POINT * value / 100;
  if (value === 'width') return width;
  return Math.min(width, (view.clientHeight - 48) * sheet.width / sheet.height);
}

/** 枠の置き方に直したほうがよい点があるとき、その枠の角に印を出す。 */
function frameNotice([start, , [x, y], , troubles]) {
  const button = document.createElement('button');
  button.type = 'button';
  button.className = 'notice';
  button.textContent = '!';
  button.title = troubles.join('\n');
  button.setAttribute('aria-label', `枠を直す: ${troubles.join(' ')}`);
  const percent = (value, whole) => `${Math.min(Math.max(value / whole, 0), 0.95) * 100}%`;
  Object.assign(button.style, { left: percent(x, sheet.width), top: percent(y, sheet.height) });
  button.addEventListener('click', () => {
    startEditing();
    pick(start);
  });
  return button;
}

/** 目次の行を押すと、そのページを見せる。 */
function contentsLink([[x, y, width, height], target]) {
  const button = document.createElement('button');
  button.type = 'button';
  button.setAttribute('aria-label', `${target + 1} ページ目を見る`);
  const percent = (value, whole) => `${value / whole * 100}%`;
  Object.assign(button.style, { left: percent(x, sheet.width), top: percent(y, sheet.height), width: percent(width, sheet.width), height: percent(height, sheet.height) });
  button.addEventListener('click', () => $('pages').children[target].scrollIntoView({ block: 'start', inline: 'nearest' }));
  return button;
}

function showPages() {
  if (!sheet) return;
  const view = $('pages');
  const { scrollTop } = view;
  const width = Math.max(80, Math.floor(pageWidth()));
  view.classList.toggle('vertical', sheet.vertical);
  watcher.disconnect();
  while (view.children.length > sheet.pages.length) view.lastChild.remove();
  while (view.children.length < sheet.pages.length) {
    const page = document.createElement('div');
    page.className = 'page';
    const canvas = document.createElement('canvas');
    canvas.setAttribute('role', 'img');
    page.append(canvas);
    view.append(page);
  }
  [...view.children].forEach((page, index) => {
    page.dataset.index = index;
    page.firstChild.setAttribute('aria-label', `${index + 1} ページ目`);
    const notices = sheet.pages[index].boxes.filter(([, , , , troubles]) => troubles.length);
    page.replaceChildren(page.firstChild, ...sheet.pages[index].links.map((link) => contentsLink(link)), ...notices.map(frameNotice));
    page.style.width = `${width}px`;
    page.style.height = `${width * sheet.height / sheet.width}px`;
    watcher.observe(page);
  });
  view.scrollTop = scrollTop;
  const percent = Math.round(width / sheet.width / CSS_PIXELS_PER_POINT * 100);
  for (const [value, name] of [['page', 'ページ全体'], ['width', '幅に合わせる']]) {
    const option = $('zoom').querySelector(`[value=${value}]`);
    option.textContent = $('zoom').value === value ? `${name} ${percent}%` : name;
  }
}

/** 今の大きさから、一段だけ拡大か縮小する。 */
function zoomBy(direction) {
  if (!sheet) return;
  const now = $('pages').firstElementChild.clientWidth / sheet.width / CSS_PIXELS_PER_POINT * 100;
  const steps = [...$('zoom').options].map(({ value }) => Number(value)).filter(Boolean).sort((a, b) => a - b);
  const next = direction > 0 ? steps.find((step) => step > now + 2) : steps.findLast((step) => step < now - 2);
  // 狭い画面では大きさの一覧を出さないので、途中で幅に合う大きさを通る。
  const fit = ($('pages').clientWidth - 24) / sheet.width / CSS_PIXELS_PER_POINT * 100;
  if (narrow.matches && (direction > 0 ? now < fit - 2 && !(next < fit) : now > fit + 2 && !(next > fit))) return setZoom('width');
  if (next) setZoom(next);
}

function setZoom(value) {
  const select = $('zoom');
  if (![...select.options].some((option) => option.value === `${value}`)) select.add(new Option(`${value}%`, value));
  select.value = `${value}`;
  resizePages();
}

/** 表示の大きさだけを変える。 */
function resizePages() {
  showPages();
  showSelection();
}

// ---- 出力

/** 今の文章を組み直して PDF にする。write は書き出すエンジンの呼び出し。 */
async function makePdf(write = () => call('pdf'), suffix = '') {
  // 書きかけの空の行を、PDF に残さない。
  stopEditing();
  clearTimeout(timer);
  await refresh();
  if (broken) return null;
  const bytes = await write();
  const title = (sheet.title ?? '').replace(/[\\/:*?"<>|\s]+/g, ' ').trim().slice(0, 60);
  return { url: URL.createObjectURL(new Blob([bytes], { type: 'application/pdf' })), name: `${title || '文書'}${suffix}.pdf` };
}

async function output(button, use, ...how) {
  button.disabled = true;
  try {
    const pdf = await makePdf(...how);
    if (pdf) use(pdf);
  } catch (error) {
    showWarning(error.message);
  } finally {
    button.disabled = broken;
  }
}

function save({ url, name }) {
  const link = document.createElement('a');
  link.href = url;
  link.download = name;
  document.body.append(link);
  link.click();
  link.remove();
  setTimeout(() => URL.revokeObjectURL(url), 60_000);
  toast(`「${name}」を書き出しました。`);
}

/** ブラウザーの PDF 表示を使って印刷する。直接開けないブラウザーのために、PDF を開くリンクも出す。 */
function print({ url }) {
  document.querySelector('iframe')?.remove();
  const offerLink = (message) => {
    const link = document.createElement('a');
    link.href = url;
    link.target = '_blank';
    link.textContent = 'PDF を開く';
    toast(message, link);
  };
  const manual = 'PDF を開いて印刷してください。';
  if (navigator.pdfViewerEnabled === false) return offerLink(manual);
  offerLink('印刷の画面が開かないときは、PDF から印刷できます。');
  const frame = document.createElement('iframe');
  frame.title = '印刷用の PDF';
  // display: none では PDF を読み込まないブラウザーがある。
  frame.style.cssText = 'position:fixed;right:0;bottom:0;width:1px;height:1px;border:0;opacity:0';
  frame.onload = () => {
    try {
      frame.contentWindow.focus();
      frame.contentWindow.print();
    } catch {
      offerLink(manual);
    }
  };
  frame.src = url;
  document.body.append(frame);
}

$('save').addEventListener('click', () => output($('save'), save));
$('print').addEventListener('click', () => output($('print'), print));

// ---- 入力

$('add-image').addEventListener('click', () => {
  // ファイルを選ぶ画面を開くと編集が終わるので、入れるところを先に決めておく。
  imagePlace = insertionPoint();
  $('image-file').click();
});
let imagePlace;
$('image-file').addEventListener('change', async ({ target }) => {
  const at = imagePlace;
  imagePlace = undefined;
  await addImages([...target.files], '', (lines) => insertObject(lines, at));
  target.value = '';
});
$('add-font').addEventListener('click', () => $('font-file').click());
$('font-file').addEventListener('change', async ({ target }) => {
  const files = [...target.files];
  target.value = '';
  $('add-font').disabled = true;
  await addFonts(files);
  $('add-font').disabled = false;
});
$('add-color').addEventListener('click', () => {
  if (swatches.length >= COLOR_LIMIT) return showWarning(`登録できる色は ${COLOR_LIMIT} 色までです。`);
  let name = '会社の色';
  for (let i = 2; swatches.some((swatch) => swatch.name === name); i++) name = `会社の色${i}`;
  swatches.push({ name, value: '#0b5d4e' });
  listColors();
  changed(0);
  $('colors').lastChild.querySelector('[type=text]').select();
});
$('template-save').addEventListener('click', saveTemplate);
$('template-name').addEventListener('keydown', (event) => {
  if (event.key === 'Enter' && !event.isComposing) saveTemplate();
});
$('template-open').addEventListener('click', () => $('template-file').click());
$('template-file').addEventListener('change', async ({ target }) => {
  if (target.files[0]) await openTemplate(target.files[0]);
  target.value = '';
});
$('text').addEventListener('keydown', (event) => {
  if (event.key.toLowerCase() !== 'b' || !(event.ctrlKey || event.metaKey) || event.altKey || event.shiftKey) return;
  event.preventDefault();
  toggleBold();
});
$('add-table').addEventListener('click', () => insertObject('| 項目 | 内容 | 数 |\n|---|---|--:|\n| 一つ目 |  | 1 |\n| 二つ目 |  | 2 |'));
$('add-rule').addEventListener('click', () => insertObject('---'));
$('add-break').addEventListener('click', () => insertObject('==='));

const pictures = (transfer) => [...(transfer?.files ?? [])].filter((file) => file.type.startsWith('image/'));
$('text').addEventListener('paste', (event) => {
  const files = pictures(event.clipboardData);
  // 表計算ソフトからの貼り付けには、文字と一緒に画像が付くことがある。
  if (!files.length || event.clipboardData.types.includes('text/plain')) return;
  event.preventDefault();
  addImages(files);
});
for (const type of ['dragover', 'dragleave', 'drop']) {
  for (const place of [$('text'), $('pages')]) {
    place.addEventListener(type, (event) => {
      if (!event.dataTransfer?.types.includes('Files')) return;
      event.preventDefault();
      place.classList.toggle('dropping', type === 'dragover');
      if (type === 'drop') addImages(pictures(event.dataTransfer));
    });
  }
}

let timer;
function changed(delay) {
  const { paper, cover, contents } = form.elements;
  for (const [name, shown] of [['custom', paper.value === 'custom'], ['cover', cover.checked], ['contents', contents.checked]]) {
    for (const field of form.querySelectorAll(`[data-${name}]`)) field.hidden = !shown;
  }
  keepHistory();
  listImages();
  followText();
  remember();
  clearTimeout(timer);
  timer = setTimeout(refresh, delay);
}

form.addEventListener('submit', (event) => event.preventDefault());
form.addEventListener('input', (event) => {
  if (event.target.name) changed(60);
});
$('text').addEventListener('input', () => {
  past.typed = true;
  changed(150);
});

const PRESET_NAMES = { booklet: '縦書きの冊子', report: '横書きの報告書' };
for (const button of form.querySelectorAll('[data-preset]')) {
  button.addEventListener('click', () => applyStyle(PRESET_NAMES[button.dataset.preset], PRESETS[button.dataset.preset]));
}

/** 新しい文書にする。前の文書には、取り消しで戻れる。 */
function openDocument(text, preset) {
  stopEditing();
  writeForm({ ...PRESETS[preset], ...FRESH, text });
  $('pages').scrollTop = $('pages').scrollLeft = 0;
  changed(0);
}

async function openSample(name) {
  // 見本の挿絵は、ほかの画像と同じように扱う。
  if (name === 'booklet' && !images.has(STATION)) {
    removedImages.delete(STATION);
    await keepImage(STATION, await (await fetch(assets.station)).blob());
    browserStore('images', 'readwrite', (store) => store.put(images.get(STATION).bytes, STATION)).catch(() => {});
    listImages();
  }
  const text = await (await fetch(assets[name])).text();
  openDocument(name === 'booklet' ? text.replace('\n', `\n![](${STATION}){x=左 y=下 width=62%}\n`) : text, name);
}
const STATION = '始発の駅.png';

$('zoom').addEventListener('change', resizePages);
let resizing;
addEventListener('resize', () => {
  clearTimeout(resizing);
  resizing = setTimeout(() => { if (sheet) resizePages(); }, 100);
});

// edit.js も読み込んでから始める。
addEventListener('DOMContentLoaded', () => start().catch((error) => {
  $('status').textContent = '';
  showWarning(error.message);
}));

async function start() {
  offerColors();
  const saved = recall();
  try {
    templates = JSON.parse(localStorage.getItem(TEMPLATES)) ?? [];
    listTemplates();
  } catch {}
  try {
    const ids = await browserStore('fonts', 'readonly', (store) => store.getAllKeys());
    const faces = await browserStore('fonts', 'readonly', (store) => store.getAll());
    for (const [index, id] of ids.entries()) keepFont(id, faces[index]);
    listFonts();
  } catch {}
  try {
    const names = await browserStore('images', 'readonly', (store) => store.getAllKeys());
    const contents = await browserStore('images', 'readonly', (store) => store.getAll());
    for (const [index, name] of names.entries()) await keepImage(name, new Blob([contents[index]])).catch(() => {});
    listImages();
  } catch {}
  if (saved?.text !== undefined) {
    writeForm({ ...PRESETS.booklet, ...saved });
    changed(0);
  } else {
    await openSample('booklet');
    showWelcome();
  }
}

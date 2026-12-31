'use strict';

const $ = (id) => document.getElementById(id);
const form = $('settings');
const assets = JSON.parse($('assets').textContent);
const STORE = 'pine-web-demo';
const CSS_PIXELS_PER_POINT = 96 / 72;

const COMMON = { headingColor: '#000000', columns: '1', headings: 'same', lineHeight: '1.75', justify: true, indent: true, proportional: false, hanging: false, pageNumbers: true, width: '148', height: '210' };
const PRESETS = {
  booklet: { ...COMMON, direction: 'vertical', paper: '148x210', family: 'serif', fontSize: '10', marginTop: '20', marginBottom: '20', marginSide: '18' },
  report: { ...COMMON, direction: 'horizontal', paper: '210x297', family: 'sans', fontSize: '10.5', marginTop: '25', marginBottom: '25', marginSide: '25' },
};

// ---- エンジン

let worker;
let workerUrl;
let calls = new Map();
let nextCall = 0;
let engineBytes;
const fontBytes = [];
let loadedFonts = new Set();
const outlines = new Map();
let loadedImages = new Set();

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
  for (;;) {
    const { done, value } = await reader.read();
    if (done) break;
    parts.push(value);
    received += value.length;
    $('status').textContent = `${label}を読み込んでいます（${(received / 1e6).toFixed(1)} MB）`;
  }
  return new Blob(parts).arrayBuffer();
}

async function startEngine() {
  engineBytes ??= await download(assets.engine, '組版エンジン');
  worker?.terminate();
  for (const { reject } of calls.values()) reject(new Error('組版エンジンを起動し直しました。'));
  calls = new Map();
  loadedFonts = new Set();
  loadedImages = new Set();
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

async function loadFonts(options) {
  // 書体は一つ 5 MB 前後あるので、紙面に使うものだけを読み込む。
  const needed = [options.sans ? 2 : 0];
  if (/^#{1,3}[ 　]/m.test(options.text)) needed.push(options.sans || options.sansHeadings ? 3 : 1);
  if (options.cover || options.contents) needed.push(options.sans || options.sansHeadings ? 3 : 1);
  if (/^\s*\||\*\*/m.test(`${options.text}\n${options.title}${options.subtitle}${options.author}${options.date}`)) needed.push(options.sans ? 3 : 1);
  for (const slot of new Set(needed)) {
    if (loadedFonts.has(slot)) continue;
    fontBytes[slot] ??= await download(assets.fonts[slot], '書体');
    await call('font', { slot, bytes: fontBytes[slot] });
    loadedFonts.add(slot);
  }
}

// ---- 画像

/** 原稿に書く名前から、識別子、元のデータ、画面に描く画像を引く。 */
const images = new Map();
const IMAGE_LIMIT = 30e6;

/** 画像を次に開いたときも使えるよう、IndexedDB に置く。使えない設定のブラウザーでは、開いている間だけ使う。 */
function imageStore(mode, use) {
  return new Promise((resolve, reject) => {
    const opening = indexedDB.open(STORE, 1);
    opening.onupgradeneeded = () => opening.result.createObjectStore('images');
    opening.onerror = () => reject(opening.error);
    opening.onsuccess = () => {
      const transaction = opening.result.transaction('images', mode);
      const request = use(transaction.objectStore('images'));
      transaction.oncomplete = () => { opening.result.close(); resolve(request.result); };
      transaction.onerror = () => { opening.result.close(); reject(transaction.error); };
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

async function addImages(files) {
  const lines = [];
  for (const file of files) {
    // 記法の区切りに使う文字は、名前から除く。同じ名前の画像は、番号を付けて分ける。
    const base = file.name.normalize('NFC').replace(/[()\[\]{}\n]/g, '_') || '画像.png';
    let name = base;
    for (let i = 2; images.has(name); i++) name = base.replace(/(\.[^.]*)?$/, `-${i}$1`);
    try {
      if (file.size > IMAGE_LIMIT) throw new Error();
      await keepImage(name, file);
    } catch {
      showWarning(`「${file.name}」を読み込めませんでした。30 MB までの JPEG、PNG などの画像を選んでください。`);
      continue;
    }
    lines.push(`![](${name})`);
    await imageStore('readwrite', (store) => store.put(images.get(name).bytes, name)).catch(() => {});
  }
  if (lines.length) insertLines(lines.join('\n'));
  listImages();
}

function listImages() {
  $('images').replaceChildren(...[...images.keys()].map((name) => {
    const item = document.createElement('li');
    const label = document.createElement('span');
    label.textContent = label.title = name;
    const button = document.createElement('button');
    button.type = 'button';
    button.textContent = '消す';
    button.setAttribute('aria-label', `${name} を消す`);
    button.addEventListener('click', () => {
      images.delete(name);
      imageStore('readwrite', (store) => store.delete(name)).catch(() => {});
      // 原稿の中の、この画像だけの記述も消す。
      const { text } = form.elements;
      const mark = (line) => line.replace(/!\[[^\]]*\]\(([^)]*)\)(\{[^}]*\})?/g, (whole, found) => (found.trim() === name ? '' : whole));
      text.value = text.value.split('\n').flatMap((line) => {
        const rest = mark(line);
        return rest !== line && !rest.trim() ? [] : [rest];
      }).join('\n');
      listImages();
      changed(0);
    });
    item.append(label, button);
    return item;
  }));
}

/** カーソルのある行の次に入れる。取り消しの操作で戻せるよう、入力と同じ方法を使う。 */
function insertLines(lines) {
  const { text } = form.elements;
  const end = text.value.indexOf('\n', text.selectionEnd);
  const at = end < 0 ? text.value.length : end;
  replaceText(at, at, `${at ? '\n' : ''}${lines}`);
}

let replacing = false;
function replaceText(start, end, added) {
  const { text } = form.elements;
  text.focus();
  text.setSelectionRange(start, end);
  replacing = true;
  if (!document.execCommand('insertText', false, added)) text.setRangeText(added, start, end, 'end');
  replacing = false;
  changed(0);
}

/** 選んだ文字を記号で囲む。段落をまたぐ書式はないので、行ごとに囲む。 */
function wrapSelection(open, close) {
  const { text } = form.elements;
  const { selectionStart: start, selectionEnd: end } = text;
  const chosen = text.value.slice(start, end) || '文字';
  const wrapped = chosen.split('\n').map((line) => {
    // 見出しや箇条書きの記号は、囲みの外に残す。
    const [, mark, content] = line.match(/^(\s*(?:#{1,3}[ 　]|[-*+] |\d{1,3}[.)] )?)(.*)$/);
    return content.trim() ? `${mark}${open}${content}${close}` : line;
  }).join('\n');
  replaceText(start, end, wrapped);
  if (start === end) text.setSelectionRange(start + open.length, start + open.length + chosen.length);
  else text.setSelectionRange(start, start + wrapped.length);
}

/** 選んだ行を箇条書きにする。すべての行に同じ記号があるときは外す。 */
function toggleList(kind) {
  const { text } = form.elements;
  const start = text.value.lastIndexOf('\n', text.selectionStart - 1) + 1;
  // 行末の改行まで選んだときは、選んでいない次の行を含めない。
  const wholeLines = text.selectionEnd > text.selectionStart && text.value[text.selectionEnd - 1] === '\n';
  const next = text.value.indexOf('\n', text.selectionEnd - (wholeLines ? 1 : 0));
  const end = next < 0 ? text.value.length : next;
  const lines = text.value.slice(start, end).split('\n');
  const mark = kind === 'number' ? /^(\s*)\d{1,3}[.)] / : /^(\s*)[-*+] /;
  const remove = lines.every((line) => !line.trim() || mark.test(line)) && lines.some((line) => line.trim());
  let number = 0;
  const changedLines = lines.map((line) => {
    if (!line.trim() && lines.length > 1) return line;
    if (remove) return line.replace(mark, '$1');
    const [, space, content] = line.match(/^(\s*)(?:[-*+] |\d{1,3}[.)] )?(.*)$/);
    return `${space}${kind === 'number' ? `${++number}.` : '-'} ${content}`;
  }).join('\n');
  replaceText(start, end, changedLines);
  if (lines.length > 1) text.setSelectionRange(start, start + changedLines.length);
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
  const values = {};
  for (const field of form.elements) {
    if (!field.name) continue;
    if (field.type === 'checkbox') values[field.name] = field.checked;
    else if (field.type !== 'radio' || field.checked) values[field.name] = field.value;
  }
  return values;
}

function writeForm(values) {
  for (const [name, value] of Object.entries(values)) {
    const field = form.elements.namedItem(name);
    if (!field) continue;
    if (field.type === 'checkbox') field.checked = value;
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
    sans: values.family === 'sans',
    sansHeadings: values.headings === 'sans',
    justify: values.justify,
    indent: values.indent,
    proportional: values.proportional,
    hanging: values.hanging,
    pageNumbers: values.pageNumbers,
    headingColor: values.headingColor,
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
  try { localStorage.setItem(STORE, JSON.stringify(readForm())); } catch {}
}

function recall() {
  try { return JSON.parse(localStorage.getItem(STORE)); } catch { return null; }
}

// ---- 組版と表示

let sheet = null;
let wanted = 0;
let running = null;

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
  const options = { ...engineOptions(readForm()), spots: true, caret: unfinishedAt() };
  try {
    if (!worker) await startEngine();
    await loadFonts(options);
    await loadImages(options);
    const result = await call('compose', { options });
    for (const [face, glyph, path] of result.outlines) outlines.set(`${face}/${glyph}`, new Path2D(path));
    sheet = { ...result, vertical: options.vertical, text: options.text, held: options.caret === undefined ? undefined : lineAt(options.text, options.caret).from };
    showWarning([
      result.missing.length && `書体にない文字があります: ${result.missing.slice(0, 20).join(' ')}`,
      result.missingImages.length && `画像が見つかりません: ${result.missingImages.join('、')}`,
    ].filter(Boolean).join('　'));
    $('status').textContent = '';
    $('count').textContent = `${result.pages.length} ページ`;
    showPages();
  } catch (error) {
    sheet = null;
    $('status').textContent = '';
    $('count').textContent = '';
    $('pages').replaceChildren();
    showWarning(error.message);
    if (error.fatal) {
      worker.terminate();
      worker = null;
    }
  }
  sheetChanged();
  $('save').disabled = $('print').disabled = !sheet;
}

function showWarning(message) {
  $('warning').hidden = !message;
  $('warning').textContent = message;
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
  for (const [key, [x, y, width, height]] of page.images) {
    const image = [...images.values()].find((image) => image.key === key);
    if (image) context.drawImage(image.bitmap, x, y, width, height);
  }
  for (const [x, y, width, height, color] of page.rules) {
    context.fillStyle = color;
    context.fillRect(x, y, width, height);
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
  const actual = sheet.width * CSS_PIXELS_PER_POINT;
  if ($('zoom').value === 'actual') return actual;
  if ($('zoom').value === 'width') return width;
  // 縦に積む狭い画面では、一覧の高さが内容で決まるので画面の高さを使う。
  const height = matchMedia('(max-width: 800px)').matches ? innerHeight * 0.8 : view.clientHeight - 40;
  return Math.min(width, height * sheet.width / sheet.height);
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
    page.replaceChildren(page.firstChild, ...sheet.pages[index].links.map((link) => contentsLink(link)));
    page.style.width = `${width}px`;
    page.style.height = `${width * sheet.height / sheet.width}px`;
    watcher.observe(page);
  });
  view.scrollTop = scrollTop;
}

/** 表示の大きさだけを変える。 */
function resizePages() {
  showPages();
  showSelection();
}

// ---- 出力

async function makePdf() {
  // 書きかけの空の行を、PDF に残さない。
  stopEditing();
  clearTimeout(timer);
  await refresh();
  if (!sheet) return null;
  const bytes = await call('pdf');
  const title = (sheet.title ?? '').replace(/[\\/:*?"<>|\s]+/g, ' ').trim().slice(0, 60);
  return { url: URL.createObjectURL(new Blob([bytes], { type: 'application/pdf' })), name: `${title || '文書'}.pdf` };
}

async function output(button, use) {
  button.disabled = true;
  try {
    const pdf = await makePdf();
    if (pdf) use(pdf);
  } catch (error) {
    showWarning(error.message);
  } finally {
    button.disabled = !sheet;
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
}

/** ブラウザーの PDF 表示を使って印刷する。直接開けないブラウザーのために、PDF を開くリンクも出す。 */
function print({ url }) {
  document.querySelector('iframe')?.remove();
  const offerLink = (message) => {
    const link = document.createElement('a');
    link.href = url;
    link.target = '_blank';
    link.textContent = 'PDF を開く';
    $('status').replaceChildren(message, link);
  };
  const manual = 'PDF を開いて印刷してください。 ';
  if (navigator.pdfViewerEnabled === false) return offerLink(manual);
  offerLink('印刷の画面が開かないとき: ');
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

$('add-image').addEventListener('click', () => $('image-file').click());
$('image-file').addEventListener('change', async ({ target }) => {
  await addImages([...target.files]);
  target.value = '';
});
$('bold').addEventListener('click', () => wrapSelection('**', '**'));
$('text').addEventListener('keydown', (event) => {
  if (event.key.toLowerCase() !== 'b' || !(event.ctrlKey || event.metaKey) || event.altKey || event.shiftKey) return;
  event.preventDefault();
  wrapSelection('**', '**');
});
$('color').addEventListener('change', ({ target }) => {
  const color = target.value;
  target.value = '';
  if (color) wrapSelection('[', `]{${color}}`);
});
for (const button of form.querySelectorAll('[data-list]')) button.addEventListener('click', () => toggleList(button.dataset.list));
$('add-table').addEventListener('click', () => insertLines('| 項目 | 内容 | 数 |\n|---|---|--:|\n| 一つ目 |  | 1 |\n| 二つ目 |  | 2 |'));

$('add-break').addEventListener('click', () => insertLines('==='));

const pictures = (transfer) => [...(transfer?.files ?? [])].filter((file) => file.type.startsWith('image/'));
$('text').addEventListener('paste', (event) => {
  const files = pictures(event.clipboardData);
  // 表計算ソフトからの貼り付けには、文字と一緒に画像が付くことがある。
  if (!files.length || event.clipboardData.types.includes('text/plain')) return;
  event.preventDefault();
  addImages(files);
});
for (const type of ['dragover', 'dragleave', 'drop']) {
  $('text').addEventListener(type, (event) => {
    if (!event.dataTransfer?.types.includes('Files')) return;
    event.preventDefault();
    $('text').classList.toggle('dropping', type === 'dragover');
    if (type === 'drop') addImages(pictures(event.dataTransfer));
  });
}

let timer;
function changed(delay) {
  const { paper, cover, contents } = form.elements;
  for (const [name, shown] of [['custom', paper.value === 'custom'], ['cover', cover.checked], ['contents', contents.checked]]) {
    for (const field of form.querySelectorAll(`[data-${name}]`)) field.hidden = !shown;
  }
  keepHistory();
  followText();
  remember();
  clearTimeout(timer);
  timer = setTimeout(refresh, delay);
}

form.addEventListener('submit', (event) => event.preventDefault());
form.addEventListener('input', (event) => {
  past.typed = event.target.name === 'text' && !replacing;
  changed(event.target.name === 'text' ? 150 : 60);
});

const samples = {};
async function choose(name) {
  samples[name] ??= await (await fetch(assets[name])).text();
  // 自分の文章を入れているときは、書式だけを替える。
  const text = form.elements.text.value.trim();
  const replace = !text || Object.values(samples).some((sample) => sample.trim() === text);
  writeForm({ ...PRESETS[name], ...(replace && { text: samples[name] }) });
  $('pages').scrollTop = 0;
  changed(0);
}
for (const button of form.querySelectorAll('[data-preset]')) {
  button.addEventListener('click', () => choose(button.dataset.preset).catch((error) => showWarning(error.message)));
}

$('zoom').addEventListener('change', resizePages);
let resizing;
addEventListener('resize', () => {
  clearTimeout(resizing);
  resizing = setTimeout(resizePages, 100);
});

// edit.js も読み込んでから始める。
addEventListener('DOMContentLoaded', () => start().catch((error) => {
  $('status').textContent = '';
  showWarning(error.message);
}));

async function start() {
  const saved = recall();
  try {
    const names = await imageStore('readonly', (store) => store.getAllKeys());
    const contents = await imageStore('readonly', (store) => store.getAll());
    for (const [index, name] of names.entries()) await keepImage(name, new Blob([contents[index]])).catch(() => {});
    listImages();
  } catch {}
  // 見本のままなら、もう一方のひな形を選んだときに文章も替える。
  await Promise.all(['booklet', 'report'].map(async (name) => { samples[name] = await (await fetch(assets[name])).text(); }));
  if (saved?.text !== undefined) {
    writeForm({ ...PRESETS.booklet, ...saved });
    changed(0);
  } else {
    await choose('booklet');
  }
}

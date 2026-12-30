'use strict';

const $ = (id) => document.getElementById(id);
const form = $('settings');
const assets = JSON.parse($('assets').textContent);
const STORE = 'pine-web-demo';
const CSS_PIXELS_PER_POINT = 96 / 72;

const COMMON = { columns: '1', headings: 'same', lineHeight: '1.75', justify: true, indent: true, proportional: false, hanging: false, pageNumbers: true, width: '148', height: '210' };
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
  for (const slot of needed.filter((slot) => !loadedFonts.has(slot))) {
    fontBytes[slot] ??= await download(assets.fonts[slot], '書体');
    await call('font', { slot, bytes: fontBytes[slot] });
    loadedFonts.add(slot);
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
  const options = engineOptions(readForm());
  try {
    if (!worker) await startEngine();
    await loadFonts(options);
    const result = await call('compose', { options });
    for (const [face, glyph, path] of result.outlines) outlines.set(`${face}/${glyph}`, new Path2D(path));
    sheet = { ...result, vertical: options.vertical };
    showWarning(result.missing.length ? `書体にない文字があります: ${result.missing.slice(0, 20).join(' ')}` : '');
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
  for (const [x, y, width, height] of page.rules) context.fillRect(x, y, width, height);
  const { glyphs } = page;
  for (let i = 0; i < glyphs.length; i += 6) {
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
    page.setAttribute('role', 'img');
    page.append(document.createElement('canvas'));
    view.append(page);
  }
  [...view.children].forEach((page, index) => {
    page.dataset.index = index;
    page.setAttribute('aria-label', `${index + 1} ページ目`);
    page.style.width = `${width}px`;
    page.style.height = `${width * sheet.height / sheet.width}px`;
    watcher.observe(page);
  });
  view.scrollTop = scrollTop;
}

// ---- 出力

async function makePdf() {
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

let timer;
function changed(delay) {
  for (const field of form.querySelectorAll('[data-custom]')) field.hidden = form.elements.paper.value !== 'custom';
  remember();
  clearTimeout(timer);
  timer = setTimeout(refresh, delay);
}

form.addEventListener('submit', (event) => event.preventDefault());
form.addEventListener('input', (event) => changed(event.target.name === 'text' ? 150 : 60));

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

$('zoom').addEventListener('change', showPages);
let resizing;
addEventListener('resize', () => {
  clearTimeout(resizing);
  resizing = setTimeout(showPages, 100);
});

(async () => {
  const saved = recall();
  // 見本のままなら、もう一方のひな形を選んだときに文章も替える。
  await Promise.all(['booklet', 'report'].map(async (name) => { samples[name] = await (await fetch(assets[name])).text(); }));
  if (saved?.text !== undefined) {
    writeForm({ ...PRESETS.booklet, ...saved });
    changed(0);
  } else {
    await choose('booklet');
  }
})().catch((error) => {
  $('status').textContent = '';
  showWarning(error.message);
});

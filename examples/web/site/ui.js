'use strict';
// 画面の枠組み。開く一覧、左右の欄、知らせ、最初の案内を扱う。紙面と原稿は app.js と edit.js が扱う。

const narrow = matchMedia('(max-width: 799px)');
const medium = matchMedia('(max-width: 1099px)');

// ---- 一覧と小窓

for (const pop of document.querySelectorAll('[popover]')) {
  const opener = document.querySelector(`[popovertarget=${pop.id}]`);
  pop.addEventListener('toggle', ({ newState }) => {
    if (newState !== 'open') return;
    const from = opener.getBoundingClientRect();
    const { width, height } = pop.getBoundingClientRect();
    const [wide, high] = [document.documentElement.clientWidth, visualViewport?.height ?? innerHeight];
    const below = from.bottom + 6 + height <= high;
    Object.assign(pop.style, {
      left: `${Math.max(8, Math.min(from.left, wide - width - 8))}px`,
      top: `${below ? from.bottom + 6 : Math.max(8, from.top - 6 - height)}px`,
      maxHeight: `${high - 16}px`,
      overflow: 'auto',
    });
    if (pop.classList.contains('menu') && opener.matches(':focus-visible')) pop.querySelector('button')?.focus();
  });
  if (!pop.classList.contains('menu')) continue;
  pop.addEventListener('click', ({ target }) => { if (target.closest('button')) pop.hidePopover(); });
  pop.addEventListener('keydown', (event) => {
    const step = { ArrowDown: 1, ArrowUp: -1 }[event.key];
    if (!step) return;
    event.preventDefault();
    event.stopPropagation();
    const items = [...pop.querySelectorAll('button')];
    items.at((items.indexOf(document.activeElement) + step) % items.length).focus();
  });
}

for (const button of document.querySelectorAll('[data-close]')) button.addEventListener('click', () => button.closest('dialog').close());

// ---- 道具の帯は、Tab では一つの停止点にし、左右の矢印で移る。

const toolsNow = () => [...$('page-tools').querySelectorAll('button, select, input')].filter((item) => !item.closest('[popover]') && !item.disabled && item.offsetParent);

function oneStop(current) {
  const items = toolsNow();
  current ??= items.find((item) => item.tabIndex === 0) ?? items[0];
  for (const item of items) item.tabIndex = item === current ? 0 : -1;
}
$('page-tools').addEventListener('focusin', ({ target }) => { if (toolsNow().includes(target)) oneStop(target); });
$('page-tools').addEventListener('keydown', (event) => {
  const step = { ArrowRight: 1, ArrowLeft: -1 }[event.key];
  const items = toolsNow();
  // 数を入れる欄では、矢印で桁を移る。
  if (!step || !items.includes(event.target) || event.target.tagName === 'INPUT') return;
  event.preventDefault();
  items.at((items.indexOf(event.target) + step) % items.length).focus();
});

// ---- 左の原稿と、右の体裁

const VIEW = `${STORE}-view`;

const isOpen = (id) => !$(id).hidden;

function toggle(id, open, keep = true) {
  if (isOpen(id) === open) return;
  $(id).hidden = !open;
  $(`${id}-open`).setAttribute('aria-pressed', open);
  // 狭い画面では、左右の欄を一つだけにする。
  if (open && medium.matches) toggle(id === 'panel' ? 'source' : 'panel', false, false);
  // 下から出る欄が、設定している物を隠さないようにする。
  if (open && medium.matches && editing) requestAnimationFrame(() => showSelection(true));
  if (keep && !medium.matches) try { localStorage.setItem(VIEW, JSON.stringify({ panel: isOpen('panel'), source: isOpen('source') })); } catch {}
  showObject(objectShown);
  resizePages();
}

for (const id of ['source', 'panel']) {
  $(`${id}-open`).addEventListener('click', () => {
    toggle(id, !isOpen(id));
    if (id === 'source' && isOpen('source')) $('text').focus();
  });
  $(`${id}-close`).addEventListener('click', () => {
    toggle(id, false);
    if (id === 'source') stopEditing();
    if (!editing) $(`${id}-open`).focus();
  });
}

/** 選んでいる表や図の名前。 */
let objectShown = null;

/** 選んだ物があるとき、右の欄をその設定に替える。 */
function showObject(name) {
  objectShown = name || null;
  $('object').hidden = $('object-back').hidden = !name;
  form.hidden = Boolean(name);
  $('panel-title').textContent = name ?? '体裁';
  $('object-open').hidden = !name || isOpen('panel');
  $('object-open').querySelector('span').textContent = name ? `${name}の設定` : '';
  $('panel-open').hidden = Boolean(name);
}
$('object-open').addEventListener('click', () => toggle('panel', true, false));
$('object-back').addEventListener('click', () => {
  stopEditing();
  $('panel-title').focus();
});

/** 選んだ物の欄に移る。欄が閉じていれば開く。 */
function focusObject(field) {
  toggle('panel', true, false);
  field.focus();
}

function openSection(id) {
  toggle('panel', true, false);
  $(`section-${id}`).open = true;
}

function editTitle() {
  stopEditing();
  openSection('cover');
  const { title } = form.elements;
  title.scrollIntoView({ block: 'center' });
  title.focus();
}
$('doc-title').addEventListener('click', editTitle);

/** 畳んだ見出しの横に、今の値を出す。 */
function showNow() {
  const { elements } = form;
  const chosen = (name) => elements[name].selectedOptions[0]?.textContent ?? '';
  const values = readForm();
  const paper = values.paper === 'custom' ? `${values.width}×${values.height} mm` : chosen('paper');
  const now = {
    paper: `${paper}・${values.direction === 'vertical' ? '縦書き' : '横書き'}`,
    layout: `${values.marginTop} / ${values.marginBottom} / ${values.marginSide} mm・${values.columns} 段`,
    letters: `${chosen('family')} ${values.fontSize} pt`,
    colors: '',
    cover: [values.cover && '表紙', values.contents && '目次'].filter(Boolean).join('、') || 'なし',
    running: [values.pageNumbers && '番号', values.runningHead !== 'none' && '柱', values.facing && '見開き'].filter(Boolean).join('、') || 'なし',
  };
  const palette = `${values.headingColor},${values.textColor},${values.accentColor},${values.filledHeader ? 1 : ''}`;
  now.colors = '自分で決めた色';
  for (const button of form.querySelectorAll('[data-palette]')) {
    const same = button.dataset.palette === palette;
    button.setAttribute('aria-pressed', same);
    if (same) now.colors = button.title;
  }
  for (const output of form.querySelectorAll('[data-now]')) output.textContent = now[output.dataset.now];
  for (const button of form.querySelectorAll('[data-preset]')) {
    const { direction, paper, family } = PRESETS[button.dataset.preset];
    button.setAttribute('aria-pressed', direction === values.direction && paper === values.paper && family === values.family);
  }
  const name = document.createElement('span');
  name.textContent = (sheet?.title ?? '').replace(/\s+/g, ' ').trim() || '無題の文書';
  $('doc-title').replaceChildren(name);
}

for (const button of form.querySelectorAll('[data-palette]')) {
  button.addEventListener('click', () => {
    const [headingColor, textColor, accentColor, filled] = button.dataset.palette.split(',');
    writeForm({ headingColor, textColor, accentColor, filledHeader: Boolean(filled) });
    offerColors();
    changed(0);
  });
}

// ---- 知らせ

let toastTimer;
/** 終わったことを短く知らせる。`action` は、名前と動きの組か、リンク。 */
function toast(message, action) {
  const text = document.createElement('span');
  text.textContent = message;
  let extra = action;
  if (Array.isArray(action)) {
    extra = Object.assign(document.createElement('button'), { type: 'button', textContent: action[0] });
    extra.addEventListener('click', () => {
      $('toast').hidden = true;
      action[1]();
    });
  }
  $('toast').replaceChildren(...[text, extra].filter(Boolean));
  $('toast').hidden = false;
  clearTimeout(toastTimer);
  const hide = () => {
    // 押そうとしている間は消さない。
    if ($('toast').matches(':hover, :focus-within')) toastTimer = setTimeout(hide, 2000);
    else $('toast').hidden = true;
  };
  toastTimer = setTimeout(hide, extra ? 9000 : 4500);
}

// ---- 始め方

function showWelcome() {
  $('welcome').hidden = false;
  resizePages();
}
function closeWelcome() {
  if ($('welcome').hidden) return;
  $('welcome').hidden = true;
  resizePages();
}
$('welcome-close').addEventListener('click', closeWelcome);

/** 案内から見本を開く間は、案内を残す。 */
let openingSample = false;
for (const button of document.querySelectorAll('[data-sample]')) {
  button.addEventListener('click', async () => {
    try {
      openingSample = true;
      await openSample(button.dataset.sample);
      if (button.id !== 'welcome-sample') closeWelcome();
      else {
        const other = button.dataset.sample === 'report' ? 'booklet' : 'report';
        button.textContent = other === 'report' ? '報告書の見本を見る' : '縦書きの見本を見る';
        button.dataset.sample = other;
      }
      toast('見本を開きました。', undoLast());
    } catch (error) {
      showWarning(error.message);
    } finally {
      openingSample = false;
    }
  });
}
$('new-blank').addEventListener('click', () => {
  closeWelcome();
  openDocument('', form.elements.direction.value === 'vertical' ? 'booklet' : 'report');
  startEditing();
  select(0);
  toast('白紙にしました。', undoLast());
});
function openPaste() {
  $('paste-text').value = '';
  $('paste-use').disabled = true;
  $('paste').querySelector(`[value=${form.elements.direction.value === 'vertical' ? 'booklet' : 'report'}]`).checked = true;
  $('paste').showModal();
  $('paste-text').focus();
}
for (const id of ['new-paste', 'welcome-paste']) $(id).addEventListener('click', openPaste);
$('paste-text').addEventListener('input', ({ target }) => { $('paste-use').disabled = !target.value.trim(); });
$('paste-close').addEventListener('click', () => $('paste').close());
/** 記法のない文章で、見出しらしい短い行を見出しに、「・」などで始まる行を箇条書きにする。文章と、変えた数を返す。 */
function dressUp(text) {
  const count = { headings: 0, items: 0, tables: 0 };
  if (/^(#|[-*] |\||>|!\[|\[|---|===)/m.test(text) || /《|\]\(|\*\*/.test(text)) return { text, count };
  const lines = text.split('\n').map((line) => line.trim());
  const MARK = /^[・●○■□◆◇]/;
  const filled = lines.map((line, i) => [line, i]).filter(([line]) => line);
  // 「■議題」のような印は、同じ印の行が続くときだけ箇条書きとし、ほかは見出しの印とみなす。
  const heads = new Set();
  for (const [order, [line, i]] of filled.entries()) {
    const [before, next] = [filled[order - 1]?.[0], filled[order + 1]?.[0]];
    if (/^【[^】]+】$/.test(line) ? next : /^[●○■□◆◇]/.test(line) && line.length <= 30 && !/[。．]$/.test(line) && next && next[0] !== line[0] && before?.[0] !== line[0]) heads.add(i);
  }
  const isItem = (line) => MARK.test(line);
  const isSmallNumber = (line) => /^(\d+\.\d+[.\s　]|[（(]\d+[)）]|[①-⑳])/.test(line);
  const isNumbered = (line) => /^(\d+[.．、)）](?!\d)|第.{1,4}[章節])/.test(line) || isSmallNumber(line);
  const isDate = (line) => /^(\d{4}年|(令和|平成)(\d+|元)年)?\s*\d{1,2}月(\s*\d{1,2}日)?(\s*[（(].{1,3}[)）])?$|^\d{2,4}[/.-]\d{1,2}([/.-]\d{1,2})?$/.test(line);
  const isSentence = (line) => /[。．！？!?」』]$/.test(line) || line.length > 28;
  // 日付、宛名、手紙の決まった言葉は、見出しにしない。
  const isShort = (line, limit = 28) => line && line.length <= limit && !/[。．.、，,：:！!？?」』]$/.test(line) && !isDate(line) && !isItem(line) && !/^(拝啓|前略|敬具|草々|以上|記)$|(様|殿|御中|各位|さん)$/.test(line);
  // 短い行だけの文章は、詩や名簿かもしれないので、題名のほかは変えない。
  const quiet = !heads.size && !lines.some((line) => isItem(line) || isNumbered(line) || /[。．]$/.test(line));
  const marks = new Map();
  tabled(text, marks, count);
  for (const [order, [line, i]] of filled.entries()) {
    const next = filled[order + 1]?.[0];
    if (marks.has(i)) continue;
    if (heads.has(i)) {
      count.headings++;
      marks.set(i, `${order ? '##' : '#'} ${line.replace(/^【(.+)】$/, '$1').replace(MARK, '').trim()}`);
      continue;
    }
    if (isItem(line)) {
      count.items++;
      marks.set(i, `- ${line.slice(1).trim()}`);
    }
    if (!next || !isShort(line, order ? 28 : 40)) continue;
    const before = filled[order - 1]?.[0];
    let level = null;
    // 詩や名簿でも、次が空いている最初の行は題名とみなす。
    if (quiet && (order || lines[i + 1])) continue;
    if (!order) level = isNumbered(line) ? 2 : 1;
    // 番号の行が続くときは、箇条書きとみなす。
    else if (isNumbered(line)) level = (isNumbered(next) && !(isSmallNumber(next) && !isSmallNumber(line))) || (isNumbered(before) && !(isSmallNumber(line) && !isSmallNumber(before))) ? null : isSmallNumber(line) ? 3 : 2;
    else if ((isSentence(next) || isItem(next) || isSmallNumber(next)) && (!lines[i - 1] || isSentence(before)) && !(lines[i + 1] === '' && lines[i - 1] !== '')) level = 2;
    if (!level) continue;
    count.headings++;
    marks.set(i, `${'#'.repeat(level)} ${line}`);
  }
  return { text: text.split('\n').map((raw, i) => marks.get(i) ?? raw).join('\n'), count };
}

/** 表計算ソフトから写した、タブで区切られた行が続くところを表にする。 */
function tabled(text, marks, count) {
  const rows = text.split('\n').map((line) => (line.includes('\t') ? line.split('\t').map((cell) => cell.trim().replaceAll('|', '\\|')) : null));
  for (let from = 0; from < rows.length; from++) {
    let to = from;
    while (rows[to] && rows[to].length === rows[from].length) to++;
    if (to - from < 2) continue;
    const write = (cells) => `| ${cells.join(' | ')} |`;
    const line = rows[from].map((_, c) => (rows.slice(from + 1, to).every((row) => !row[c] || isNumber(row[c])) ? '--:' : '---'));
    for (let i = from; i < to; i++) marks.set(i, write(rows[i]));
    marks.set(from, `${write(rows[from])}\n|${line.join('|')}|`);
    count.tables++;
    from = to - 1;
  }
}

$('paste-use').addEventListener('click', () => {
  $('paste').close();
  closeWelcome();
  const text = $('paste-text').value.replace(/\r\n?/g, '\n');
  openDocument(text, $('paste').querySelector('[name=paste-preset]:checked').value);
  const { text: dressed, count } = dressUp(text);
  if (dressed !== text) {
    // 貼ったままの文章にも戻せるよう、別の変更として扱う。
    $('text').value = dressed;
    changed(0);
    const done = [count.headings && `見出しを${count.headings}か所に付け`, count.items && '箇条書きを整え', count.tables && `表を${count.tables}個作り`].filter(Boolean).join('、');
    return toast(`${done}ました。`, ['貼ったままに戻す', undoLast()[1]]);
  }
  toast('紙面にしました。文字を押すと、その場で直せます。', undoLast());
});
$('notation-open').addEventListener('click', () => $('notation').showModal());
$('about-open').addEventListener('click', () => $('about').showModal());

// ---- 表示の大きさ

$('zoom-in').addEventListener('click', () => zoomBy(1));
$('zoom-out').addEventListener('click', () => zoomBy(-1));

/** 小さくて読めない文字を指で押したら、読める大きさまで寄る。 */
let zoomBefore = null;
function readable() {
  const shown = Number(form.elements.fontSize.value) * $('pages').firstElementChild.clientWidth / sheet.width;
  if (shown >= 12) return;
  zoomBefore ??= $('zoom').value;
  setZoom(Math.round(15 / form.elements.fontSize.value / CSS_PIXELS_PER_POINT * 100));
  showSelection('center');
}
/** マウスで小さな文字を直し始めたとき、一度だけ拡大を勧める。 */
const LARGER = `${STORE}-larger`;
function offerLarger() {
  const shown = Number(form.elements.fontSize.value) * $('pages').firstElementChild.clientWidth / sheet.width;
  if (shown >= 11 || !$('toast').hidden) return;
  try {
    if (localStorage.getItem(LARGER)) return;
    localStorage.setItem(LARGER, '1');
  } catch { return; }
  toast('文字が小さいときは、拡大して直せます。', ['拡大する', readable]);
}
$('page-done').addEventListener('click', () => {
  stopEditing();
  if (narrow.matches) toggle('panel', false);
  document.activeElement?.blur();
  if (zoomBefore) setZoom(zoomBefore);
  zoomBefore = null;
});

document.querySelector('.skip').addEventListener('click', (event) => {
  event.preventDefault();
  $('pages').focus();
});

// キーボードが出たら、道具がその上に残るように、画面の高さを合わせる。
visualViewport?.addEventListener('resize', () => {
  const covered = visualViewport.scale === 1 && innerHeight - visualViewport.height > 120;
  document.body.style.setProperty('--view', covered ? `${visualViewport.height}px` : '100dvh');
  if (covered) scrollTo(0, 0);
});

// 初めは、広い画面では体裁を出しておく。
{
  let view = {};
  try { view = JSON.parse(localStorage.getItem(VIEW)) ?? {}; } catch {}
  toggle('panel', !medium.matches && view.panel !== false, false);
  toggle('source', !medium.matches && view.source === true, false);
  $('zoom').value = narrow.matches ? 'width' : 'page';
}
narrow.addEventListener('change', () => { if (narrow.matches) toggle('panel', false, false); });

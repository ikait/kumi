'use strict';
// 紙面の上での編集。原稿は app.js の「文章」の欄だけが持ち、ここでは紙面での操作を原稿の変更に直す。

// ---- 原稿の読み取り。記法の決まりは engine/src/markup.rs と同じにする。

const KANJI = /[々〆〇ヶ㐀-鿿豈-﫿\u{20000}-\u{323af}]/u;
const COLOR = /^\s*(赤|青|緑|橙|紫|茶|灰|red|blue|green|orange|purple|brown|gray|#[0-9a-f]{6})\s*$/i;

function wrappedPart(text) {
  const enclosed = (open, close) => {
    if (!text.startsWith(open)) return null;
    const end = text.indexOf(close, open.length);
    return end > open.length ? { open: open.length, inner: text.slice(open.length, end), length: end + close.length } : null;
  };
  const bold = enclosed('**', '**');
  if (bold) return { ...bold, style: { bold: true } };
  const dots = enclosed('《《', '》》');
  if (dots) return { ...dots, style: { dots: true } };
  const color = enclosed('[', ']{');
  const end = color ? text.indexOf('}', color.length) : -1;
  if (end < 0) return null;
  const name = text.slice(color.length, end);
  return COLOR.test(name) || swatches.some((swatch) => swatch.name === name.trim()) ? { ...color, length: end + 1, style: { color: name.trim() } } : null;
}

/** 段落の中の文章を、書式の付いた文字の並びにする。`base` は原稿の中の始まり。 */
function readInline(text, base = 0, style = {}) {
  const chars = [];
  const plain = (from, to, extra) => {
    for (let at = from; at < to;) {
      const c = String.fromCodePoint(text.codePointAt(at));
      chars.push({ c, start: base + at, end: base + at + c.length, ...style, ...extra });
      at += c.length;
    }
  };
  let [from, at] = [0, 0];
  for (;;) {
    const next = text.slice(at).search(/[《*[]/);
    if (next < 0) break;
    at += next;
    const part = wrappedPart(text.slice(at));
    if (part) {
      plain(from, at);
      chars.push(...readInline(part.inner, base + at + part.open, { ...style, ...part.style }));
      from = at += part.length;
      continue;
    }
    const close = text[at] === '《' ? text.indexOf('》', at + 1) : -1;
    if (close > at + 1) {
      const before = text.slice(from, at);
      const bar = Math.max(before.lastIndexOf('｜'), before.lastIndexOf('|'));
      let start = at;
      if (bar >= 0) start = from + bar + 1;
      else while (start > from) {
        const c = [...text.slice(from, start)].pop();
        if (!KANJI.test(c)) break;
        start -= c.length;
      }
      if (start < at) {
        plain(from, bar >= 0 ? start - 1 : start);
        plain(start, at, { ruby: { reading: text.slice(at + 1, close), explicit: bar >= 0 } });
        from = at = close + 1;
        continue;
      }
    }
    at++;
  }
  plain(from, text.length);
  return chars;
}

/** 書式の付いた文字の並びを記法に直す。`at(i)` は、i 番目の文字の前にカーソルを置く位置。 */
function writeInline(chars, cell = false) {
  let text = '';
  let before = '';
  let start = 0;
  const ends = [];
  const groups = (list, key, write) => {
    for (let i = 0; i < list.length;) {
      let end = i + 1;
      while (end < list.length && list[end][key] === list[i][key]) end++;
      write(list.slice(i, end), list[i][key]);
      i = end;
    }
  };
  const letters = (list) => groups(list, 'ruby', (part, ruby) => {
    if (!ends.length) start = text.length;
    // 前の漢字や仮名の途中から読みが始まるときは、始まりを示す記号が要る。
    if (ruby && (ruby.explicit || KANJI.test(before) || !part.every(({ c }) => KANJI.test(c)))) text += '｜';
    for (const { c } of part) {
      text += cell && c === '|' ? '\\|' : c;
      ends.push(text.length);
      before = c;
    }
    if (ruby) {
      text += `《${ruby.reading}》`;
      ends[ends.length - 1] = text.length;
    }
  });
  const wrap = (open, close, write) => (list, on) => {
    if (on) text += open;
    write(list);
    if (on) text += close(on);
  };
  const dots = (list) => groups(list, 'dots', wrap('《《', () => '》》', letters));
  const bold = (list) => groups(list, 'bold', wrap('**', () => '**', dots));
  groups(chars, 'color', wrap('[', (color) => `]{${color}}`, bold));
  return { text, at: (index) => (index ? ends[index - 1] : start) };
}

const HEADING = /^(#{1,3})[ 　]/;
const ITEM = /^([ \t　]*)(?:([-*+])|(\d{1,3})([.)])) /;
const IMAGE = /!\[(.*?)\]\((.*?)\)(?:\{width=\s*([\d.]+)\s*%\})?/g;

const CHART = /^\s*(?:\[\s*(棒グラフ|横棒グラフ|積み上げ棒グラフ|折れ線グラフ|円グラフ)\s*\]|［\s*(棒グラフ|横棒グラフ|積み上げ棒グラフ|折れ線グラフ|円グラフ)\s*］)[ \t　]*/;
const CHART_WIDTH = /\{width=\s*([\d.]+)\s*%\}\s*$/;

const isTableRow = (raw) => {
  const row = raw.trim();
  return row.length > 2 && row.startsWith('|') && row.endsWith('|') && !row.endsWith('\\|');
};

/** `from` から始まる行が、表の二行目にある。そろえ方を示せるのは、この行に限る。 */
function isSecondRow(text, from) {
  const previous = (end) => (end < 0 ? '' : text.slice(end ? text.lastIndexOf('\n', end - 1) + 1 : 0, end));
  const first = previous(from - 1);
  return isTableRow(first) && !isTableRow(previous(from - 2 - first.length));
}

const rawAt = (text, at) => {
  const from = (at ? text.lastIndexOf('\n', at - 1) : -1) + 1;
  const next = text.indexOf('\n', at);
  const to = next < 0 ? text.length : next;
  return { from, to, raw: text.slice(from, to) };
};

/** `at` のある行が、グラフの指定か、その数値の表に含まれるとき、グラフの範囲を返す。 */
function chartAt(text, at) {
  let line = rawAt(text, at);
  const up = () => { line = line.from ? rawAt(text, line.from - 1) : null; };
  if (!CHART.test(line.raw)) {
    if (!isTableRow(line.raw)) return null;
    while (line && isTableRow(line.raw)) up();
    while (line && !line.raw.trim()) up();
    if (!line || !CHART.test(line.raw)) return null;
  }
  const head = line;
  const rows = [];
  // 指定と表の間の空の行は、ほかの空の行と同じように無視する。
  while (line.to < text.length) {
    line = rawAt(text, line.to + 1);
    if (isTableRow(line.raw)) rows.push(line);
    else if (rows.length || line.raw.trim()) break;
  }
  return rows.length ? { from: head.from, to: rows.at(-1).to, head, rows } : null;
}

/** `at` を含む行の、種類と、編集できる部分を求める。 */
function lineAt(text, at) {
  const from = (at ? text.lastIndexOf('\n', at - 1) : -1) + 1;
  const next = text.indexOf('\n', at);
  const to = next < 0 ? text.length : next;
  const raw = text.slice(from, to);
  const line = { from, to, raw, kind: 'text', prefix: '', blocks: [] };
  const block = (start, end, more = {}) => line.blocks.push({ from: from + start, to: from + end, line, ...more });
  const trimmed = raw.trim();
  const heading = raw.match(HEADING);
  const item = raw.match(ITEM);
  if (trimmed === '---' || /^={3,}$/.test(trimmed) || trimmed === '［＃改ページ］') {
    line.kind = 'mark';
  } else if (heading) {
    Object.assign(line, { kind: `h${heading[1].length}`, prefix: heading[0] });
    block(heading[0].length, raw.length);
  } else if (item) {
    Object.assign(line, { kind: item[2] ? 'bullet' : 'number', prefix: item[0] });
    block(item[0].length, raw.length);
  } else if (CHART.test(raw) && chartAt(text, from)) {
    line.kind = 'chart';
    const start = raw.match(CHART)[0].length;
    const end = raw.replace(CHART_WIDTH, '').trimEnd().length;
    block(start, Math.max(start, end));
  } else if (isTableRow(raw) && chartAt(text, from)) {
    // グラフの数値は紙面にそのまま出ないので、紙面の上では編集しない。
    line.kind = 'data';
  } else if (isTableRow(raw)) {
    line.kind = /^\|(\s*:*-+:*\s*\|)+$/.test(trimmed) && isSecondRow(text, from) ? 'rule' : 'table';
    // 列のそろえ方を示す行は、紙面に出ない。
    if (line.kind === 'rule') return line;
    let start = raw.indexOf('|') + 1;
    const last = raw.trimEnd().length;
    for (let i = start; i < last; i++) {
      if (raw[i] !== '|' || raw[i - 1] === '\\') continue;
      const cell = raw.slice(start, i);
      const content = cell.trim();
      const begin = content ? start + cell.indexOf(content) : start + (cell.startsWith(' ') ? 1 : 0);
      block(begin, begin + content.length, { column: line.blocks.length });
      start = i + 1;
    }
  } else if (trimmed && !trimmed.replace(IMAGE, '').trim()) {
    line.kind = 'image';
    for (const found of raw.matchAll(IMAGE)) block(found.index + 2, found.index + 2 + found[1].length, { image: [from + found.index, from + found.index + found[0].length] });
  } else {
    // 段落の先頭の空白は紙面に出ないので、編集する部分に含めない。
    block(raw.match(/^[ \t　]*/)[0].length, raw.length);
  }
  return line;
}

const isPlain = ({ line }) => !['table', 'rule', 'image', 'chart'].includes(line.kind);

function blockAt(text, at) {
  const { blocks } = lineAt(text, at);
  return blocks.find(({ to }) => at <= to) ?? blocks.at(-1);
}

function charsOf(text, block) {
  const raw = text.slice(block.from, block.to);
  if (block.line.kind !== 'table') return readInline(raw, block.from);
  // `\|` を区切りと読み違えないよう、同じ長さの別の文字に置き換えて読む。
  return readInline(raw.replaceAll('\\|', '\u0001\u0002'), block.from)
    .filter(({ c }) => c !== '\u0002')
    .map((char) => (char.c === '\u0001' ? { ...char, c: '|', end: char.end + 1 } : char));
}

const LETTERS = new Intl.Segmenter('ja', { granularity: 'grapheme' });

/** `index` に最も近い、`direction` の側の文字の境目。絵文字や濁点のように、組み合わせて一つに見える文字は分けない。 */
function edgeFrom(chars, index, direction) {
  let [before, at] = [0, 0];
  for (const { segment } of LETTERS.segment(chars.map(({ c }) => c).join(''))) {
    if (at >= index) break;
    before = at;
    at += [...segment].length;
  }
  return at === index || direction > 0 ? at : before;
}

/** カーソルより前にある文字の数。 */
const indexIn = (chars, at) => chars.filter(({ start, end }) => end <= at || (start < at && at < end)).length;

/** `index` 番目の文字の前にカーソルを置くときの、原稿の中の位置。 */
function placeIn(text, block, chars, index) {
  if (!chars.length) return block.from;
  if (index <= 0) return chars[0].start - (chars[0].ruby?.explicit ? 1 : 0);
  const { end, ruby } = chars[Math.min(index, chars.length) - 1];
  // ルビの後では、読みの外に置く。
  return ruby && chars[index]?.ruby !== ruby ? end + ruby.reading.length + 2 : end;
}

// ---- 紙面の文字の場所

/** 原稿に出る順に並べた文字と、紙面の行。 */
let spots = [];
let rows = [];
/** `spots` と画像の場所が指している原稿。 */
let located = '';

/** 組み直すまでの間も場所を引けるよう、変わったところより後ろの位置をずらす。 */
function followText() {
  const text = $('text').value;
  if (!sheet || text === located) return;
  const { from, to, grown } = difference(located, text);
  const starts = (at) => (at >= to ? at + grown : Math.min(at, from));
  const ends = (at) => (at <= from ? at : at >= to ? at + grown : from);
  for (const spot of rows.flatMap(({ spots }) => spots)) [spot.start, spot.end] = [starts(spot.start), ends(spot.end)];
  for (const { frames } of sheet.pages) for (const frame of frames) [frame[0], frame[1]] = [starts(frame[0]), ends(frame[1])];
  located = text;
}

/** 二つの文章の違う範囲。`from` と `to` は前の文章での位置で、`grown` は長さの変化。 */
function difference(before, after) {
  const shorter = Math.min(before.length, after.length);
  let from = 0;
  while (from < shorter && before[from] === after[from]) from++;
  let same = 0;
  while (same < shorter - from && before.at(-1 - same) === after.at(-1 - same)) same++;
  return { from, to: before.length - same, grown: after.length - before.length };
}

function readSpots() {
  spots = [];
  rows = [];
  located = sheet.text;
  sheet.pages.forEach((page, index) => {
    const list = [];
    for (let i = 0; i < page.spots.length; i += 6) {
      const [start, end, x, y, width, height] = page.spots.slice(i, i + 6);
      const [along, length, across, size] = sheet.vertical ? [y, height, x + width / 2, width] : [x, width, y + height / 2, height];
      list.push({ start, end, page: index, along, length, across, size });
    }
    list.sort((a, b) => a.start - b.start);
    // 次のページで繰り返す表の見出しは、押せるように行には加え、カーソルの場所を引く並びには入れない。
    const shown = spots.at(-1)?.start ?? -1;
    for (const spot of list) {
      const row = rows.at(-1);
      const last = row?.spots.at(-1);
      if (last && last.page === index && Math.abs(last.across - spot.across) < spot.size * 0.6 && spot.along > last.along - 1 && row.repeated === spot.start <= shown && !apart(last.end, spot.start, located)) row.spots.push(spot);
      else rows.push({ page: index, across: spot.across, size: spot.size, repeated: spot.start <= shown, spots: [spot] });
      spot.row = rows.length - 1;
    }
    for (const spot of list) if (spot.start > shown) spots.push(spot);
  });
  followText();
}

/** 間に段落かセルの境目がある。 */
function apart(from, to, text = $('text').value) {
  const between = text.slice(from, to);
  if (between.includes('\n') || between.includes('](')) return true;
  // 表の外の「|」は、ルビの始まりを示す記号か、ただの文字。
  return /(^|[^\\])\|/.test(between) && isTableRow(lineAt(text, from).raw);
}

/** `at` 以降で最初の文字の番号。 */
function spotAfter(at) {
  let [low, high] = [0, spots.length];
  while (low < high) {
    const middle = (low + high) >> 1;
    if (spots[middle].start < at) low = middle + 1; else high = middle;
  }
  return low;
}

// ---- カーソルと選択

const typing = $('typing');
/** 紙面の上で編集している。 */
let editing = false;
/** 行の折り返しにカーソルがあるとき、次の行の始まりに出す。 */
let leansNext = false;
/** 行を移るときに保つ、行の向きの位置。 */
let goal = null;
/** 選んだ画像の、原稿の中の始まり。 */
let picked = null;
/** 次に組み直したら、カーソルのあるところを見せる。 */
let revealing = false;
/** 日本語入力を始めたときの段落と、確定していない文字の範囲。 */
let composing = null;

const selection = () => {
  const { selectionStart, selectionEnd, selectionDirection } = $('text');
  return { start: selectionStart, end: selectionEnd, focus: selectionDirection === 'backward' ? selectionStart : selectionEnd, anchor: selectionDirection === 'backward' ? selectionEnd : selectionStart };
};

function select(anchor, focus = anchor, options = {}) {
  leansNext = Boolean(options.leansNext);
  if (!options.keepGoal) goal = null;
  // カーソルを動かしたら、次に打つ文字は別に取り消す。
  if (!options.editing) past.kind = null;
  picked = null;
  $('text').setSelectionRange(Math.min(anchor, focus), Math.max(anchor, focus), focus < anchor ? 'backward' : 'forward');
  // 書きかけの空の行は、カーソルが離れたら閉じる。
  if (sheet?.held !== undefined && !holdsLine(sheet.held)) changed(0);
  showSelection(true);
}

const holdsLine = (held) => editing && lineAt($('text').value, $('text').selectionEnd).from === held;

/** カーソルを紙面のどこに描くか。 */
function caretSpot(at) {
  const next = spotAfter(at);
  const after = spots[next];
  const before = spots[next - 1];
  const joins = (spot, from, to) => spot && !apart(from, to);
  const follows = joins(before, before?.end, at);
  const leads = joins(after, at, after?.start);
  if (leads && (!follows || leansNext)) return { spot: after, along: after.along };
  if (follows) return { spot: before, along: before.start === before.end ? before.along : before.along + before.length };
  return null;
}

const place = (element, [left, top, width, height]) => Object.assign(element.style, {
  left: `${left / sheet.width * 100}%`, top: `${top / sheet.height * 100}%`, width: `${width / sheet.width * 100}%`, height: `${height / sheet.height * 100}%`,
});
const box = ({ across, size }, along, length, grow = 1) => (sheet.vertical
  ? [across - size * grow / 2, along, size * grow, length]
  : [along, across - size * grow / 2, length, size * grow]);

function overlay(page, kind, rect) {
  const element = document.createElement('div');
  element.className = `overlay ${kind}`;
  place(element, rect);
  $('pages').children[page]?.append(element);
  return element;
}

function showSelection(reveal = false) {
  for (const element of $('pages').querySelectorAll('.overlay')) element.remove();
  const active = editing && sheet;
  $('page-tools').classList.toggle('active', Boolean(active));
  showTools();
  if (!active) return;
  if (picked) return showPicked();
  const { start, end, focus } = selection();
  const mark = (from, to, kind) => {
    for (let i = spotAfter(from); i < spots.length && spots[i].start < to;) {
      const first = spots[i];
      let last = first;
      while (++i < spots.length && spots[i].row === first.row && spots[i].start < to) last = spots[i];
      const length = Math.max(last.along + last.length - first.along, 1);
      overlay(first.page, kind, box(first, first.along, length, 1.3));
    }
  };
  if (start !== end) mark(start, end, 'selected');
  if (composing) mark(...composing.range, 'composing');
  const found = caretSpot(focus);
  if (!found) return;
  const caret = overlay(found.spot.page, `caret${start === end ? '' : ' quiet'}`, box(found.spot, found.along, 0, 1.2));
  if (reveal) caret.scrollIntoView({ block: 'nearest', inline: 'nearest' });
  // 変換の候補がカーソルの近くに出るよう、入力を受け取る欄を重ねる。
  const { left, top } = caret.getBoundingClientRect();
  Object.assign(typing.style, { left: `${left}px`, top: `${top}px`, writingMode: sheet.vertical ? 'vertical-rl' : 'horizontal-tb' });
}

/** 紙面の位置（pt）に最も近い文字の前後に、カーソルを置く位置を求める。 */
function hit(page, x, y) {
  const [along, across] = sheet.vertical ? [y, x] : [x, y];
  let best = null;
  for (const row of rows) {
    if (row.page !== page) continue;
    const last = row.spots.at(-1);
    // 短い行の後を押したときに、隣の段の行を選ばないようにする。
    const gap = Math.max((row.spots[0].along - along) * 10, along - last.along - last.length, 0);
    const distance = Math.max(Math.abs(across - row.across) - row.size * 0.8, 0) * 20 + gap;
    if (!best || distance < best.distance) best = { row, distance };
  }
  return best && positionIn(best.row, along);
}

function positionIn(row, along) {
  const text = $('text').value;
  let index = row.spots.findIndex((spot) => along < spot.along + spot.length / 2);
  if (index < 0) index = row.spots.length;
  const spot = row.spots[Math.max(index - 1, 0)];
  const block = blockAt(text, spot.start);
  if (!block) return { at: spot.start };
  const chars = charsOf(text, block);
  if (!chars.length) return { at: block.from };
  const count = edgeFrom(chars, indexIn(chars, index ? spot.end : spot.start), 1);
  return { at: placeIn(text, block, chars, count), leansNext: index === 0 };
}

// ---- 原稿の変更

/** 原稿の一部を入れ替え、カーソルを置く。 */
function applyEdit(from, to, added, start, end = start) {
  $('text').setRangeText(added, from, to);
  followText();
  select(start, end, { editing: true });
  revealing = true;
  changed(0);
}

/** 段落かセルの文字を入れ替え、`index` 番目の文字の前にカーソルを置く。 */
function rewrite(block, chars, index) {
  const written = writeInline(chars, block.line.kind === 'table');
  applyEdit(block.from, block.to, written.text, block.from + written.at(index));
  return written;
}

/** 選んだ範囲を消す。 */
function erase() {
  const text = $('text').value;
  const { start, end } = selection();
  if (start === 0 && end === text.length) return applyEdit(0, end, '', 0);
  const [first, last] = [blockAt(text, start), blockAt(text, end)];
  if (!first || !last) return applyEdit(start, end, '', start);
  const [head, tail] = [charsOf(text, first), charsOf(text, last)];
  const [from, to] = [indexIn(head, start), indexIn(tail, end)];
  if (first.from === last.from) return rewrite(first, [...head.slice(0, from), ...head.slice(to)], from);
  if (isPlain(first) && isPlain(last)) return rewrite({ ...first, to: last.to }, [...head.slice(0, from), ...tail.slice(to)], from);
  // 表や画像にまたがるときは、一部だけを選んだ表の枠を残して、中の文字を消す。
  const covered = ({ blocks }) => blocks.every((block) => block.from >= start && block.to <= end);
  const keeps = (line) => {
    if (line.kind === 'data') return [first, last].some((block) => block.line.from === chartAt(text, line.from).from);
    if (!['table', 'rule'].includes(line.kind)) return line.from === first.line.from || line.from === last.line.from;
    const table = tableLines(text, line);
    const inside = [first, last].every((block) => table.some(({ from }) => from === block.line.from));
    return inside || !table.filter(({ kind }) => kind === 'table').every(covered);
  };
  const rest = lineRange(text, first.line, last.line).filter(keeps).map((line) => {
    if (line.kind === 'rule') return line.raw;
    let [out, at] = ['', line.from];
    for (const block of line.blocks) {
      const chars = charsOf(text, block);
      const left = chars.filter(({ start: from, end: to }) => to <= start || from >= end);
      out += text.slice(at, block.from) + (left.length === chars.length ? text.slice(block.from, block.to) : writeInline(left, line.kind === 'table').text);
      at = block.to;
    }
    return out + text.slice(at, line.to);
  }).join('\n');
  const caret = Math.min(first.from + writeInline(head.slice(0, from), first.line.kind === 'table').text.length, first.line.from + rest.length);
  applyEdit(first.line.from, last.line.to, rest, caret);
}

function lineRange(text, first, last) {
  const lines = [];
  for (let at = first.from; at <= last.from;) {
    const line = lineAt(text, at);
    lines.push(line);
    at = line.to + 1;
  }
  return lines;
}

const STYLES = ['bold', 'color', 'dots'];
/** 次に打つ文字の書式。文字を選ばずに「太字」を押したときに決まる。 */
let pending = null;

/** `at` で打つ文字に、前の文字の書式を付ける。書式の終わりの記号を過ぎていれば付けない。 */
function styleAt(text, at, chars, index) {
  const [before, after] = [chars[index - 1], chars[index]];
  const outside = before && /\*\*|\}|》》/.test(text.slice(before.end, at));
  const near = outside ? {} : before ?? after ?? {};
  const style = Object.fromEntries(STYLES.map((name) => [name, near[name]]));
  // 一つのルビの中では書式を分けられない。
  if (before?.ruby && before.ruby === after?.ruby) return { ...style, ruby: before.ruby };
  return { ...style, ...pending };
}

/** 選んだ文字を、これから入れる文字で置き換える。消すところと入れるところは、一回で取り消す。 */
function eraseToReplace() {
  const { start, end } = selection();
  if (start === end) return;
  erase();
  past.replacing = true;
}

/** 段落を `index` 番目の文字の前で分け、書式の記号を両側で閉じる。 */
function splitAt(chars, index) {
  // ルビの親文字の途中で分けるときは、読みが二重にならないよう、前だけに残す。
  const split = chars[index - 1]?.ruby;
  const after = chars.slice(index).map((char) => (split && char.ruby === split ? { ...char, ruby: undefined } : char));
  return [chars.slice(0, index), after].map((part) => writeInline(part));
}

function insert(string) {
  if (picked) return;
  eraseToReplace();
  const text = $('text').value;
  const at = $('text').selectionStart;
  const block = blockAt(text, at);
  if (!block) return applyEdit(at, at, string, at + string.length);
  if (!isPlain(block)) string = string.replace(/\n+$/, '').replace(/\s*\n\s*/g, ' ');
  past.typed = true;
  if (isPlain(block) && /^[*《》[|｜]$/.test(string)) return applyEdit(at, at, string, at + 1);
  const chars = charsOf(text, block);
  const index = indexIn(chars, at);
  if (isPlain(block) && /[\n*《》[|｜]/.test(string)) {
    // 貼り付けた記法と段落も生かす。前後の書式とは混ざらないようにする。
    const [head, tail] = splitAt(chars, index);
    const alone = (at) => string.includes('\n') && lineAt(string, at).kind !== 'text';
    const before = head.text + (head.text && alone(0) ? '\n' : '') + string;
    const after = (tail.text && alone(string.length) ? '\n' : '') + tail.text;
    return applyEdit(block.from, block.to, before + after, block.from + before.length);
  }
  const style = styleAt(text, at, chars, index);
  const added = [...string].map((c) => ({ c, ...style }));
  pending = null;
  rewrite(block, [...chars.slice(0, index), ...added, ...chars.slice(index)], index + added.length);
}

function breakLine() {
  // 表の中では、選んだ文字を残して下のセルに移る。
  if (tableAt()) return moveCell(1, 'row');
  const current = lineAt($('text').value, $('text').selectionEnd);
  if (current.kind === 'image') return applyEdit(current.to, current.to, '\n', current.to + 1);
  if (current.kind === 'chart') {
    const { to } = chartAt($('text').value, current.from);
    return applyEdit(to, to, '\n', to + 1);
  }
  eraseToReplace();
  const text = $('text').value;
  const at = $('text').selectionStart;
  const block = blockAt(text, at);
  if (!block) return applyEdit(at, at, '\n', at + 1);
  const { line } = block;
  if (!isPlain(block)) return;
  const chars = charsOf(text, block);
  const index = indexIn(chars, at);
  const list = line.kind === 'bullet' || line.kind === 'number';
  // 空の項目で改行したら、箇条書きを終える。
  if (list && !chars.length) return applyEdit(line.from, line.to, '', line.from);
  if (!index && chars.length) {
    // 段落の先頭では、前に空の行を作る。
    const added = `${list ? line.prefix : ''}\n`;
    return applyEdit(line.from, line.from, added, at + added.length);
  }
  const prefix = !list ? text.slice(line.from, block.from - line.prefix.length) : line.prefix.replace(/\d+/, (number) => Number(number) + 1);
  const [head, tail] = splitAt(chars, index);
  const next = block.from + head.text.length + 1 + prefix.length;
  applyEdit(block.from, block.to, `${head.text}\n${prefix}${tail.text}`, next + tail.at(0));
}

/** 前か後ろの一文字を消す。段落の端では、隣の段落とつなげる。 */
function remove(direction) {
  if (picked) return removePicked();
  const { start, end } = selection();
  if (start !== end) return erase();
  const text = $('text').value;
  const block = blockAt(text, start);
  if (!block) return;
  const { line } = block;
  const chars = charsOf(text, block);
  const index = indexIn(chars, start);
  const [from, to] = direction < 0 ? [index - 1, index] : [index, index + 1];
  if (from >= 0 && to <= chars.length) {
    past.typed = true;
    return rewrite(block, [...chars.slice(0, edgeFrom(chars, from, -1)), ...chars.slice(edgeFrom(chars, to, 1))], edgeFrom(chars, from, -1));
  }
  if (!isPlain(block)) return;
  if (direction < 0 && line.prefix) return applyEdit(line.from, block.from, '', line.from);
  // 空の行は飛ばして、隣の行を探す。
  let at = direction < 0 ? line.from - 1 : line.to + 1;
  let other = null;
  while (at >= 0 && at <= text.length) {
    other = lineAt(text, at);
    if (other.raw.trim()) break;
    at = direction < 0 ? other.from - 1 : other.to + 1;
    other = null;
  }
  if (!other) return direction < 0 && applyEdit(0, line.from, '', 0);
  if (other.kind === 'mark') return applyEdit(direction < 0 ? other.from : line.to, direction < 0 ? line.from : other.to, '', direction < 0 ? other.from : start);
  if (!chars.length) {
    // 空の行だけを消し、カーソルを隣に移す。
    const [cutFrom, cutTo] = direction < 0 ? [other.to, line.to] : [line.from, other.from];
    applyEdit(cutFrom, cutTo, '', cutFrom);
    const rest = $('text').value;
    const near = blockAt(rest, cutFrom);
    if (near) select(placeIn(rest, near, charsOf(rest, near), direction < 0 ? charsOf(rest, near).length : 0));
    return;
  }
  if (other.kind === 'image') return pick(other.blocks[0].image[0]);
  if (other.kind === 'chart' || other.kind === 'data') return pick(chartAt(text, other.from).from);
  if (!other.blocks.length || !isPlain(other.blocks[0])) return;
  // 表紙に移した題名のように、本文に出ていない段落とはつなげない。
  const near = spots[spotAfter(other.from)];
  if (sheet?.text === text && !(near?.start <= other.to)) return;
  const [first, last] = direction < 0 ? [other.blocks[0], block] : [block, other.blocks[0]];
  const head = charsOf(text, first);
  rewrite({ ...first, to: last.to }, [...head, ...charsOf(text, last)], head.length);
}

/** 選んだ段落ごとに、文字の番号の範囲を返す。 */
function selectedBlocks(blocks) {
  const text = $('text').value;
  const { start, end } = selection();
  blocks ??= lineRange(text, lineAt(text, start), lineAt(text, end)).flatMap(({ blocks }) => blocks);
  return blocks.flatMap((block) => {
    if (block.to < start || block.from > end) return [];
    const chars = charsOf(text, block);
    const range = [indexIn(chars, Math.max(start, block.from)), indexIn(chars, Math.min(end, block.to))];
    return range[0] < range[1] ? [{ block, chars, range }] : [];
  });
}

function isBold() {
  const { start, end } = selection();
  if (start !== end) {
    const chars = selectedBlocks().flatMap(({ chars, range }) => chars.slice(...range));
    return chars.length > 0 && chars.every(({ bold }) => bold);
  }
  const text = $('text').value;
  const block = blockAt(text, start);
  if (!block) return false;
  const chars = charsOf(text, block);
  return Boolean(styleAt(text, start, chars, indexIn(chars, start)).bold);
}

const toggleBold = () => setStyle({ bold: !isBold() || undefined });

function setStyle(style) {
  const parts = selectedBlocks();
  if (!parts.length) {
    pending = { ...pending, ...style };
    return showTools();
  }
  const text = $('text').value;
  const first = parts[0];
  const last = parts.at(-1);
  let out = '';
  let at = first.block.from;
  const sizes = [];
  for (const { block, chars, range } of parts) {
    // ルビの親文字の一部を選んだときは、読みが分かれないよう、親文字の全体を変える。
    const rubies = new Set(chars.slice(...range).map(({ ruby }) => ruby).filter(Boolean));
    const changedChars = chars.map((char, i) => ((i >= range[0] && i < range[1]) || rubies.has(char.ruby) ? { ...char, ...style } : char));
    const written = writeInline(changedChars, block.line.kind === 'table').text;
    out += text.slice(at, block.from);
    sizes.push({ from: first.block.from + out.length, written });
    out += written;
    at = block.to;
  }
  applyEdit(first.block.from, last.block.to, out, first.block.from);
  const now = $('text').value;
  const locate = ({ from }, block, index) => {
    const moved = blockAt(now, from);
    return placeIn(now, moved, charsOf(now, moved), index);
  };
  const start = locate(sizes[0], first.block, first.range[0]);
  select(start, locate(sizes.at(-1), last.block, last.range[1]));
}

/** 選んだ文字を記法で書く。一部だけを選んだルビは、読みを除く。 */
function writeSelected({ chars, range }) {
  const rest = new Set([...chars.slice(0, range[0]), ...chars.slice(range[1])].map(({ ruby }) => ruby));
  return writeInline(chars.slice(...range).map((char) => (rest.has(char.ruby) ? { ...char, ruby: undefined } : char))).text;
}

/** 選んだ段落を、見出しや箇条書きに替える。 */
function setKind(kind) {
  const text = $('text').value;
  const { start, end } = selection();
  const chosen = lineRange(text, lineAt(text, start), lineAt(text, end));
  // 次の段落の先頭まで選んだときは、選んだ文字のない、その段落を含めない。
  if (chosen.length > 1 && end <= (chosen.at(-1).blocks[0]?.from ?? end)) chosen.pop();
  const lines = chosen.filter(({ blocks, raw }) => blocks.length && isPlain(blocks[0]) && (raw.trim() || start === end));
  if (!lines.length) return;
  let [out, at, number] = ['', lines[0].from, 0];
  let shift = 0;
  for (const line of lines) {
    const space = line.kind === 'bullet' || line.kind === 'number' ? line.prefix.match(/^\s*/)[0] : '';
    const prefix = { text: '', h1: '# ', h2: '## ', h3: '### ', bullet: `${space}- `, number: `${space}${++number}. ` }[kind];
    if (line === lines[0]) shift = prefix.length - line.prefix.length;
    out += text.slice(at, line.from) + prefix;
    at = line.from + line.prefix.length;
  }
  const last = lines.at(-1);
  out += text.slice(at, last.to);
  const grown = out.length - (last.to - lines[0].from);
  applyEdit(lines[0].from, last.to, out, Math.max(start + shift, lines[0].from), Math.max(end + grown, lines[0].from));
}

// ---- 表

/** `line` を含む表の行を、すべて返す。 */
function tableLines(text, line) {
  const isRow = ({ kind }) => kind === 'table' || kind === 'rule';
  const lines = [line];
  while (lines[0].from > 0) {
    const previous = lineAt(text, lines[0].from - 1);
    if (!isRow(previous)) break;
    lines.unshift(previous);
  }
  while (lines.at(-1).to < text.length) {
    const next = lineAt(text, lines.at(-1).to + 1);
    if (!isRow(next)) break;
    lines.push(next);
  }
  return lines;
}

function tableAt() {
  const text = $('text').value;
  const block = !picked && blockAt(text, $('text').selectionEnd);
  if (block?.line.kind !== 'table') return null;
  const lines = tableLines(text, block.line);
  return { block, lines, row: lines.findIndex(({ from }) => from === block.line.from) };
}

const toCell = (block) => {
  const text = $('text').value;
  const chars = charsOf(text, block);
  select(placeIn(text, block, chars, 0), placeIn(text, block, chars, chars.length));
};

/** 隣のセルに移る。最後のセルから先に進むと、行を足す。 */
function moveCell(step, by = 'cell') {
  const { block, lines } = tableAt();
  const cells = lines.filter(({ kind }) => kind === 'table').flatMap(({ blocks }) => blocks);
  const index = cells.findIndex(({ from }) => from === block.from);
  const target = by === 'cell' ? cells[index + step] : cells.slice(index + 1).find(({ column }) => column === block.column);
  if (target) return toCell(target);
  if (step < 0) return;
  if (by === 'cell') return changeTable('row-add', 0);
  // 表の最後の行で改行したら、表の次の行に出る。
  const { to } = lines.at(-1);
  applyEdit(to, to, '\n', to + 1);
}

const cellsOf = (line) => line.raw.trim().slice(1, -1).split(/(?<!\\)\|/);

function changeTable(action, column) {
  const table = tableAt();
  if (!table) return;
  const { block, lines } = table;
  let { row } = table;
  column ??= block.column;
  let cells = lines.map(cellsOf);
  const ruled = lines[1]?.kind === 'rule';
  const count = Math.max(...cells.map((row) => row.length));
  for (const row of cells) while (row.length < count) row.push(' ');
  if (action === 'row-add') {
    // 見出しの次には、そろえ方の行がある。
    row += ruled && row === 0 ? 2 : 1;
    cells.splice(row, 0, Array(count).fill('  '));
  } else if (action === 'column-add') {
    column++;
    cells.forEach((cells, i) => cells.splice(column, 0, ruled && i === 1 ? '---' : '  '));
  } else if (action === 'row-remove') {
    // 見出しを消すときは、そろえ方の行も消す。
    cells.splice(row, ruled && row === 0 ? 2 : 1);
    row = Math.min(row, cells.length - 1);
    if (ruled && row === 1) row = 0;
  } else {
    cells.forEach((cells) => cells.splice(column, 1));
    column = Math.min(column, count - 2);
  }
  const from = lines[0].from;
  const { to } = lines.at(-1);
  if (!cells.length || !cells[0].length) return applyEdit(from, Math.min(to + 1, $('text').value.length), '', from);
  const written = cells.map((row) => `|${row.join('|')}|`);
  const start = from + written.slice(0, row).reduce((sum, line) => sum + line.length + 1, 0);
  const text = written.join('\n');
  applyEdit(from, to, text, start);
  toCell(lineAt($('text').value, start).blocks[Math.max(column, 0)]);
}

// ---- 画像

function pick(start) {
  picked = { start };
  showSelection();
}

/** 選んだ画像の、紙面での場所と原稿の記述。 */
function pickedFrame() {
  for (const [page, { frames }] of sheet.pages.entries()) {
    for (const [start, end, rect, full, troubles] of frames) if (start === picked.start) return { page, start, end, rect, full, troubles, chart: Boolean(troubles) };
  }
  return null;
}

function showPicked() {
  const frame = pickedFrame();
  if (!frame) return;
  const element = overlay(frame.page, 'picked', frame.rect);
  const { left, top } = element.getBoundingClientRect();
  Object.assign(typing.style, { left: `${left}px`, top: `${top}px` });
  for (const corner of ['nw', 'ne', 'sw', 'se']) {
    const handle = document.createElement('i');
    handle.className = corner;
    handle.addEventListener('pointerdown', (event) => resizeImage(event, handle, element, frame));
    element.append(handle);
  }
}

function resizeImage(event, handle, element, { page, rect, full }) {
  event.preventDefault();
  event.stopPropagation();
  handle.setPointerCapture(event.pointerId);
  const [x, y, width, height] = rect;
  const bounds = $('pages').children[page].getBoundingClientRect();
  let percent = null;
  handle.onpointermove = (move) => {
    // 画像は中央にそろうので、中央からの距離で大きさを決める。
    const at = (move.clientX - bounds.left) / bounds.width * sheet.width;
    percent = clampWidth(Math.abs(at - x - width / 2) * 2 / full * 100);
    const scale = percent / 100 * full / width;
    place(element, [x + width / 2 * (1 - scale), sheet.vertical ? y + height / 2 * (1 - scale) : y, width * scale, height * scale]);
    $('image-width').value = $('chart-width').value = percent;
  };
  handle.onpointerup = () => {
    handle.onpointermove = handle.onpointerup = null;
    if (percent !== null) resizePicked(percent);
  };
}

const readImageMark = ({ start, end }) => [...$('text').value.slice(start, end).matchAll(IMAGE)][0] ?? [];
const widthMark = (frame) => (frame.chart ? rawAt($('text').value, frame.start).raw.match(CHART_WIDTH)?.[1] : readImageMark(frame)[3]);
const imageWidth = (frame) => clampWidth(widthMark(frame) ?? frame.rect[2] / frame.full * 100);
const clampWidth = (percent) => Math.min(100, Math.max(5, Math.round(percent)));

function changeImage({ width, caption }) {
  const frame = picked && pickedFrame();
  const [whole, oldCaption, name, oldWidth] = frame ? readImageMark(frame) : [];
  if (!whole) return;
  const size = width ?? oldWidth;
  const written = `![${(caption ?? oldCaption).replaceAll('](', '］（')}](${name})${size ? `{width=${size}%}` : ''}`;
  if (written === whole) return;
  applyEdit(frame.start, frame.end, written, frame.start);
  pick(frame.start);
}

function resizePicked(width) {
  const frame = picked && pickedFrame();
  if (!frame?.chart) return changeImage({ width });
  const { from, to, raw } = rawAt($('text').value, frame.start);
  applyEdit(from, to, `${raw.replace(CHART_WIDTH, '').trimEnd()}{width=${width}%}`, from);
  pick(from);
}

function removePicked() {
  const frame = pickedFrame();
  if (!frame?.chart) return removeImage();
  const text = $('text').value;
  const { from, to } = chartAt(text, frame.start);
  picked = null;
  // 前後のどちらかの改行も一緒に消す。
  if (to < text.length) applyEdit(from, to + 1, '', from);
  else applyEdit(Math.max(from - 1, 0), to, '', Math.max(from - 1, 0));
}

function removeImage() {
  const text = $('text').value;
  const frame = pickedFrame();
  if (!frame) return;
  const line = lineAt(text, frame.start);
  picked = null;
  if (line.blocks.length > 1) return applyEdit(frame.start, frame.end, '', frame.start);
  const last = line.to === text.length;
  applyEdit(last ? Math.max(line.from - 1, 0) : line.from, last ? line.to : line.to + 1, '', last ? Math.max(line.from - 1, 0) : line.from);
}

// ---- グラフ

/** 開いているグラフの、原稿の中の範囲。 */
let charted = null;

const cellText = (text) => text.replace(/\s*\n\s*/g, ' ').trim();
const chartCells = () => [...$('chart-grid').querySelectorAll('tr[data-row]')].map((row) => [...row.querySelectorAll('input')]);

/** 数値として読めるセル。見出しの行を見分けるので、engine/src/chart.rs の `value` と同じ決まりにする。 */
function isNumber(cell) {
  const plain = readInline(cell).map(({ c }) => c).join('').normalize('NFKC').replace(/[−▲△]/g, '-').trim();
  const [, before, digits] = plain.match(/^([-+¥$€£約 ]*)(\d[\d,.]*)[^\d~〜/:-]{0,8}$/) ?? [];
  return digits !== undefined && before.split('-').length < 3 && !Number.isNaN(Number(digits.replaceAll(',', '')));
}

function openChart(at) {
  const text = $('text').value;
  const chart = chartAt(text, at);
  if (!chart) return;
  const { head, rows } = chart;
  const [mark, kind, wide] = head.raw.match(CHART);
  $('chart-kind').value = kind ?? wide;
  $('chart-title').value = head.raw.slice(mark.length).replace(CHART_WIDTH, '').trim();
  const cells = rows.map(({ raw, from }) => cellsOf({ raw, from }).map((cell) => cell.trim().replaceAll('\\|', '|')));
  const ruled = cells.length > 1 && cells[1].every((cell) => /^:*-+:*$/.test(cell));
  if (ruled) cells.splice(1, 1);
  // 見出しのない表には、系列の名前を書く行を加える。
  else if (cells.length < 2 || cells[0].slice(1).some(isNumber)) cells.unshift(cells[0].map(() => ''));
  charted = { from: chart.from, to: chart.to };
  // 開いてから閉じるまでの変更を、一回で取り消せるようにする。
  past.kind = null;
  past.converting = {};
  showCells(cells);
  showChartNote();
  $('chart').showModal();
  $('chart-title').focus();
}

function showCells(cells, focus) {
  const columns = Math.max(2, ...cells.map((row) => row.length));
  while (cells.length < 2) cells.push([]);
  const count = cells.length;
  const table = document.createElement('table');
  const drop = (label, action) => {
    const button = Object.assign(document.createElement('button'), { type: 'button', textContent: '×' });
    button.setAttribute('aria-label', label);
    button.addEventListener('click', action);
    return button;
  };
  cells.forEach((cells, row) => {
    const line = table.insertRow();
    line.dataset.row = row;
    for (let column = 0; column < columns; column++) {
      const input = Object.assign(document.createElement('input'), { type: 'text', value: cells[column] ?? '' });
      const name = column ? `系列${column}` : '項目';
      input.setAttribute('aria-label', row ? `${row}行目の${name}` : `${name}の名前`);
      if (!row || !column) input.className = 'name';
      input.placeholder = row ? '' : column ? name : '';
      line.insertCell().append(input);
    }
    if (row && count > 2) line.insertCell().append(drop(`${row}行目を消す`, () => editCells((cells) => cells.splice(row, 1))));
  });
  if (columns > 2) {
    const line = table.insertRow();
    line.insertCell();
    for (let column = 1; column < columns; column++) line.insertCell().append(drop(`系列${column}を消す`, () => editCells((cells) => cells.forEach((row) => row.splice(column, 1)))));
  }
  $('chart-grid').replaceChildren(table);
  if (focus) chartCells()[focus[0]]?.[focus[1]]?.focus();
}

function editCells(change, focus = [0, 0]) {
  const cells = chartCells().map((row) => row.map(({ value }) => value));
  change(cells);
  showCells(cells, focus);
  writeChart();
}

/** 入力した内容を原稿に書く。 */
function writeChart() {
  const text = $('text').value;
  const width = rawAt(text, charted.from).raw.match(CHART_WIDTH)?.[0].trim() ?? '';
  const line = (cells) => `|${cells.map((cell) => ` ${cellText(cell).replaceAll('|', '\\|')} `).join('|')}|`;
  const [names, ...rows] = chartCells().map((row) => row.map(({ value }) => value));
  const lines = [`[${$('chart-kind').value}] ${cellText($('chart-title').value)}${width}`.trim(), line(names), `|${names.map((_, column) => (column ? '--:' : '---')).join('|')}|`, ...rows.map(line)];
  const added = lines.join('\n');
  $('text').setRangeText(added, charted.from, charted.to);
  charted.to = charted.from + added.length;
  $('text').setSelectionRange(charted.from, charted.from);
  followText();
  changed(150);
}

function showChartNote() {
  if (!sheet || !charted) return;
  picked = { start: charted.from };
  const frame = pickedFrame();
  picked = null;
  $('chart-note').textContent = frame?.troubles?.join('\n') ?? '';
  $('chart-note').hidden = !frame?.troubles?.length;
  if (!frame || charted.shown) return;
  // 直しながら見えるように、グラフのあるところを一度だけ出す。
  charted.shown = true;
  const element = overlay(frame.page, 'picked', frame.rect);
  element.scrollIntoView({ block: 'nearest', inline: 'nearest' });
  element.remove();
}

$('chart').addEventListener('input', writeChart);
$('chart').addEventListener('close', () => {
  const { from } = charted;
  charted = null;
  setTimeout(() => {
    past.converting = past.kind = null;
    startEditing();
    pick(from);
  });
});
$('chart-close').addEventListener('click', () => $('chart').close());
for (const button of $('chart').querySelectorAll('[data-grow]')) {
  button.addEventListener('click', () => {
    const cells = chartCells();
    if (button.dataset.grow === 'row') editCells((cells) => cells.push([]), [cells.length, 0]);
    else editCells((cells) => cells.forEach((row) => row.push('')), [0, cells[0].length]);
  });
}
$('chart-grid').addEventListener('keydown', (event) => {
  if (event.key !== 'Enter' || event.isComposing || event.keyCode === 229) return;
  if (event.target.tagName !== 'INPUT') return;
  event.preventDefault();
  const cells = chartCells();
  const row = cells.findIndex((row) => row.includes(event.target));
  const column = cells[row].indexOf(event.target);
  if (row + 1 < cells.length) cells[row + 1][column].select();
  else editCells((cells) => cells.push([]), [row + 1, 0]);
});
$('chart-grid').addEventListener('paste', (event) => {
  const text = event.clipboardData.getData('text/plain').replace(/\r\n?/g, '\n').replace(/\n+$/, '');
  if (!/[\t\n]/.test(text)) return;
  event.preventDefault();
  const cells = chartCells();
  const row = cells.findIndex((row) => row.includes(event.target));
  const column = cells[row].indexOf(event.target);
  editCells((cells) => {
    text.split('\n').forEach((line, i) => line.split('\t').forEach((value, j) => {
      (cells[row + i] ??= [])[column + j] = value;
    }));
    for (const row of cells) for (let i = 0; i < row.length; i++) row[i] ??= '';
  }, [row, column]);
});

/** カーソルのあるグラフを開く。表の中では、その表からグラフを作る。どちらでもなければ、見本の数値で始める。 */
$('add-chart').addEventListener('click', () => {
  const text = $('text').value;
  const at = $('text').selectionEnd;
  if (chartAt(text, at)) return openChart(at);
  const line = lineAt(text, at);
  const inside = line.kind === 'table' || line.kind === 'rule';
  const rows = inside ? tableLines(text, line).map(({ raw }) => raw).join('\n') : '| 項目 | 数 |\n|---|--:|\n| 一つ目 | 30 |\n| 二つ目 | 45 |\n| 三つ目 | 25 |';
  if (inside) $('text').setSelectionRange(tableLines(text, line).at(-1).to, tableLines(text, line).at(-1).to);
  const start = rawAt(text, $('text').selectionEnd).to;
  insertLines(`[棒グラフ]\n${rows}`);
  openChart(start ? start + 1 : 0);
});

// ---- 移動

function step(direction, extend) {
  const text = $('text').value;
  const { start, end, focus, anchor } = selection();
  if (start !== end && !extend) return select(direction < 0 ? start : end);
  const block = blockAt(text, focus);
  const chars = block ? charsOf(text, block) : [];
  const index = indexIn(chars, focus) + direction;
  if (block && index >= 0 && index <= chars.length) {
    const at = placeIn(text, block, chars, edgeFrom(chars, index, direction));
    return select(extend ? anchor : at, at);
  }
  // 段落の端では、紙面で隣にある段落に移る。
  let next = spotAfter(focus);
  if (direction < 0) while (next > 0 && !apart(spots[next - 1].start, focus)) next--;
  else while (next < spots.length && !apart(focus, spots[next].start)) next++;
  const spot = spots[direction < 0 ? next - 1 : next];
  if (!spot) return;
  const near = blockAt(text, spot.start);
  const others = charsOf(text, near);
  const at = placeIn(text, near, others, direction < 0 ? others.length : 0);
  select(extend ? anchor : at, at);
}

function changeRow(direction, extend) {
  const { focus, anchor } = selection();
  const found = caretSpot(focus);
  if (!found) return;
  const along = goal ?? found.along;
  // 縦書きの次の行は左にある。
  const ahead = (row) => (row.across - found.spot.across) * direction * (sheet.vertical ? -1 : 1);
  let best = null;
  for (const row of rows) {
    if (row.repeated || row.page !== found.spot.page || ahead(row) < row.size * 0.6) continue;
    // 横に並ぶ段やセルでは、今の位置を含むほうを選ぶ。
    const offset = along - row.spots[0].along;
    const distance = ahead(row) + (offset < 0 ? -offset * 0.1 : offset * 0.001);
    if (!best || distance < best.distance) best = { row, distance };
  }
  // 段やページの端では、原稿の順で次の行に移る。
  const others = direction > 0 ? rows.slice(found.spot.row + 1) : rows.slice(0, found.spot.row).reverse();
  const row = best?.row ?? others.find(({ repeated, page, across, size }) => !repeated && (page !== found.spot.page || Math.abs(across - found.spot.across) > size * 0.6));
  if (!row) return;
  const { at, leansNext: leans } = positionIn(row, along);
  goal = along;
  select(extend ? anchor : at, at, { leansNext: leans, keepGoal: true });
}

function toRowEnd(direction, extend) {
  const { focus, anchor } = selection();
  const found = caretSpot(focus);
  if (!found) return;
  const { at, leansNext: leans } = positionIn(rows[found.spot.row], direction < 0 ? -Infinity : Infinity);
  select(extend ? anchor : at, at, { leansNext: leans });
}

function selectAround(at, whole) {
  const text = $('text').value;
  const block = blockAt(text, at);
  if (!block) return;
  const chars = charsOf(text, block);
  let [from, to] = [0, chars.length];
  if (!whole) {
    const index = Math.min(indexIn(chars, at), chars.length - 1);
    const plain = chars.map(({ c }) => c).join('');
    let count = 0;
    for (const { segment } of new Intl.Segmenter('ja', { granularity: 'word' }).segment(plain)) {
      const length = [...segment].length;
      if (index < count + length) { [from, to] = [count, count + length]; break; }
      count += length;
    }
  }
  select(placeIn(text, block, chars, from), placeIn(text, block, chars, to));
}

// ---- 操作の受け取り

function startEditing() {
  editing = true;
  typing.focus({ preventScroll: true });
}

function stopEditing() {
  if (!editing) return;
  editing = false;
  picked = composing = pending = null;
  if (sheet?.held !== undefined) changed(0);
  showSelection();
}

const toPoints = (event, page) => {
  const { left, top, width, height } = page.getBoundingClientRect();
  return [(event.clientX - left) / width * sheet.width, (event.clientY - top) / height * sheet.height];
};

function press(event, page, extend) {
  const index = Number(page.dataset.index);
  const [x, y] = toPoints(event, page);
  const { frames } = sheet.pages[index];
  if (index === 0 && form.elements.cover.checked) {
    // 表紙の文字は設定にあるので、その欄に移る。
    stopEditing();
    form.elements.title.scrollIntoView({ block: 'center' });
    form.elements.title.focus();
    return false;
  }
  startEditing();
  const frame = frames.find(([, , [left, top, width, height]]) => x >= left && x <= left + width && y >= top && y <= top + height);
  if (frame) {
    pick(frame[0]);
    return false;
  }
  const found = hit(index, x, y);
  if (!found) return false;
  pending = null;
  select(extend ? selection().anchor : found.at, found.at, found);
  return true;
}

$('pages').addEventListener('mousedown', (event) => {
  const page = event.target.closest('.page');
  if (!page || !sheet || event.button || event.target.closest('button')) return;
  event.preventDefault();
  if (event.detail > 1) {
    const frame = editing && picked && pickedFrame();
    if (frame?.chart) return openChart(frame.start);
    const found = hit(Number(page.dataset.index), ...toPoints(event, page));
    if (found && editing && !picked) selectAround(found.at, event.detail > 2);
    return;
  }
  if (!press(event, page, event.shiftKey)) return;
  const move = (event) => {
    const page = document.elementFromPoint(event.clientX, event.clientY)?.closest?.('.page');
    const found = page && hit(Number(page.dataset.index), ...toPoints(event, page));
    if (found) select(selection().anchor, found.at, found);
  };
  addEventListener('mousemove', move);
  addEventListener('mouseup', () => removeEventListener('mousemove', move), { once: true });
});

/** 紙面と道具の外に移ったら、編集を終える。道具を使う間は、選択を残す。 */
function left() {
  setTimeout(() => {
    const { activeElement } = document;
    if (activeElement !== typing && !$('page-tools').contains(activeElement) && document.hasFocus()) stopEditing();
  });
}
typing.addEventListener('blur', left);
$('page-tools').addEventListener('focusout', left);
$('pages').addEventListener('scroll', () => { if (editing) showSelection(); });
$('pages').addEventListener('keydown', (event) => {
  if (event.key !== 'Enter' || event.target !== $('pages') || !spots.length) return;
  event.preventDefault();
  startEditing();
  select(spots[0].start);
});

const EMPTY = ' ';
/** 欄が空だと、スマートフォンのキーボードが削除を知らせないことがあるので、空白を一つ入れておく。 */
function resetTyping() {
  typing.value = EMPTY;
  typing.setSelectionRange(1, 1);
}
resetTyping();

typing.addEventListener('compositionstart', () => {
  if (picked) return;
  eraseToReplace();
  const text = $('text').value;
  const at = $('text').selectionStart;
  const block = blockAt(text, at);
  if (!block) return;
  const chars = charsOf(text, block);
  const index = indexIn(chars, at);
  composing = { block, chars, index, style: styleAt(text, at, chars, index), range: [at, at] };
  pending = null;
});

/** 確定していない文字を、始めたときの段落に入れ直す。 */
function showComposing() {
  const { block, chars, index, style } = composing;
  const added = [...typing.value.slice(EMPTY.length)].map((c) => ({ c, ...style }));
  const all = [...chars.slice(0, index), ...added, ...chars.slice(index)];
  const written = writeInline(all, block.line.kind === 'table');
  composing.range = [index, index + added.length].map((index) => block.from + written.at(index));
  rewrite(block, all, index + added.length);
  block.to = block.from + written.text.length;
}

typing.addEventListener('compositionend', () => {
  if (composing) showComposing();
  composing = null;
  past.replacing = false;
  resetTyping();
  showSelection();
});
typing.addEventListener('input', (event) => {
  if (composing) return showComposing();
  if (event.isComposing) return;
  const { value } = typing;
  resetTyping();
  if (value.length < EMPTY.length) remove(-1);
  else if (value === `${EMPTY}\n`) breakLine();
  else if (value.length > EMPTY.length) insert(value.slice(EMPTY.length));
});
typing.addEventListener('paste', (event) => {
  event.preventDefault();
  const files = pictures(event.clipboardData);
  const text = event.clipboardData.getData('text/plain');
  if (files.length && !text) addImages(files);
  else insert(text.replace(/\r\n?/g, '\n'));
});
for (const type of ['copy', 'cut']) {
  typing.addEventListener(type, (event) => {
    event.preventDefault();
    const { start, end } = selection();
    if (picked || start === end) return;
    const all = $('text').value;
    const lines = lineRange(all, lineAt(all, start), lineAt(all, end));
    // 段落の一部だけを写すときは、記号の対が崩れないように書き直す。
    const text = lines.map((line) => {
      const parts = selectedBlocks(line.blocks);
      const whole = lines.length > 1 && line.blocks.every((block) => {
        const { length } = charsOf(all, block);
        const part = parts.find((part) => part.block === block);
        return length ? part && part.range[0] === 0 && part.range[1] === length : block.from >= start && block.to <= end;
      });
      return whole ? line.raw : parts.map(writeSelected).join('\t');
    }).join('\n');
    event.clipboardData.setData('text/plain', text);
    if (type === 'cut') erase();
  });
}

typing.addEventListener('keydown', (event) => {
  // 変換を確定する Enter などは、日本語入力に任せる。
  if (event.isComposing || event.keyCode === 229 || composing) return;
  const command = event.ctrlKey || event.metaKey;
  const { key, shiftKey } = event;
  const done = (action) => {
    event.preventDefault();
    action();
  };
  if (picked) {
    const resize = { ArrowUp: 5, ArrowRight: 5, ArrowDown: -5, ArrowLeft: -5 }[key];
    if (resize) {
      const frame = pickedFrame();
      if (frame) done(() => resizePicked(clampWidth(imageWidth(frame) + resize)));
      return;
    }
    if (key === 'Enter') return done(() => (pickedFrame()?.chart ? openChart(picked.start) : $('image-caption').focus()));
  }
  const [previous, next, before, after] = sheet?.vertical
    ? ['ArrowUp', 'ArrowDown', 'ArrowRight', 'ArrowLeft']
    : ['ArrowLeft', 'ArrowRight', 'ArrowUp', 'ArrowDown'];
  if (key === previous) return done(() => (event.metaKey ? toRowEnd(-1, shiftKey) : step(-1, shiftKey)));
  if (key === next) return done(() => (event.metaKey ? toRowEnd(1, shiftKey) : step(1, shiftKey)));
  if (key === before) return done(() => changeRow(-1, shiftKey));
  if (key === after) return done(() => changeRow(1, shiftKey));
  if (key === 'Home') return done(() => toRowEnd(-1, shiftKey));
  if (key === 'End') return done(() => toRowEnd(1, shiftKey));
  if (key === 'Backspace') return done(() => remove(-1));
  if (key === 'Delete') return done(() => remove(1));
  if (key === 'Enter') return done(breakLine);
  if (key === 'Escape') return done(() => { stopEditing(); typing.blur(); });
  if (key === 'Tab' && tableAt()) return done(() => moveCell(shiftKey ? -1 : 1));
  if (command && key.toLowerCase() === 'a') return done(() => select(0, $('text').value.length));
  if (command && key.toLowerCase() === 'b') return done(() => toggleBold());
});

// ---- 道具

function showTools() {
  const active = Boolean(editing && sheet);
  const frame = active && picked ? pickedFrame() : null;
  const table = active && !picked ? tableAt() : null;
  $('text-tools').hidden = Boolean(picked && active);
  $('image-tools').hidden = !(picked && active) || Boolean(frame?.chart);
  $('chart-tools').hidden = !frame?.chart;
  $('table-tools').hidden = !table;
  $('page-hint').hidden = active;
  for (const field of $('text-tools').querySelectorAll('select, button')) field.disabled = !active;
  $('page-undo').disabled = past.now <= 0;
  $('page-redo').disabled = past.now >= past.texts.length - 1;
  if (frame) {
    if (document.activeElement !== $('image-caption')) $('image-caption').value = readImageMark(frame)[1] ?? '';
    for (const field of [$('image-width'), $('chart-width')]) if (document.activeElement !== field) field.value = imageWidth(frame);
  }
  if (!active || picked) return;
  const line = lineAt($('text').value, $('text').selectionEnd);
  $('page-bold').setAttribute('aria-pressed', isBold());
  const known = ['text', 'h1', 'h2', 'h3', 'bullet', 'number'].includes(line.kind);
  $('page-kind').value = known ? line.kind : '';
  $('page-kind').hidden = !known;
}

const tool = (id, type, action) => $(id).addEventListener(type, (event) => {
  action(event.target);
  if (type === 'click') return startEditing();
  // 欄の外を押して値が決まったときは、押した先を優先する。
  setTimeout(() => {
    if (editing && (document.activeElement === document.body || event.target === document.activeElement)) startEditing();
  });
});
// 押しても、紙面の選択を失わないようにする。
$('page-tools').addEventListener('mousedown', (event) => {
  if (event.target.closest('button')) event.preventDefault();
});
tool('page-kind', 'change', ({ value }) => value && setKind(value));
tool('page-bold', 'click', () => toggleBold());
tool('page-color', 'change', (target) => {
  const { value } = target;
  target.value = '';
  if (value) setStyle({ color: value === '[]' ? undefined : value });
});
tool('page-undo', 'click', () => travel(-1));
tool('page-redo', 'click', () => travel(1));
tool('image-width', 'change', ({ value }) => changeImage({ width: clampWidth(Number(value) || 100) }));
tool('chart-width', 'change', ({ value }) => resizePicked(clampWidth(Number(value) || 100)));
tool('chart-remove', 'click', removePicked);
$('chart-edit').addEventListener('click', () => openChart(picked.start));
tool('image-caption', 'change', ({ value }) => changeImage({ caption: value.trim() }));
tool('image-remove', 'click', removeImage);
$('image-caption').addEventListener('keydown', (event) => {
  if (event.key === 'Enter' && !event.isComposing && event.keyCode !== 229) event.target.blur();
});
for (const button of $('table-tools').querySelectorAll('[data-table]')) button.addEventListener('click', () => { changeTable(button.dataset.table); startEditing(); });

/** 組み直した後に呼ぶ。 */
function sheetChanged() {
  if (sheet) readSpots();
  showSelection(revealing);
  revealing = false;
  if (charted) showChartNote();
}

/** 書きかけの空の行にカーソルがあるとき、その行にも場所を取るよう、カーソルの位置を返す。 */
function unfinishedAt() {
  if (!editing || picked) return undefined;
  const text = $('text').value;
  const at = $('text').selectionEnd;
  const block = blockAt(text, at);
  return block && isPlain(block) && !text.slice(block.from, block.to).trim() ? at : undefined;
}

// ---- 取り消し。「文章」の欄と紙面で同じ履歴を使う。

const HISTORY = 200;
const past = { texts: [], now: -1, time: 0, kind: null, during: null, replacing: false, typed: false, converting: null };

/** 続けて打った文字は、まとめて一回で取り消す。 */
function keepHistory() {
  const text = $('text').value;
  const { texts, now } = past;
  if (text === texts[now]) {
    past.typed = false;
    return;
  }
  const { from, to, grown } = difference(texts[now] ?? '', text);
  const line = text.slice(from, to + grown).includes('\n');
  // 書式を変えるなどの操作は、打った文字とまとめない。
  const kind = !past.typed || Math.abs(grown) > 4 || line ? null : grown < 0 ? 'remove' : 'add';
  // 日本語入力は、始めてから確定するまでを一回とする。
  const during = composing ?? past.converting;
  const joins = now > 0 && now === texts.length - 1 && (past.replacing || (during ? during === past.during : kind && kind === past.kind && Date.now() - past.time < 1000));
  texts.splice(joins ? now : now + 1, Infinity, text);
  if (texts.length > HISTORY) texts.shift();
  Object.assign(past, { now: texts.length - 1, time: Date.now(), kind, during, replacing: false, typed: false });
}

function travel(step) {
  const text = past.texts[past.now + step];
  if (text === undefined || composing || past.converting) return;
  const { from, to, grown } = difference($('text').value, text);
  past.now += step;
  past.kind = null;
  applyEdit(from, to, text.slice(from, to + grown), to + grown);
}

$('text').addEventListener('compositionstart', () => { past.converting = {}; });
// 確定した文字を、この出来事の後に知らせるブラウザーがある。
$('text').addEventListener('compositionend', () => setTimeout(() => {
  past.converting = past.kind = null;
}));
$('text').addEventListener('mousedown', () => { past.kind = null; });
$('text').addEventListener('keydown', ({ key }) => {
  if (/^(Arrow|Page|Home|End)/.test(key)) past.kind = null;
});
for (const field of [typing, $('text')]) {
  field.addEventListener('beforeinput', (event) => {
    const step = { historyUndo: -1, historyRedo: 1 }[event.inputType];
    if (!step) return;
    event.preventDefault();
    travel(step);
  });
  field.addEventListener('keydown', (event) => {
    const key = event.key.toLowerCase();
    if (!(event.ctrlKey || event.metaKey) || event.altKey || (key !== 'z' && key !== 'y')) return;
    event.preventDefault();
    travel(key === 'z' && !event.shiftKey ? -1 : 1);
  });
}

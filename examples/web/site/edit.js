'use strict';
// 紙面の上での編集。原稿は app.js の「文章」の欄だけが持ち、ここでは紙面での操作を原稿の変更に直す。

// ---- 原稿の読み取り。記法の決まりは engine/src/markup.rs と同じにする。

const KANJI = /[々〆〇ヶ㐀-鿿豈-﫿\u{20000}-\u{323af}]/u;

/** `open` で始まる文字列の、対になる `close` の位置。 */
function closingOf(text, open, close) {
  let depth = 0;
  for (let at = 0; at < text.length; at++) {
    if (text[at] === open) depth++;
    else if (text[at] === close && !--depth) return at;
  }
  return -1;
}

/** `[文字]{書式}` か `[文字](URL)` を読む。 */
function bracketed(text, linked) {
  if (text[0] !== '[') return null;
  let end = closingOf(text, '[', ']');
  if (end < 0 || !/[{(]/.test(text[end + 1] ?? '')) {
    end = text.search(/\][{(]/);
    if (text.slice(1, Math.max(end, 1)).includes('[')) return null;
  }
  if (end < 2) return null;
  const part = { open: 1, inner: text.slice(1, end) };
  const rest = text.slice(end + 1);
  if (rest[0] === '(') {
    const close = closingOf(rest, '(', ')');
    const link = rest.slice(1, Math.max(close, 1));
    return !linked && link.length <= 2000 && LINK.test(link) ? { ...part, length: end + close + 2, style: { link } } : null;
  }
  const close = rest.indexOf('}');
  const style = close > 0 ? readLook(rest.slice(1, close), swatches) : null;
  return style && { ...part, length: end + close + 2, style };
}

function wrappedPart(text, linked) {
  const enclosed = (open, close) => {
    if (!text.startsWith(open)) return null;
    const end = text.indexOf(close, open.length);
    return end > open.length ? { open: open.length, inner: text.slice(open.length, end), length: end + close.length } : null;
  };
  const bold = enclosed('**', '**');
  if (bold) return { ...bold, style: { bold: true } };
  const dots = enclosed('《《', '》》');
  // 最後の文字にルビがあると「》」が三つ続く。一つ目はルビの終わりとする。engine/src/markup.rs と同じ決まり。
  if (dots && text[dots.length] === '》' && dots.inner.split('《').length > dots.inner.split('》').length) {
    dots.inner += '》';
    dots.length++;
  }
  if (dots) return { ...dots, style: { dots: true } };
  return bracketed(text, linked);
}

/** 外側の書式に、内側の書式を重ねる。大きさは、外側の文字に対する割合で書いてある。 */
const overlaid = (outer, inner) => ({
  ...outer,
  ...inner,
  ...(inner.size && outer.size ? { size: Math.min(Math.max(Math.round(outer.size * inner.size) / 100, 25), 400) } : null),
});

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
    const part = wrappedPart(text.slice(at), style.link || text[at - 1] === '!');
    if (part) {
      plain(from, at);
      chars.push(...readInline(part.inner, base + at + part.open, overlaid(style, part.style)));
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
  const lookOf = ({ color, size, font }) => [color, size && size !== 100 && `size=${size}%`, font && `font=${font}`].filter(Boolean).join(' ');
  chars = chars.map((char) => ({ ...char, look: lookOf(char) }));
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
  const looks = (list) => groups(list, 'look', wrap('[', (look) => `]{${look}}`, bold));
  groups(chars, 'link', wrap('[', (link) => `](${link})`, looks));
  // セルをつなぐ記号と同じ文字だけのセルは、文字であることを示す。
  if (cell && isJoin(text)) return { text: `\\${text}`, at: (index) => (index ? 2 : 0) };
  return { text, at: (index) => (index ? ends[index - 1] : start) };
}

const HEADING = /^(#{1,3})[ 　]/;
const ITEM = /^([ \t　]*)(?:([-*+])|(\d{1,3})([.)])) /;
const QUOTE = /^>[ 　]/;
const IMAGE = /!\[(.*?)\]\((.*?)\)(?:\{([^{}]*)\})?/g;
const BOX = /^\s*(?:\[囲み\]|［囲み］)[ \t　]*/;
const BOX_END = /^\s*(?:\[囲み終わり\]|［囲み終わり］)\s*$/;

/** `{x=右 width=40%}` の中を、名前と値の並びにする。枠の置き方を書いたものでなければ null を返す。 */
function readWords(inside) {
  const joined = inside.replace(/\s*=\s*/g, '=').replace(/\s+%/g, '%');
  const words = joined.split(/[ 　\t,、]+/).filter(Boolean).map((word) => {
    if (word === '全面' || word === 'full') return { key: 'full', word };
    const at = word.indexOf('=');
    return at < 0 ? null : { key: word.slice(0, at), value: word.slice(at + 1), word };
  });
  return words.length && words.every(Boolean) ? words : null;
}

/** 本文から離して置くことを示す記述がある。 */
const isDetached = (words) => words.some(({ key }) => ['x', 'y', 'height', 'page', 'full'].includes(key));

/** 一行に並べた画像。ほかの文字がある行と、読めない記述がある行では null を返す。 */
function imagesIn(raw) {
  const found = [...raw.matchAll(IMAGE)];
  if (!found.length || raw.replace(IMAGE, '').trim()) return null;
  const readable = ([, , , inside]) => {
    if (inside === undefined) return true;
    const words = readWords(inside);
    return words && (isDetached(words) || (words.every(({ key }) => key === 'width') && /^[\d.]+%$/.test(words.at(-1).value)));
  };
  return found.every(readable) ? found : null;
}

/** `[囲み]` の行の、終わりにある置き方の記述。 */
function boxWords(raw) {
  const found = raw.match(/\{([^{}]*)\}\s*$/);
  const words = found && readWords(found[1]);
  // `[題名]{size=150%}` は、題名の書式。
  const styled = words?.some(({ key }) => key === 'size' || key === 'font') && raw[found.index - 1] === ']';
  return words && !styled ? { from: found.index, to: raw.trimEnd().length, words } : { from: raw.trimEnd().length, to: raw.trimEnd().length, words: [] };
}

/** `at` を含む囲みの、始まりと終わりの行。閉じていない囲みは、ただの文字とみなす。 */
function boxAt(text, at) {
  let line = rawAt(text, at);
  let head = null;
  for (let up = line; ; up = rawAt(text, up.from - 1)) {
    if (BOX.test(up.raw)) head = up;
    if (head || !up.from || (up !== line && BOX_END.test(up.raw))) break;
  }
  if (!head) return null;
  line = head;
  while (line.to < text.length) {
    line = rawAt(text, line.to + 1);
    if (BOX.test(line.raw)) return null;
    if (BOX_END.test(line.raw)) return line.to >= at ? { from: head.from, to: line.to, head, tail: line } : null;
  }
  return null;
}

const CHART = /^\s*(?:\[\s*(棒グラフ|横棒グラフ|積み上げ棒グラフ|折れ線グラフ|円グラフ)\s*\]|［\s*(棒グラフ|横棒グラフ|積み上げ棒グラフ|折れ線グラフ|円グラフ)\s*］)[ \t　]*/;
const CHART_WIDTH = /\{width=\s*([\d.]+)\s*%\}\s*$/;

const isTableRow = (raw) => {
  const row = raw.trim();
  return row.length > 2 && row.startsWith('|') && row.endsWith('|') && !row.endsWith('\\|');
};

const RULE_CELL = /^\s*(:*-+:*)\s*(?:(\d+(?:\.\d*)?|\.\d+)\s*[%％]\s*)?$/;
const cellsOf = (raw) => raw.trim().slice(1, -1).split(/(?<!\\)\|/);

/** 見出しとの境の行を、そろえ方と幅の並びにする。 */
function readRule(raw) {
  const cells = cellsOf(raw).map((cell) => cell.match(RULE_CELL));
  return cells.every((cell) => cell && !(cell[2] > 100)) ? cells.map(([, mark, width]) => ({ mark, width: Number(width) || null })) : null;
}

/** `from` から始まる行が、見出しとの境にある。engine/src/markup.rs の `rule_row` と同じ決まりにする。 */
function isRuleRow(text, from) {
  const long = (rule) => rule?.every(({ mark }) => mark.length > 2);
  const { raw, to } = rawAt(text, from);
  const rule = readRule(raw);
  if (!rule) return false;
  const above = [];
  for (let at = from; at > 0;) {
    const line = rawAt(text, at - 1);
    if (!isTableRow(line.raw)) break;
    above.unshift(readRule(line.raw));
    at = line.from;
  }
  if (!above.length) return long(rule) && to < text.length && isTableRow(rawAt(text, to + 1).raw);
  return (above.length === 1 || long(rule)) && !above.some((rule, i) => (i === 1 ? rule : long(rule)));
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
  } else if (BOX.test(raw) && boxAt(text, from)) {
    line.kind = 'box';
    const start = raw.match(BOX)[0].length;
    block(start, Math.max(start, raw.slice(0, boxWords(raw).from).trimEnd().length));
  } else if (BOX_END.test(raw) && boxAt(text, from)) {
    line.kind = 'boxend';
  } else if (heading) {
    Object.assign(line, { kind: `h${heading[1].length}`, prefix: heading[0] });
    block(heading[0].length, raw.length);
  } else if (item) {
    Object.assign(line, { kind: item[2] ? 'bullet' : 'number', prefix: item[0] });
    block(item[0].length, raw.length);
  } else if (QUOTE.test(raw)) {
    Object.assign(line, { kind: 'quote', prefix: raw.match(QUOTE)[0] });
    block(line.prefix.length, raw.length);
  } else if (CHART.test(raw) && chartAt(text, from)) {
    line.kind = 'chart';
    const start = raw.match(CHART)[0].length;
    const end = raw.replace(CHART_WIDTH, '').trimEnd().length;
    block(start, Math.max(start, end));
  } else if (isTableRow(raw) && chartAt(text, from)) {
    // グラフの数値は紙面にそのまま出ないので、紙面の上では編集しない。
    line.kind = 'data';
  } else if (isTableRow(raw)) {
    line.kind = isRuleRow(text, from) ? 'rule' : 'table';
    // 列のそろえ方を示す行は、紙面に出ない。
    if (line.kind === 'rule') return line;
    let start = raw.indexOf('|') + 1;
    const last = raw.trimEnd().length;
    let column = 0;
    for (let i = start; i < last; i++) {
      if (raw[i] !== '|' || raw[i - 1] === '\\') continue;
      const cell = raw.slice(start, i);
      const content = cell.trim();
      const begin = content ? start + cell.indexOf(content) : start + (cell.startsWith(' ') ? 1 : 0);
      // ほかのセルとつないだ記号は、紙面に出ない。つなげなかった記号は、文字として出る。
      if (!isJoin(content) || !isJoined(text, from, column)) block(begin, begin + content.length, { column });
      column++;
      start = i + 1;
    }
  } else if (imagesIn(raw)) {
    line.kind = 'image';
    for (const found of imagesIn(raw)) block(found.index + 2, found.index + 2 + found[1].length, { image: [from + found.index, from + found.index + found[0].length] });
  } else {
    // 段落の先頭の空白は紙面に出ないので、編集する部分に含めない。
    block(raw.match(/^[ \t　]*/)[0].length, raw.length);
  }
  return line;
}

const isJoin = (content) => content === '<' || content === '^';
/** つなぐ記号と同じ文字だけのセル。 */
const MARK_TEXT = /^\\([<^])$/;

/** 最後に調べた表。行ごとに調べ直さないよう、残しておく。 */
let joinedTable = { text: null };

/** `from` から始まる行の `column` 番目のセルが、ほかのセルとつながっている。 */
function isJoined(text, from, column) {
  if (joinedTable.text !== text || !joinedTable.places.has(from)) {
    let line = rawAt(text, from);
    while (line.from) {
      const above = rawAt(text, line.from - 1);
      if (!isTableRow(above.raw)) break;
      line = above;
    }
    const places = new Map();
    const rows = [];
    let head = 0;
    for (; isTableRow(line.raw); line = rawAt(text, line.to + 1)) {
      if (isRuleRow(text, line.from)) head = rows.length;
      else {
        places.set(line.from, rows.length);
        rows.push(cellsOf(line.raw));
      }
      if (line.to === text.length) break;
    }
    joinedTable = { text, places, ...joinCells(rows, head) };
  }
  const { places, grid, spans } = joinedTable;
  const row = places.get(from);
  const [top, left] = spans.get(grid[row][column]);
  return top !== row || left !== column;
}

/** つないだセルが同じ中身を指す升目と、セルごとの範囲（上、左、下、右の番号）にする。 */
function joinCells(rows, head, columns = Math.max(...rows.map((row) => row.length))) {
  const grid = [];
  rows.forEach((row, r) => {
    grid.push([]);
    for (let c = 0; c < columns; c++) {
      const raw = row[c] ?? ' ';
      const from = raw.trim() === '<' ? grid[r][c - 1] : raw.trim() === '^' && r !== head ? grid[r - 1]?.[c] : null;
      grid[r].push(from ?? { raw });
    }
  });
  const spans = spansOf(grid);
  const counts = new Map();
  for (const cell of grid.flat()) counts.set(cell, (counts.get(cell) ?? 0) + 1);
  // 長方形にならない結合は、紙面と同じように、つながない。
  const broken = new Set([...spans].filter(([cell, [top, left, bottom, right]]) => (bottom - top + 1) * (right - left + 1) !== counts.get(cell)).map(([cell]) => cell));
  if (!broken.size) return { grid, spans };
  const kept = grid.map((row, r) => row.map((cell, c) => (broken.has(cell) ? { raw: rows[r][c] ?? ' ' } : cell)));
  return { grid: kept, spans: spansOf(kept) };
}

/** セルごとの、上、左、下、右の番号。下と右の番号も範囲に含む。 */
function spansOf(grid) {
  const spans = new Map();
  grid.forEach((row, r) => row.forEach((cell, c) => {
    const span = spans.get(cell);
    if (!span) return spans.set(cell, [r, c, r, c]);
    span[1] = Math.min(span[1], c);
    span[2] = r;
    span[3] = Math.max(span[3], c);
  }));
  return spans;
}

const isPlain = ({ line }) => !['table', 'rule', 'image', 'chart', 'box'].includes(line.kind);

function blockAt(text, at) {
  const { blocks } = lineAt(text, at);
  return blocks.find(({ to }) => at <= to) ?? blocks.at(-1);
}

function charsOf(text, block) {
  const raw = text.slice(block.from, block.to);
  if (block.line.kind !== 'table') return readInline(raw, block.from);
  if (raw[0] === '\\' && isJoin(raw.slice(1))) return [{ c: raw[1], start: block.from, end: block.to }];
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
  for (const { frames, boxes, tables } of sheet.pages) {
    for (const frame of [...frames, ...boxes]) [frame[0], frame[1]] = [starts(frame[0]), ends(frame[1])];
    for (const table of tables) table[0] = starts(table[0]);
  }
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
  const seen = new Set();
  sheet.pages.forEach((page, index) => {
    const list = [];
    for (let i = 0; i < page.spots.length; i += 6) {
      const [start, end, x, y, width, height] = page.spots.slice(i, i + 6);
      const [along, length, across, size] = sheet.vertical ? [y, height, x + width / 2, width] : [x, width, y + height / 2, height];
      // 同じ行の文字は、大きさが違っても、縦書きでは中央が、横書きでは下の線がそろう。
      const level = sheet.vertical ? across : across + size * 0.38;
      list.push({ start, end, page: index, along, length, across, size, level });
    }
    list.sort((a, b) => a.start - b.start);
    // 次のページで繰り返す表の見出しは、押せるように行には加え、カーソルの場所を引く並びには入れない。
    const repeated = (spot) => seen.has(spot.start);
    for (const spot of list) {
      const row = rows.at(-1);
      const last = row?.spots.at(-1);
      if (last && last.page === index && Math.abs(last.level - spot.level) < spot.size * 0.6 && spot.along > last.along - 1 && row.repeated === repeated(spot) && !apart(last.end, spot.start, located)) {
        row.spots.push(spot);
        row.least = Math.min(row.least, spot.size);
        // 押した行を探すときは、いちばん大きな文字の範囲を使う。
        if (spot.size > row.size) [row.across, row.size] = [spot.across, spot.size];
      } else rows.push({ page: index, across: spot.across, size: spot.size, least: spot.size, level: spot.level, repeated: repeated(spot), box: page.boxes.find(([start, end]) => start <= spot.start && spot.start <= end) ?? null, spots: [spot] });
      spot.row = rows.length - 1;
    }
    spots.push(...list.filter((spot) => !repeated(spot)));
    for (const { start } of list) seen.add(start);
  });
  // 枠は、原稿で書いた順とは違うページにも置ける。
  spots.sort((a, b) => a.start - b.start);
  followText();
}

/** 間に段落かセルの境目がある。 */
function apart(from, to, text = $('text').value) {
  const between = text.slice(from, to);
  if (between.includes('\n') || between.includes('![')) return true;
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
/** 紙面ではなく、原稿の欄で編集している。 */
let source = false;
/** 最後に指で触れた。 */
let touched = false;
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
  keyboardFor(true);
  $('text').setSelectionRange(Math.min(anchor, focus), Math.max(anchor, focus), focus < anchor ? 'backward' : 'forward');
  // 書きかけの空の行は、カーソルが離れたら閉じる。
  if (sheet?.held !== undefined && !holdsLine(sheet.held)) changed(0);
  // 押した所は見えているので、紙面を送らない。
  showSelection(!options.still);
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
  if (picked) {
    showPicked();
    if (reveal) $('pages').querySelector('.picked')?.scrollIntoView({ block: 'nearest', inline: 'nearest' });
    return;
  }
  const { start, end, focus } = selection();
  showStory(focus);
  showColumns();
  const mark = (from, to, kind) => {
    for (let i = spotAfter(from); i < spots.length && spots[i].start < to;) {
      const first = spots[i];
      let last = first;
      // 間に枠があって行が分かれるところと、文字の大きさが変わるところでは、塗る範囲も分ける。
      while (++i < spots.length && spots[i].row === first.row && spots[i].start < to && spots[i].size === first.size && spots[i].along - last.along - last.length < first.size * 2) last = spots[i];
      const length = Math.max(last.along + last.length - first.along, 1);
      overlay(first.page, kind, box(first, first.along, length, 1.3));
    }
  };
  if (start !== end) mark(start, end, 'selected');
  if (start !== end && touched && !source) for (const at of [start, end]) showEnd(at);
  if (composing) mark(...composing.range, 'composing');
  const found = caretSpot(focus);
  if (!found) return;
  const caret = overlay(found.spot.page, `caret${start === end ? '' : ' quiet'}`, box(found.spot, found.along, 0, 1.2));
  if (reveal) caret.scrollIntoView(reveal === 'center' ? { block: 'center', inline: 'center' } : { block: 'nearest', inline: 'nearest' });
  typing.style.writingMode = sheet.vertical ? 'vertical-rl' : 'horizontal-tb';
  placeTyping();
}

/** 指で選ぶ範囲を変えるための、選んだ文字の端のつまみ。 */
function showEnd(at) {
  const { start, end } = selection();
  const spot = at === start ? spots[spotAfter(start)] : spots[spotAfter(end) - 1];
  if (!spot) return;
  const along = at === start ? spot.along : spot.along + spot.length;
  const side = spot.across + (at === start ? -1 : 1) * spot.size * (sheet.vertical ? -0.9 : 0.9);
  const handle = overlay(spot.page, 'selection-end', sheet.vertical ? [side, along, 0, 0] : [along, side, 0, 0]);
  handle.addEventListener('pointerdown', (event) => {
    const fixed = at === start ? end : start;
    const [fromX, fromY] = [event.clientX, event.clientY];
    const { left, top } = handle.getBoundingClientRect();
    // つまみは文字の外にあるので、文字の上を指しているとみなす。
    const inner = (spot.across - side) * $('pages').firstChild.clientWidth / sheet.width;
    const [dx, dy] = [left - fromX + (sheet.vertical ? inner : 0), top - fromY + (sheet.vertical ? 0 : inner)];
    follow(event, (move) => {
      const point = { clientX: move.clientX + dx, clientY: move.clientY + dy };
      const page = document.elementFromPoint(point.clientX, point.clientY)?.closest?.('.page');
      const found = page && hit(Number(page.dataset.index), ...toPoints(point, page));
      if (found && found.at !== fixed) select(fixed, found.at, found);
    }, () => showSelection());
  });
}

/** 変換の候補がカーソルの近くに出るよう、入力を受け取る欄を、カーソルか選んだ枠に重ねる。 */
function placeTyping() {
  const mark = $('pages').querySelector('.caret, .picked');
  if (!mark) return;
  const { left, top } = mark.getBoundingClientRect();
  Object.assign(typing.style, { left: `${left}px`, top: `${top}px` });
}

/** 紙面の位置（pt）に最も近い文字の前後に、カーソルを置く位置を求める。 */
function hit(page, x, y) {
  const inside = boxUnder(page, x, y);
  const [along, across] = sheet.vertical ? [y, x] : [x, y];
  let best = null;
  for (const row of rows) {
    if (row.page !== page || row.box !== inside) continue;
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
  // 取り消しと同じように、原稿の欄でも変えたところを見せる。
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
  const lines = first && last ? lineRange(text, first.line, last.line) : [];
  if (!first || !last) {
    const line = lineAt(text, last ? start : end);
    // 囲みの終わりの行は紙面に出ないので、手前までを消す。
    if (line.kind !== 'boxend') return applyEdit(start, end, '', start);
    if (line.from <= start) return;
    select(start, line.from - 1);
    return erase();
  }
  // 囲みの始まりと終わりは、両方を含むときだけ消す。
  const whole = (line) => {
    const box = boxAt(text, line.from);
    return box.from > first.line.from && box.to < last.line.from;
  };
  const cutsBox = lines.some((line) => ['box', 'boxend'].includes(line.kind) && !whole(line));
  const [head, tail] = [charsOf(text, first), charsOf(text, last)];
  const [from, to] = [indexIn(head, start), indexIn(tail, end)];
  if (first.from === last.from) return rewrite(first, [...head.slice(0, from), ...head.slice(to)], from);
  if (isPlain(first) && isPlain(last) && !cutsBox) return rewrite({ ...first, to: last.to }, [...head.slice(0, from), ...tail.slice(to)], from);
  // 表や画像にまたがるときは、一部だけを選んだ表の枠を残して、中の文字を消す。
  const covered = ({ blocks }) => blocks.every((block) => block.from >= start && block.to <= end);
  const keeps = (line) => {
    if (['box', 'boxend'].includes(line.kind)) return !whole(line);
    if (line.kind === 'data') return [first, last].some((block) => block.line.from === chartAt(text, line.from).from);
    if (!['table', 'rule'].includes(line.kind)) return line.from === first.line.from || line.from === last.line.from;
    const table = tableLines(text, line);
    const inside = [first, last].every((block) => table.some(({ from }) => from === block.line.from));
    return inside || !table.filter(({ kind }) => kind === 'table').every(covered);
  };
  const rest = lines.filter(keeps).map((line) => {
    if (!line.blocks.length) return line.raw;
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

const STYLES = ['bold', 'color', 'dots', 'size', 'font', 'link'];
/** 次に打つ文字の書式。文字を選ばずに「太字」を押したときに決まる。 */
let pending = null;

/** `at` で打つ文字に、前の文字の書式を付ける。書式の終わりの記号を過ぎていれば付けない。 */
function styleAt(text, at, chars, index) {
  const [before, after] = [chars[index - 1], chars[index]];
  const outside = before && /\*\*|\}|\)|》》/.test(text.slice(before.end, at));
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

/** 改ページや囲みの終わりのように、文字を書けない行では、次に空の行を作る。 */
function openLine() {
  const line = lineAt($('text').value, $('text').selectionEnd);
  if (['mark', 'boxend'].includes(line.kind)) applyEdit(line.to, line.to, '\n', line.to + 1);
}

function insert(string) {
  if (picked) return;
  eraseToReplace();
  openLine();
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
  if (line.kind === 'box') {
    // 題名の後の文字は、囲みの最初の段落に移す。
    const chars = charsOf(text, block);
    const [head, tail] = splitAt(chars, indexIn(chars, at));
    const rest = head.text + text.slice(block.to, line.to);
    return applyEdit(block.from, line.to, `${rest}\n${tail.text}`, block.from + rest.length + 1 + tail.at(0));
  }
  if (!isPlain(block)) return;
  const chars = charsOf(text, block);
  const index = indexIn(chars, at);
  const list = ['bullet', 'number', 'quote'].includes(line.kind);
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
  // 本文から囲みに向けて消すときは、囲みを選ぶ。囲みの中からは、外の段落とつなげない。
  if (other.kind === (direction < 0 ? 'boxend' : 'box')) return pick(boxAt(text, other.from).from);
  if (other.kind === 'boxend') return;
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

/** 選んだ文字か、次に打つ文字の書式。選んだ文字の中で違うものは含めない。 */
function styleNow() {
  const { start, end } = selection();
  if (start !== end) {
    const [first, ...rest] = selectedBlocks().flatMap(({ chars, range }) => chars.slice(...range));
    return Object.fromEntries(STYLES.filter((name) => first && rest.every((char) => char[name] === first[name])).map((name) => [name, first[name]]));
  }
  const text = $('text').value;
  const block = blockAt(text, start);
  if (!block) return {};
  const chars = charsOf(text, block);
  return styleAt(text, start, chars, indexIn(chars, start));
}

const toggleBold = () => setStyle({ bold: !styleNow().bold || undefined });

/** カーソルのあるリンクの範囲。 */
function linkAt() {
  const { start } = selection();
  const text = $('text').value;
  const block = blockAt(text, start);
  if (!block) return null;
  const chars = charsOf(text, block);
  let from = indexIn(chars, start);
  const { link } = styleAt(text, start, chars, from);
  if (!link) return null;
  let to = from;
  while (chars[from - 1]?.link === link) from--;
  while (chars[to]?.link === link) to++;
  return [from, to].map((index) => placeIn(text, block, chars, index));
}

/** 欄に書いた URL を、原稿に書ける形にする。使えない URL では null を返す。 */
function readUrl(value) {
  let url = value.trim().replace(/[()|\s]/g, encodeMark);
  if (/^[^\s@/:]+@[^\s@/]+\.[^\s@/]+$/.test(url)) url = `mailto:${url}`;
  else if (!/^[a-z][a-z\d+.-]*:(?!\d)/i.test(url)) url = `https://${url}`;
  return url.length <= 2000 && LINK.test(url) ? url : null;
}

const encodeMark = (c) => (c.charCodeAt(0) < 128 ? `%${c.charCodeAt(0).toString(16).toUpperCase().padStart(2, '0')}` : encodeURIComponent(c));

function setLink(value) {
  const link = value.trim() ? readUrl(value) : undefined;
  if (link === null) {
    linkNote('リンクには、https:// か http:// で始まる URL か、メールアドレスを入れてください。', true);
    return false;
  }
  const { start, end } = selection();
  if (start === end) {
    const range = linkAt();
    if (!range) return true;
    select(...range);
  }
  setStyle({ link });
  return true;
}

function setStyle(style) {
  // 原稿の欄に打つ文字には書式を引き継げないので、カーソルのある語を変える。
  if (source && $('text').selectionStart === $('text').selectionEnd) selectAround($('text').selectionStart);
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
    const prefix = { text: '', h1: '# ', h2: '## ', h3: '### ', bullet: `${space}- `, number: `${space}${++number}. `, quote: '> ' }[kind];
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

/** カーソルのあるセルの下にある、同じ列を占めるセル。 */
function cellBelow() {
  const { found, table: { grid, spans }, span: [, left, bottom] } = gridAt();
  const lines = found.lines.filter(({ kind }) => kind === 'table');
  for (const row of grid.slice(bottom + 1)) {
    const [top, first] = spans.get(row[left]);
    const block = lines[top].blocks.find(({ column }) => column === first);
    if (block) return block;
  }
  return null;
}

/** 隣のセルに移る。最後のセルから先に進むと、行を足す。 */
function moveCell(step, by = 'cell') {
  const { block, lines } = tableAt();
  const cells = lines.filter(({ kind }) => kind === 'table').flatMap(({ blocks }) => blocks);
  const index = cells.findIndex(({ from }) => from === block.from);
  const target = by === 'cell' ? cells[index + step] : cellBelow();
  if (target) return toCell(target);
  if (step < 0) return;
  if (by === 'cell') return changeTable('row-add', 0);
  // 表の最後の行で改行したら、表の次の行に出る。
  const { to } = lines.at(-1);
  applyEdit(to, to, '\n', to + 1);
}

/** 表を、つないだセルが同じ中身を指す升目にする。`head` は見出しの行の数。 */
function readTable(lines) {
  const at = lines.findIndex(({ kind }) => kind === 'rule');
  const head = Math.max(at, 0);
  const cells = lines.filter(({ kind }) => kind === 'table').map(({ raw }) => cellsOf(raw));
  const columns = Math.max(...cells.map((row) => row.length), at < 0 ? 0 : cellsOf(lines[at].raw).length);
  const rule = at < 0 ? null : readRule(lines[at].raw);
  while (rule && rule.length < columns) rule.push({ mark: '---', width: null });
  return { head, rule, ...joinCells(cells, head, columns) };
}

const cellsIn = (grid, [top, left, bottom, right]) => grid.slice(top, bottom + 1).flatMap((row) => row.slice(left, right + 1));

/** 升目を原稿に書き、`focus` のセルにカーソルを移す。 */
function writeTable({ lines }, { head, rule, grid }, focus) {
  const seen = new Set();
  let at = [0, 0];
  const written = grid.map((row, r) => row.map((cell, c) => {
    if (seen.has(cell)) return c && row[c - 1] === cell ? ' < ' : ' ^ ';
    seen.add(cell);
    if (cell === focus) at = [r, c];
    // 記号と同じ文字だけのセルは、つなぐ記号と読み違えないようにする。
    return isJoin(cell.raw.trim()) ? ` \\${cell.raw.trim()} ` : cell.raw;
  }));
  const texts = written.map((row) => `|${row.join('|')}|`);
  if (rule) {
    texts.splice(head, 0, `|${rule.map(({ mark, width }) => (width ? `${mark} ${width}%` : mark)).join('|')}|`);
    if (at[0] >= head) at[0]++;
  }
  const [from, to] = [lines[0].from, lines.at(-1).to];
  const start = from + texts.slice(0, at[0]).reduce((sum, line) => sum + line.length + 1, 0);
  applyEdit(from, to, texts.join('\n'), start);
  const { blocks } = lineAt($('text').value, start);
  toCell(blocks.find(({ column }) => column === at[1]) ?? blocks[0]);
}

/** カーソルのある表の升目と、そのセル。 */
function gridAt() {
  const found = tableAt();
  if (!found) return null;
  const table = readTable(found.lines);
  const row = found.lines.slice(0, found.row).filter(({ kind }) => kind === 'table').length;
  const cell = table.grid[row][found.block.column];
  return { found, table, cell, span: table.spans.get(cell) };
}

/** 次の列か行のセルとつないだときの範囲。つなげなければ null を返す。 */
function joinedSpan({ head, grid, spans }, span, by) {
  const wide = [...span];
  wide[by === 'column' ? 3 : 2]++;
  if (wide[3] >= grid[0].length || wide[2] >= grid.length) return null;
  // 途中で切れるセルがなくなるまで広げる。
  for (let before = ''; before !== wide.join();) {
    before = wide.join();
    for (const cell of new Set(cellsIn(grid, wide))) {
      const [top, left, bottom, right] = spans.get(cell);
      [wide[0], wide[1], wide[2], wide[3]] = [Math.min(wide[0], top), Math.min(wide[1], left), Math.max(wide[2], bottom), Math.max(wide[3], right)];
    }
  }
  return wide[0] < head && wide[2] >= head ? null : wide;
}

function fillSpan(grid, [top, left, bottom, right], make) {
  for (let r = top; r <= bottom; r++) for (let c = left; c <= right; c++) grid[r][c] = make(r, c);
}

function changeTable(action, column) {
  const at = gridAt();
  if (!at) return;
  const { found, table, span } = at;
  let { cell } = at;
  const { grid, rule } = table;
  const [top, left, bottom, right] = span;
  column ??= left;
  const blank = () => ({ raw: '  ' });
  if (action === 'row-add') {
    // 上下のセルがつながっているところでは、足した行のセルもつなぐ。
    const next = bottom + 1 === table.head ? null : grid[bottom + 1];
    grid.splice(bottom + 1, 0, grid[bottom].map((cell, c) => (next?.[c] === cell ? cell : blank())));
    if (bottom + 1 < table.head) table.head++;
    cell = grid[bottom + 1][column];
  } else if (action === 'column-add') {
    for (const row of grid) row.splice(right + 1, 0, row[right + 1] === row[right] ? row[right] : blank());
    rule?.splice(right + 1, 0, { mark: '---', width: null });
    cell = grid[top][right + 1];
  } else if (action === 'row-remove') {
    grid.splice(top, 1);
    if (top < table.head) table.head--;
    cell = grid[Math.min(top, grid.length - 1)]?.[left];
  } else if (action === 'column-remove') {
    for (const row of grid) row.splice(left, 1);
    rule?.splice(left, 1);
    cell = grid[top][Math.min(left, grid[top].length - 1)];
  } else if (action === 'split') {
    fillSpan(grid, span, (r, c) => (r === top && c === left ? cell : blank()));
  } else {
    const wide = joinedSpan(table, span, action === 'join-column' ? 'column' : 'row');
    if (!wide) return;
    const texts = [...new Set(cellsIn(grid, wide))].map(({ raw }) => raw.trim().replace(MARK_TEXT, '$1')).filter(Boolean);
    cell = { raw: ` ${texts.join(' ')} ` };
    fillSpan(grid, wide, () => cell);
  }
  if (cell) return writeTable(found, table, cell);
  const [from, to] = [found.lines[0].from, found.lines.at(-1).to];
  applyEdit(from, Math.min(to + 1, $('text').value.length), '', from);
}

/** 列の幅を、本文の幅に対する割合で決める。null にすると、内容に合わせる。 */
function setColumns(change) {
  const { found, table, cell } = gridAt();
  table.rule ??= table.grid[0].map(() => ({ mark: '---', width: null }));
  table.rule.forEach((column, i) => { column.width = change(column.width, i); });
  writeTable(found, table, cell);
}

/** カーソルのある表の列の境に、つかんで動かせる印を付ける。 */
function showColumns() {
  const lines = tableAt()?.lines;
  if (!lines) return;
  sheet.pages.forEach(({ tables }, page) => {
    // 長い表は、一つのページでもいくつかのまとまりに分かれている。
    for (const table of tables.filter(([start]) => start === lines[0].from)) {
      const [, [left, top, width, height], edges] = table;
      edges.forEach((edge, index) => {
        if (!index) return;
        const rect = sheet.vertical ? [left, top + edge, width, 0] : [left + edge, top, 0, height];
        const line = overlay(page, `column-edge${sheet.vertical ? ' down' : ''}`, rect);
        line.title = '列の幅を変える';
        line.addEventListener('pointerdown', (event) => {
          if (!event.button) moveColumn(event, line, page, table, index);
        });
      });
    }
  });
}

function moveColumn(event, line, page, [, [left, top], edges, full], index) {
  const begin = sheet.vertical ? top : left;
  const share = (edge) => Math.round(edge / full * 100);
  const shares = edges.map(share);
  const last = index === edges.length - 1;
  // どちらの列にも、一字は入る幅を残す。
  const [low, high] = [shares[index - 1] + 3, last ? 100 : shares[index + 1] - 3];
  let to = null;
  follow(event, (move) => {
    const at = toPoints(move, $('pages').children[page])[sheet.vertical ? 1 : 0] - begin;
    to = Math.min(Math.max(share(at), low), high);
    line.style[sheet.vertical ? 'top' : 'left'] = `${(begin + to * full / 100) / (sheet.vertical ? sheet.height : sheet.width) * 100}%`;
  }, (done) => {
    if (!done || to === null || low > high) return showSelection();
    shares[index] = to;
    setColumns((_, i) => shares[i + 1] - shares[i]);
  });
}

// ---- 画像

function pick(start) {
  picked = { start };
  keyboardFor(false);
  showSelection();
}

/** 選んだ画像の、紙面での場所と原稿の記述。 */
function pickedFrame() {
  for (const [page, { frames, boxes }] of sheet.pages.entries()) {
    for (const box of boxes) {
      const [start, end, rect, story, troubles] = box;
      // 写真の枠には説明も含むので、写真だけの場所を添える。
      if (start === picked.start) return { page, start, end, rect, troubles, box, story, photo: frames.find(([at]) => at === start)?.[2] };
    }
    for (const [start, end, rect, full, troubles] of frames) if (start === picked.start) return { page, start, end, rect, full, troubles, chart: Boolean(troubles) };
  }
  return null;
}

function showPicked() {
  const frame = pickedFrame();
  if (!frame) return;
  const element = overlay(frame.page, `picked${frame.box ? ' free' : ''}`, frame.rect);
  placeTyping();
  if (frame.box) element.addEventListener('pointerdown', (event) => event.button || moveFrame(event, frame));
  for (const corner of ['nw', 'ne', 'sw', 'se']) {
    const handle = document.createElement('i');
    handle.className = corner;
    handle.addEventListener('pointerdown', (event) => (frame.box ? resizeFrame(event, corner, frame) : resizeImage(event, handle, element, frame)));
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

/** 選んだ画像の、記述の全体、説明、名前、幅。 */
function readImageMark({ start, end }) {
  const [whole, caption, name, inside] = [...$('text').value.slice(start, end).matchAll(IMAGE)][0] ?? [];
  const width = inside && readWords(inside)?.findLast(({ key, value }) => key === 'width' && /^[\d.]+%$/.test(value))?.value.slice(0, -1);
  return [whole, caption, name, width, inside];
}
const widthMark = (frame) => (frame.chart ? rawAt($('text').value, frame.start).raw.match(CHART_WIDTH)?.[1] : readImageMark(frame)[3]);
const imageWidth = (frame) => clampWidth(widthMark(frame) ?? frame.rect[2] / frame.full * 100);
const clampWidth = (percent) => Math.min(100, Math.max(5, Math.round(percent)));

function changeImage({ width, caption }) {
  const frame = picked && pickedFrame();
  const [whole, oldCaption, name, , inside] = frame ? readImageMark(frame) : [];
  if (!whole) return;
  const mark = width ? setWords(inside ? readWords(inside) : [], { width: `${width}%` }) : inside;
  const written = `![${(caption ?? oldCaption).replaceAll('](', '］（')}](${name})${mark ? `{${mark}}` : ''}`;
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
  if (!frame?.chart && !frame?.story) return removeImage();
  const text = $('text').value;
  const { from, to } = frame.story ? boxAt(text, frame.start) : chartAt(text, frame.start);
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

// ---- 紙面の好きな場所に置いた枠

const contains = ([left, top, width, height], x, y) => x >= left && x <= left + width && y >= top && y <= top + height;
/** 紙面のその位置で、いちばん上にある枠。 */
const boxUnder = (page, x, y) => sheet.pages[page].boxes.findLast(([, , rect]) => contains(rect, x, y)) ?? null;
/** 画面での長さを、紙面の長さ（pt）に直す。 */
const onPaper = (pixels) => pixels * sheet.width / $('pages').firstChild.clientWidth;

/** 囲みの縁を押している。縁より内側では、中の文章を編集する。 */
function isEdge([, , [left, top, width, height]], x, y) {
  const edge = Math.min(onPaper(7), width / 5, height / 5);
  return !contains([left + edge, top + edge, width - edge * 2, height - edge * 2], x, y);
}

function isPhotoAt(page, [start, , , story], x, y) {
  return !story && sheet.pages[page].frames.some(([at, , rect]) => at === start && contains(rect, x, y));
}

/** 写真の上に重ねた、表紙の文字を押している。 */
function onCoverText(index, x, y) {
  if (index || !form.elements.cover.checked) return false;
  const { glyphs, boxes } = sheet.pages[0];
  if (boxes.some(([, , rect, story]) => story && contains(rect, x, y))) return false;
  for (let i = 0; i < glyphs.length; i += 6) {
    const size = glyphs[i + 4];
    if (Math.abs(glyphs[i + 2] - x) < size && Math.abs(glyphs[i + 3] - y) < size) return true;
  }
  return false;
}

/** カーソルのある囲みの範囲を示し、つかんで動かせる印を付ける。 */
function showStory(at) {
  for (const [page, { boxes }] of sheet.pages.entries()) {
    const box = boxes.find(([start, end, , story]) => story && start <= at && at <= end);
    if (!box) continue;
    const element = overlay(page, 'story', box[2]);
    const grip = document.createElement('i');
    grip.className = 'grip';
    grip.title = '囲みを動かす';
    grip.addEventListener('pointerdown', (event) => {
      if (event.button) return;
      const from = toPoints(event, $('pages').children[page]);
      pick(box[0]);
      moveFrame(event, pickedFrame(), from);
    });
    element.append(grip);
  }
}

/** 名前ごとの値を変える。null にすると、その記述を除く。 */
function setWords(words, changes) {
  let list = [...words];
  if (list.some(({ key }) => key === 'full') && ['x', 'y', 'width', 'height'].some((key) => key in changes)) {
    // 「全面」の一部だけを変えるときは、同じ意味の記述に分ける。
    list = list.flatMap((word) => (word.key !== 'full' ? [word] : [['x', '左端'], ['y', '上端'], ['width', '用紙'], ['height', '用紙']].map(([key, value]) => ({ key, word: `${key}=${value}` }))));
  }
  for (const [key, value] of Object.entries(changes)) {
    const index = list.findIndex((word) => word.key === key);
    list = list.filter((word, i) => word.key !== key || (value !== null && i === index));
    if (value === null) continue;
    const word = { key, word: value === true ? '全面' : `${key}=${value}` };
    if (index < 0) list.push(word); else list[index] = word;
  }
  return list.map(({ word }) => word).join(' ');
}

/** 選んだ枠の置き方の記述と、原稿の中の場所。 */
function frameMark({ start, story }) {
  const { from, raw } = rawAt($('text').value, start);
  if (story) {
    const mark = boxWords(raw);
    return { ...mark, from: from + mark.from, to: from + mark.to };
  }
  const { index, 0: whole, 3: inside } = [...raw.slice(start - from).matchAll(IMAGE)][0];
  const to = start + index + whole.length;
  return inside === undefined ? { from: to, to, words: [] } : { from: to - inside.length - 2, to, words: readWords(inside) ?? [] };
}

function changeFrame(changes) {
  const frame = picked && pickedFrame();
  if (!frame) return;
  const { from, to, words } = frameMark(frame);
  if (changes.full) for (const key of ['x', 'y', 'width', 'height']) changes[key] = null;
  // 全面の記述を分けないよう、先に除く。
  const written = setWords(changes.full ? words.filter(({ key }) => key !== 'full') : words, changes);
  const added = written && `{${written}}`;
  if (added === $('text').value.slice(from, to)) return;
  applyEdit(from, to, added, frame.start);
  pick(frame.start);
}

const PLACES = { x: ['左', '中央', '右', '左端', '右端'], y: ['上', '中央', '下', '上端', '下端'] };
const PLACE_NAMES = { left: '左', center: '中央', right: '右', 'left-edge': '左端', 'right-edge': '右端', top: '上', bottom: '下', 'top-edge': '上端', 'bottom-edge': '下端' };

/** 枠を端か中央にそろえたときの、左か上の位置。 */
function alignments(page, axis, size) {
  const area = sheet.area[page];
  const [begin, inner, paper] = axis === 'x' ? [area[0], area[2], sheet.width] : [area[1], area[3], sheet.height];
  return [begin, begin + (inner - size) / 2, begin + inner - size, 0, paper - size];
}

/** 左か上の位置を、記述に直す。`near` より近ければ、端か中央にそろえる。 */
function toPlace(page, axis, at, size, near) {
  const all = alignments(page, axis, size);
  const best = all.reduce((best, value, i) => (Math.abs(value - at) < Math.abs(all[best] - at) - 0.01 ? i : best), 0);
  if (Math.abs(all[best] - at) <= near) return { word: PLACES[axis][best], at: all[best] };
  const area = sheet.area[page];
  const [begin, inner] = axis === 'x' ? [area[0], area[2]] : [area[1], area[3]];
  return { word: `${Math.round((at - begin) / inner * 1000) / 10}%`, at };
}

/** 枠を置けるページの、`page` に書く値。目次や表紙の裏には置けない。 */
function pageWord(index) {
  if (index === 0 && form.elements.cover.checked) return '表紙';
  return index >= sheet.first ? `${sheet.pages[index].number}` : null;
}

/** 押している間の動きを追う。離すと `finish` を呼ぶ。 */
function follow(event, change, finish) {
  event.preventDefault();
  event.stopPropagation();
  const moved = (move) => {
    if (move.pointerId !== undefined && event.pointerId !== undefined && move.pointerId !== event.pointerId) return;
    change(move);
  };
  const end = (up) => {
    removeEventListener('pointermove', moved);
    removeEventListener('pointerup', end);
    removeEventListener('pointercancel', end);
    finish(up.type === 'pointerup');
  };
  addEventListener('pointermove', moved);
  addEventListener('pointerup', end);
  addEventListener('pointercancel', end);
}

/** 近くにあれば、端か中央にそろえる距離（画面のピクセル）。 */
const SNAP = 7;

/** `from` は、つかんだところの、紙面での位置。 */
function moveFrame(event, frame, from) {
  if (!frame) return;
  const pages = $('pages');
  const [x, y] = from ?? toPoints(event, pages.children[frame.page]);
  const [left, top, width, height] = frame.rect;
  const start = [event.clientX, event.clientY];
  let shown = null;
  let to = null;
  follow(event, (move) => {
    if (!to && Math.hypot(move.clientX - start[0], move.clientY - start[1]) < 4) return;
    const under = document.elementFromPoint(move.clientX, move.clientY)?.closest?.('.page');
    let page = under ? Number(under.dataset.index) : to?.page ?? frame.page;
    if (!pageWord(page)) page = to?.page ?? frame.page;
    const at = toPoints(move, pages.children[page]);
    const inside = (value, size, whole) => Math.min(Math.max(value, Math.min(0, whole - size)), Math.max(0, whole - size));
    const across = toPlace(page, 'x', inside(left + at[0] - x, width, sheet.width), width, onPaper(SNAP));
    const down = toPlace(page, 'y', inside(top + at[1] - y, height, sheet.height), height, onPaper(SNAP));
    to = { page, across, down };
    shown?.remove();
    shown = overlay(page, 'moving', [across.at, down.at, width, height]);
    // 一覧の端まで動かしたら、隣のページを出す。
    const view = pages.getBoundingClientRect();
    if (move.clientY > view.bottom - 30) pages.scrollBy(0, 24);
    else if (move.clientY < view.top + 30) pages.scrollBy(0, -24);
  }, (done) => {
    shown?.remove();
    if (!to) {
      // 選んである枠を押しただけなら、その下の文字を編集する。
      if (done && ((frame.story && !isEdge(frame.box, x, y)) || onCoverText(frame.page, x, y))) {
        picked = null;
        press({ clientX: event.clientX, clientY: event.clientY }, pages.children[frame.page], false);
      }
      return;
    }
    if (done) placeFrame(frame, to);
  });
}

function placeFrame(frame, { page, across, down }) {
  picked = { start: frame.start };
  const { box } = frame;
  // 続けて動かせるよう、組み直す前に場所を変えておく。
  if (page === frame.page) box[2] = [across.at, down.at, box[2][2], box[2][3]];
  changeFrame({ x: across.word, y: down.word, ...(page === frame.page ? {} : { page: pageWord(page) }) });
}

/** 矢印のキーで、紙面の 1% ずつ動かす。 */
function nudge(frame, dx, dy) {
  const [left, top, width, height] = frame.rect;
  const area = sheet.area[frame.page];
  const place = (axis, at, size, step, inner) => (step ? toPlace(frame.page, axis, at + step * inner / 100, size, 0.05) : null);
  const across = place('x', left, width, dx, area[2]);
  const down = place('y', top, height, dy, area[3]);
  frame.box[2] = [across?.at ?? left, down?.at ?? top, width, height];
  changeFrame({ ...(across && { x: across.word }), ...(down && { y: down.word }) });
}

function resizeFrame(event, corner, frame) {
  const [left, top, width, height] = frame.rect;
  const [west, north] = [corner.includes('w'), corner.includes('n')];
  const { words } = frameMark(frame);
  const has = (key) => words.some((word) => word.key === key || word.key === 'full');
  const [, , inner, tall] = sheet.area[frame.page];
  // 決めていない側の大きさは中身で決まる。写真は縦横の比を保つ。
  const along = sheet.vertical ? 'height' : 'width';
  const sized = has('width') && has('height') ? ['width', 'height'] : !frame.story && has('height') ? ['height'] : !frame.story ? ['width'] : has(sheet.vertical ? 'width' : 'height') ? ['width', 'height'] : [along];
  const least = onPaper(16);
  let next = null;
  let shown = null;
  follow(event, (move) => {
    const [x, y] = toPoints(move, $('pages').children[frame.page]);
    let wide = Math.max(west ? left + width - x : x - left, least);
    let high = Math.max(north ? top + height - y : y - top, least);
    if (sized.length < 2) {
      const scale = sized[0] === 'width' ? wide / width : high / height;
      if (!frame.story) [wide, high] = [width * scale, height * scale];
      else if (sized[0] === 'width') high = height;
      else wide = width;
    }
    next = [west ? left + width - wide : left, north ? top + height - high : top, wide, high];
    shown?.remove();
    shown = overlay(frame.page, 'moving', next);
  }, (done) => {
    shown?.remove();
    if (!next || !done) return;
    const [x, y, wide, high] = next;
    const percent = (value, whole) => `${Math.max(1, Math.round(value / whole * 1000) / 10)}%`;
    // 写真の大きさには、説明の分を含めない。
    const [, , photoWide, photoHigh] = frame.photo ?? frame.rect;
    const changes = {};
    if (sized.includes('width')) changes.width = percent(frame.story ? wide : wide - (width - photoWide) * (sized.length < 2 ? wide / width : 1), inner);
    if (sized.includes('height')) changes.height = percent(frame.story ? high : high - (height - photoHigh) * (sized.length < 2 ? high / height : 1), tall);
    // 反対側の角を動かさない。
    if (wide !== width) changes.x = toPlace(frame.page, 'x', x, wide, onPaper(2)).word;
    if (high !== height) changes.y = toPlace(frame.page, 'y', y, high, onPaper(2)).word;
    changeFrame(changes);
  });
}

/** 囲みの中の、最初の段落の始まりにカーソルを置く。 */
function enterStory(start) {
  const text = $('text').value;
  const { head, tail } = boxAt(text, start);
  for (let line = lineAt(text, head.to + 1); line.from < tail.from; line = lineAt(text, line.to + 1)) {
    const block = line.blocks[0];
    if (block && isPlain(block)) return select(placeIn(text, block, charsOf(text, block), 0));
  }
  applyEdit(head.to, head.to, '\n', head.to + 1);
}

function renameFrame(name) {
  const frame = picked && pickedFrame();
  if (!frame) return;
  if (!frame.story) return changeImage({ caption: name });
  const [block] = lineAt($('text').value, frame.start).blocks;
  // 題名と置き方の記述を読み違えないよう、間を空ける。
  applyEdit(block.from, block.to, name, frame.start);
  pick(frame.start);
}

/** 写真は本文の中に戻し、囲みは中の文章を残して枠を外す。 */
function returnFrame() {
  const frame = picked && pickedFrame();
  if (!frame) return;
  const text = $('text').value;
  if (!frame.story) {
    const { from, to, words } = frameMark(frame);
    const width = words.find(({ key, value }) => key === 'width' && /^[\d.]+%$/.test(value))?.value;
    applyEdit(from, to, width ? `{width=${width}}` : '', frame.start);
    return pick(frame.start);
  }
  const { from, to, head, tail } = boxAt(text, frame.start);
  const [title] = lineAt(text, from).blocks;
  const name = text.slice(title.from, title.to);
  const lines = [name && `### ${name}`, text.slice(head.to + 1, Math.max(tail.from - 1, head.to + 1))].filter(Boolean).join('\n');
  picked = null;
  applyEdit(from, to, lines, from + (name ? 4 : 0));
}

function showFrameTools(frame) {
  const { words } = frameMark(frame);
  const valueOf = (key) => words.findLast((word) => word.key === key)?.value ?? '';
  const full = words.some(({ key }) => key === 'full');
  const fill = (field, value) => { if (document.activeElement !== field) field.value = value; };
  /** 選択肢にない値は、一時的に選択肢へ加える。 */
  const choose = (field, value, label = value) => {
    for (const option of [...field.options]) if (option.dataset.now) option.remove();
    if (![...field.options].some((option) => option.value === value)) {
      const option = new Option(label, value);
      option.dataset.now = 'true';
      field.add(option);
    }
    field.value = value;
  };
  $('frame-name').textContent = frame.story ? '題名' : '説明';
  fill($('frame-caption'), frame.story ? $('text').value.slice(...(({ from, to }) => [from, to])(lineAt($('text').value, frame.start).blocks[0])) : readImageMark(frame)[1] ?? '');
  for (const [axis, usual, edge] of [['x', '右', '左端'], ['y', '上', '上端']]) {
    const value = valueOf(axis) || (full ? edge : usual);
    choose($(`frame-${axis}`), PLACE_NAMES[value] ?? value);
  }
  const [, , width, height] = frame.photo ?? frame.rect;
  const [, , inner, tall] = sheet.area[frame.page];
  fill($('frame-width'), Math.round(width / inner * 100));
  fill($('frame-height'), full || valueOf('height') ? Math.round(height / tall * 100) : '');
  const pages = [new Option('文章と同じ', '')];
  sheet.pages.forEach((_, index) => {
    const word = pageWord(index);
    if (word) pages.push(new Option(word === '表紙' ? word : `${word} ページ`, word));
  });
  $('frame-page').replaceChildren(...pages);
  const page = valueOf('page');
  choose($('frame-page'), page === 'cover' ? '表紙' : page, `${page} ページ`);
  choose($('frame-background'), valueOf('background'));
  choose($('frame-border'), valueOf('border') === 'none' ? 'なし' : valueOf('border'));
  $('frame-return').hidden = !frame.story;
  $('frame-note').textContent = frame.troubles.join('\n');
  $('frame-note').hidden = !frame.troubles.length;
}

/** 選んでいる段落を囲みにできるとき、その範囲。表やグラフは、途中で分けない。 */
function boxable() {
  const text = $('text').value;
  const { start, end } = selection();
  if (!editing || picked || start === end || boxAt(text, end)) return null;
  const ends = [start, end].map((at) => {
    const line = lineAt(text, at);
    const lines = ['table', 'rule'].includes(line.kind) ? tableLines(text, line) : null;
    return chartAt(text, at) ?? { from: lines?.[0].from ?? rawAt(text, at).from, to: lines?.at(-1).to ?? rawAt(text, at).to, table: Boolean(lines) };
  });
  // 表の中の文字を選んだだけのときは、表を囲まない。
  if (ends[0].table && ends[0].from === ends[1].from) return null;
  const whole = [ends[0].from, ends[1].to];
  return lineRange(text, rawAt(text, whole[0]), rawAt(text, whole[1])).some(({ kind }) => ['box', 'boxend', 'mark'].includes(kind)) ? null : whole;
}
$('insert-menu').addEventListener('beforetoggle', () => {
  $('insert-note').hidden = editing || Boolean(leftInView());
  $('add-box-name').textContent = boxable() ? '選んだ段落を囲みにする' : '囲み';
});

/** 新しい囲みの置き方。同じページのほかの枠と重ならない隅を選ぶ。 */
function freeCorner(at) {
  const page = spots[Math.min(spotAfter(at), spots.length - 1)]?.page ?? 0;
  const [left, top, inner, tall] = sheet.area[page] ?? [];
  const taken = sheet.pages[page]?.boxes.map(([, , rect]) => rect) ?? [];
  // 文章の始まりにある題名を、押し下げない順に探す。
  const order = form.elements.direction.value === 'vertical' ? ['左 上', '左 下', '右 下', '右 上'] : ['右 上', '右 下', '左 下', '左 上'];
  const corner = order.map((place) => place.split(' ')).find(([x, y]) => {
    const [from, to] = [left + (x === '右' ? inner * 0.55 : 0), top + (y === '下' ? tall * 0.7 : 0)];
    return !taken.some(([l, t, w, h]) => l < from + inner * 0.45 && l + w > from && t < to + tall * 0.3 && t + h > to);
  }) ?? order[0].split(' ');
  return `{x=${corner[0]} y=${corner[1]}}`;
}

/** 選んだ段落を囲みにする。選んでいなければ、見本の囲みを次の行に入れる。 */
$('add-box').addEventListener('click', () => {
  const text = $('text').value;
  const inside = editing ? boxAt(text, selection().end) : null;
  const whole = boxable();
  const corner = freeCorner(whole?.[0] ?? insertionPoint());
  if (whole) {
    source = false;
    startEditing();
    applyEdit(...whole, `[囲み]${corner}\n${text.slice(...whole)}\n[囲み終わり]`, whole[0]);
    return pick(whole[0]);
  }
  insertObject(`[囲み] 題名${corner}\nここに文章を書きます。\n[囲み終わり]`, inside?.to);
});

/** 編集していないときに、新しい物を入れるところ。今見えている紙面の、真ん中に近い段落の後にする。 */
function placeInView() {
  const view = $('pages').getBoundingClientRect();
  const middle = [view.left + view.width / 2, view.top + view.height / 2];
  let best = null;
  for (const row of broken ? [] : rows) {
    if (row.repeated || row.box) continue;
    const page = $('pages').children[row.page].getBoundingClientRect();
    const scale = page.width / sheet.width;
    const [first, last] = [row.spots[0], row.spots.at(-1)];
    const along = (first.along + last.along + last.length) / 2 * scale;
    const [x, y] = sheet.vertical ? [page.left + row.across * scale, page.top + along] : [page.left + along, page.top + row.across * scale];
    const distance = Math.hypot(x - middle[0], y - middle[1]);
    if (!best || distance < best.distance) best = { distance, at: last.end };
  }
  return best?.at ?? $('text').value.length;
}

/** 編集を終えたときの場所。続けて物を入れると、入れた順に並ぶようにする。 */
let leftAt = null;

/** 編集を終えた場所のページが見えていて、文章も変わっていなければ、そこを返す。 */
function leftInView() {
  if (!leftAt || leftAt.text !== $('text').value || !spots.length) return null;
  const page = $('pages').children[spots[Math.min(spotAfter(leftAt.at), spots.length - 1)].page]?.getBoundingClientRect();
  const view = $('pages').getBoundingClientRect();
  return page && page.bottom > view.top && page.top < view.bottom && page.right > view.left && page.left < view.right ? leftAt : null;
}

/** 新しい物を入れる行の終わり。表やグラフの途中では分けない。 */
function insertionPoint() {
  const text = $('text').value;
  const left = editing ? null : leftInView();
  const at = left ? left.at : !editing ? placeInView() : picked ? picked.start : $('text').selectionEnd;
  const line = lineAt(text, at);
  if (line.kind === 'box' && (left ? left.whole : picked)) return boxAt(text, at).to;
  if (['table', 'rule'].includes(line.kind)) return tableLines(text, line).at(-1).to;
  return chartAt(text, at)?.to ?? line.to;
}

/** 段落の次に新しい物を入れ、紙面でそこを見せて選ぶ。原稿の中の始まりを返す。 */
function insertObject(lines, at = insertionPoint()) {
  const before = $('text').value;
  // 続けて書いた表の行は一つの表になるので、前後の表とは空の行で分ける。
  const isRow = (line) => line.trimStart().startsWith('|');
  const apart = isRow(lines) && isRow(rawAt(before, at).raw) ? '\n' : '';
  const after = at < before.length && isRow(lines.split('\n').at(-1)) && isRow(rawAt(before, at + 1).raw) ? '\n' : '';
  const start = at ? at + 1 + apart.length : 0;
  source = false;
  startEditing();
  applyEdit(at, at, `${at ? '\n' : ''}${apart}${lines}${after}`, start);
  const text = $('text').value;
  const line = lineAt(text, start);
  if (['image', 'chart', 'box'].includes(line.kind)) pick(line.kind === 'image' ? line.blocks[0].image[0] : line.from);
  else if (line.kind === 'table') {
    toCell(line.blocks[0]);
    if (touched || narrow.matches) readable();
  } else {
    // 線や改ページの後は、次の段落に続きを書く。
    if (line.to === text.length) applyEdit(line.to, line.to, '\n', line.to + 1);
    const next = lineAt($('text').value, line.to + 1);
    select(next.blocks[0]?.from ?? next.from);
  }
  return start;
}

$('cover-photo').addEventListener('click', () => $('cover-file').click());
$('cover-file').addEventListener('change', async ({ target }) => {
  const files = [...target.files];
  target.value = '';
  // ページを指定した枠は、原稿のどこに書いてもよい。題名にする最初の見出しより前には置かない。
  await addImages(files, '{page=表紙 全面}', (lines) => insertObject(lines, $('text').value.length));
});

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
  const cells = rows.map(({ raw }) => cellsOf(raw).map((cell) => cell.trim().replace(MARK_TEXT, '$1').replaceAll('\\|', '|')));
  const ruled = cells.length > 1 && Boolean(readRule(rows[1].raw));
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

/** グラフにする表の行。グラフではセルをつなげず、見出しも一行なので、それに合わせる。 */
function plainRows(lines) {
  const { head, rule, grid, spans } = readTable(lines);
  if (head < 2 && [...spans.values()].every(([top, left, bottom, right]) => top === bottom && left === right)) return lines.map(({ raw }) => raw).join('\n');
  const isFirst = (cell, r, c) => spans.get(cell)[0] === r && spans.get(cell)[1] === c;
  const written = grid.map((row, r) => `|${row.map((cell, c) => (r < head || isFirst(cell, r, c) ? cell.raw : '  ')).join('|')}|`);
  if (!rule) return written.join('\n');
  return [...written.slice(Math.max(head - 1, 0), head), `|${rule.map(({ mark }) => mark).join('|')}|`, ...written.slice(head)].join('\n');
}

/** 数値が一つもない列を、項目の名前の列を除いて外す。 */
function numberColumns(rows) {
  const cells = rows.split('\n').map((row) => row.trim().replace(/^\||\|$/g, '').split(/(?<!\\)\|/));
  // 見出しを示す行がない表では、先頭の行も数値とみなす。
  const body = cells[1]?.every((cell) => /^\s*:?-+:?/.test(cell)) ? cells.slice(2) : cells;
  const kept = cells[0].map((_, c) => c === 0 || body.some((row) => isNumber(row[c] ?? '')));
  if (kept.filter(Boolean).length < 2) return rows;
  return cells.map((row) => `|${row.filter((_, c) => kept[c]).join('|')}|`).join('\n');
}

/** グラフを加えて開く。表の中では、その表の数値を写す。それ以外では、見本の数値で始める。 */
$('add-chart').addEventListener('click', () => {
  const text = $('text').value;
  const at = picked ? picked.start : $('text').selectionEnd;
  const line = lineAt(text, at);
  const inside = editing && !chartAt(text, at) && (line.kind === 'table' || line.kind === 'rule');
  const rows = inside ? numberColumns(plainRows(tableLines(text, line))) : '| 項目 | 数 |\n|---|--:|\n| 一つ目 | 30 |\n| 二つ目 | 45 |\n| 三つ目 | 25 |';
  openChart(insertObject(`[棒グラフ]${form.elements.direction.value === 'vertical' ? ' {width=45%}' : ''}\n${rows}`));
  if (inside) toast('表の数値を写してグラフを作りました。元の表も残っています。');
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
  const current = rows[found.spot.row];
  // 縦書きの次の行は左にある。
  const ahead = (row) => (row.level - current.level) * direction * (sheet.vertical ? -1 : 1);
  let best = null;
  for (const row of rows) {
    if (row.repeated || row.page !== found.spot.page || row.box !== current.box || ahead(row) < row.least * 0.6) continue;
    // 横に並ぶ段やセルでは、今の位置を含むほうを選ぶ。
    const offset = along - row.spots[0].along;
    const distance = ahead(row) + (offset < 0 ? -offset * 0.1 : offset * 0.001);
    if (!best || distance < best.distance) best = { row, distance };
  }
  // 段やページの端では、原稿の順で次の行に移る。
  const others = direction > 0 ? rows.slice(found.spot.row + 1) : rows.slice(0, found.spot.row).reverse();
  const isNext = ({ repeated, page, level, least }) => !repeated && (page !== found.spot.page || Math.abs(level - current.level) > least * 0.6);
  // 本文では枠の中に入らず、囲みの中では、端まで来てから外に出る。
  const row = best?.row ?? others.find((row) => isNext(row) && (current.box ? row.box !== current.box : !row.box));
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
  select(placeIn(text, block, chars, from), placeIn(text, block, chars, to), { still: true });
}

// ---- 操作の受け取り

function startEditing() {
  editing = true;
  (source ? $('text') : typing).focus({ preventScroll: true });
}

/** 図を選んだだけでは、スマートフォンの文字のキーボードを出さない。 */
function keyboardFor(text) {
  const mode = text ? '' : 'none';
  if (typing.inputMode === mode) return;
  typing.inputMode = mode;
  // 出し直さないと、キーボードの有無が変わらない。
  if (touched && document.activeElement === typing) {
    typing.blur();
    typing.focus({ preventScroll: true });
  }
}

function stopEditing() {
  if (!editing) return;
  leftAt = { at: picked ? picked.start : $('text').selectionEnd, whole: Boolean(picked), text: $('text').value };
  editing = source = false;
  picked = composing = pending = null;
  if (sheet?.held !== undefined) changed(0);
  showSelection();
}

const toPoints = (event, page) => {
  const { left, top, width, height } = page.getBoundingClientRect();
  return [(event.clientX - left) / width * sheet.width, (event.clientY - top) / height * sheet.height];
};

function press(event, page, extend) {
  source = false;
  const index = Number(page.dataset.index);
  const [x, y] = toPoints(event, page);
  const { frames } = sheet.pages[index];
  const inside = boxUnder(index, x, y);
  if (inside && !onCoverText(index, x, y) && (isPhotoAt(index, inside, x, y) || isEdge(inside, x, y))) {
    keyboardFor(false);
    startEditing();
    pick(inside[0]);
    // 指では、選んでから動かす。
    if (event.type === 'mousedown') moveFrame(event, pickedFrame(), [x, y]);
    return false;
  }
  if (index === 0 && form.elements.cover.checked && !inside?.[3]) {
    // 表紙の文字は設定にあるので、その欄に移る。
    stopEditing();
    editTitle();
    return false;
  }
  const frame = frames.find(([start, , rect]) => contains(rect, x, y) && (inside ? inside[0] < start && start < inside[1] : !sheet.pages[index].boxes.some(([from, to]) => from <= start && start < to)));
  keyboardFor(!frame);
  startEditing();
  if (frame) {
    pick(frame[0]);
    return false;
  }
  const found = hit(index, x, y);
  if (!found && inside?.[3]) enterStory(inside[0]);
  if (!found) return false;
  pending = null;
  select(extend ? selection().anchor : found.at, found.at, { ...found, still: true });
  if (touched) {
    $('toast').hidden = true;
    readable();
  } else offerLarger();
  return true;
}

$('pages').addEventListener('mousedown', (event) => {
  const page = event.target.closest('.page');
  if (!page || !sheet || event.button || event.target.closest('button')) return;
  event.preventDefault();
  // 選んだ枠の上では、pointerdown で動かし始めている。
  if (event.target.closest('.free, .grip')) return;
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
    if (![typing, $('text')].includes(activeElement) && !activeElement.closest(KEEPS) && document.hasFocus()) stopEditing();
  });
}
/** ここを使っている間は、紙面の選択を残す。 */
const KEEPS = '#page-tools, #object, #panel .panel-head, #view, .actions, dialog';
typing.addEventListener('blur', left);
$('text').addEventListener('blur', left);
for (const element of document.querySelectorAll(KEEPS)) element.addEventListener('focusout', () => editing && left());
$('text').addEventListener('focus', () => {
  if (source && editing) return;
  editing = source = true;
  picked = pending = null;
  showSelection();
});
$('text').addEventListener('input', () => { editing = source = true; });
document.addEventListener('selectionchange', () => {
  if (editing && source && document.activeElement === $('text') && !past.converting) showSelection(true);
});
addEventListener('pointerdown', (event) => { touched = event.pointerType === 'touch'; }, true);
// 印は紙面と一緒に動くので、描き直さない。描き直すと、つかんでいる印が消える。
$('pages').addEventListener('scroll', () => { if (editing) placeTyping(); });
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
  openLine();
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
  if (picked && pickedFrame()?.box) {
    const frame = pickedFrame();
    const [dx, dy] = { ArrowLeft: [-1, 0], ArrowRight: [1, 0], ArrowUp: [0, -1], ArrowDown: [0, 1] }[key] ?? [];
    if (dx !== undefined) return done(() => nudge(frame, dx * (shiftKey ? 5 : 1), dy * (shiftKey ? 5 : 1)));
    if (key === 'Enter') return done(() => (frame.story ? enterStory(frame.start) : focusObject($('frame-caption'))));
  } else if (picked) {
    const resize = { ArrowUp: 5, ArrowRight: 5, ArrowDown: -5, ArrowLeft: -5 }[key];
    if (resize) {
      const frame = pickedFrame();
      if (frame) done(() => resizePicked(clampWidth(imageWidth(frame) + resize)));
      return;
    }
    if (key === 'Enter') return done(() => (pickedFrame()?.chart ? openChart(picked.start) : focusObject($('image-caption'))));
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
  // 開いている小窓を閉じるだけのとき。
  if (key === 'Escape' && document.querySelector(':popover-open')) return;
  if (key === 'Escape') {
    const inside = !picked && boxAt($('text').value, $('text').selectionEnd);
    // 囲みの中では、まず囲みを選ぶ。
    return done(() => (inside ? pick(inside.from) : (stopEditing(), typing.blur())));
  }
  if (key === 'Tab' && tableAt()) return done(() => moveCell(shiftKey ? -1 : 1));
  if (command && key.toLowerCase() === 'a') return done(() => select(0, $('text').value.length));
  if (command && key.toLowerCase() === 'b') return done(() => toggleBold());
});

// ---- 道具

const OBJECTS = { table: '表', chart: 'グラフ', image: '画像', story: '囲み' };

function showTools() {
  const active = Boolean(editing && sheet);
  const frame = active && picked ? pickedFrame() : null;
  const table = active && !picked && !broken && !source ? tableAt() : null;
  const kind = !active ? null : picked ? (frame?.chart ? 'chart' : frame?.story ? 'story' : 'image') : table ? 'table' : null;
  $('page-hint').hidden = active;
  $('text-tools').hidden = !active || Boolean(picked);
  $('object-bar').hidden = !picked || !active;
  $('chart-edit').hidden = !frame?.chart;
  $('table-tools').hidden = !table;
  $('image-tools').hidden = kind !== 'image' || Boolean(frame?.box);
  $('frame-text').hidden = $('frame-tools').hidden = !frame?.box;
  $('frame-colors').hidden = !frame?.story;
  $('chart-tools').hidden = !frame?.chart;
  $('page-undo').disabled = past.now <= 0;
  $('page-redo').disabled = past.now >= past.states.length - 1;
  if (kind && picked) $('object-name').textContent = OBJECTS[kind];
  showObject(kind && OBJECTS[kind]);
  if (table) showTableTools();
  if (frame?.box) showFrameTools(frame);
  else if (frame) {
    if (document.activeElement !== $('image-caption')) $('image-caption').value = readImageMark(frame)[1] ?? '';
    for (const field of [$('image-width'), $('chart-width')]) if (document.activeElement !== field) field.value = imageWidth(frame);
  }
  $('place').hidden = kind !== 'image' || !frame || Boolean(boxAt($('text').value, frame.start));
  if (!$('place').hidden) {
    const full = Boolean(frame.box) && frameMark(frame).words.some(({ key }) => key === 'full');
    for (const [id, on] of [['place-flow', !frame.box], ['image-free', frame.box && !full], ['frame-full', full]]) $(id).setAttribute('aria-pressed', Boolean(on));
  }
  if (active && !picked) showTextTools();
  oneStop();
}

function showTextTools() {
  const line = lineAt($('text').value, $('text').selectionStart);
  const style = styleNow();
  $('page-bold').setAttribute('aria-pressed', Boolean(style.bold));
  if (document.activeElement !== $('page-size')) {
    const size = 'size' in style ? plainSize() * (style.size ?? 100) / 100 : null;
    $('page-size').value = size ? Math.round(size * 2) / 2 : '';
    $('page-size').placeholder = size ? '' : '混在';
  }
  $('page-color').querySelector('i').style.background = colorValue(style.color ?? '');
  for (const button of $('page-colors').children) button.setAttribute('aria-pressed', button.dataset.color === (style.color ?? ''));
  $('page-font').value = style.font ?? '';
  $('page-dots').checked = Boolean(style.dots);
  $('page-link-edit').setAttribute('aria-pressed', Boolean(style.link));
  const known = ['text', 'h1', 'h2', 'h3', 'bullet', 'number', 'quote'].includes(line.kind);
  $('page-kind').value = known ? line.kind : '';
  $('page-kind').options[0].textContent = { table: '表のセル', chart: 'グラフの題名', box: '囲みの題名', image: '画像の説明' }[line.kind] ?? '';
  $('page-kind').disabled = !known;
  for (const button of $('text-tools').querySelectorAll('[data-kind]')) {
    button.disabled = !known;
    button.setAttribute('aria-pressed', line.kind === button.dataset.kind);
  }
}

/** 色の名前を、画面に出す色にする。 */
function colorValue(name) {
  if (!name) return form.elements.textColor.value;
  return swatches.find((swatch) => swatch.name === name)?.value ?? COLOR_VALUES[name] ?? name;
}

/** 選んだところの、大きさの書式を付けないときの文字の大きさ（pt）。 */
function plainSize() {
  const { start } = selection();
  const text = $('text').value;
  const spot = !broken && (spots[spotAfter(start)] ?? spots.at(-1));
  if (!spot || spot.start > lineAt(text, start).to) return Number(form.elements.fontSize.value);
  const block = blockAt(text, spot.start);
  const char = block && charsOf(text, block).find((char) => char.start === spot.start);
  return spot.size * 100 / (char?.size ?? 100);
}

function showTableTools() {
  const { table, span } = gridAt();
  const [top, left, bottom, right] = span;
  const [column, row] = sheet.vertical ? ['下', '左'] : ['右', '下'];
  const button = (action) => $('table-tools').querySelector(`[data-table=${action}]`);
  button('join-column').textContent = `${column}とつなぐ`;
  button('join-row').textContent = `${row}とつなぐ`;
  button('join-column').disabled = !joinedSpan(table, span, 'column');
  button('join-row').disabled = !joinedSpan(table, span, 'row');
  button('split').disabled = top === bottom && left === right;
  const field = $('column-width');
  if (document.activeElement !== field) field.value = table.rule?.[left].width ?? '';
}

const tool = (id, type, action) => $(id).addEventListener(type, (event) => {
  // 使えない値のときは、欄に残して直せるようにする。
  if (action(event.target) === false) return;
  if (type === 'click') return startEditing();
  // 欄の外を押して値が決まったときは、押した先を優先する。
  setTimeout(() => {
    if (editing && (document.activeElement === document.body || event.target === document.activeElement)) startEditing();
  });
});
// 押しても、紙面の選択を失わないようにする。
for (const element of document.querySelectorAll('#page-tools, #object, #view, #toast, .actions')) {
  element.addEventListener('mousedown', (event) => {
    if (event.target.closest('button')) event.preventDefault();
  });
}
tool('page-kind', 'change', ({ value }) => value && setKind(value));
tool('page-bold', 'click', () => toggleBold());
for (const button of $('text-tools').querySelectorAll('[data-kind]')) {
  button.addEventListener('click', () => {
    setKind(button.getAttribute('aria-pressed') === 'true' ? 'text' : button.dataset.kind);
    startEditing();
  });
}
$('page-colors').addEventListener('click', ({ target }) => {
  const button = target.closest('button');
  if (!button) return;
  setStyle({ color: button.dataset.color || undefined });
  $('color-menu').hidePopover();
  startEditing();
});
$('color-menu').addEventListener('beforetoggle', () => {
  $('page-colors').querySelector('i').style.background = colorValue('');
  const { color } = styleNow();
  $('page-color-own').value = colorValue(HEX.test(colorValue(color ?? '')) ? color ?? '' : '');
});
tool('page-color-own', 'change', ({ value }) => setStyle({ color: value }));
tool('page-size', 'change', ({ value }) => {
  const percent = Number(value) > 0 ? Math.min(Math.max(Math.round(Number(value) / plainSize() * 1000) / 10, 25), 400) : 100;
  setStyle({ size: Math.abs(percent - 100) < 0.5 ? undefined : percent });
});
tool('page-font', 'change', ({ value }) => setStyle({ font: value || undefined }));
tool('page-dots', 'change', ({ checked }) => setStyle({ dots: checked || undefined }));
tool('page-ruby', 'change', ({ value }) => setRuby(value.trim()));

/** 選んだ文字に、まとめて一つの読みを付ける。 */
function setRuby(reading) {
  reading = reading.replace(/[《》\n]/g, '');
  setStyle({ ruby: reading ? { reading, explicit: true } : undefined });
}

/** 選んでいる一続きの文字の読みと、付けられないときの理由。 */
function rubyNow() {
  const parts = selectedBlocks();
  if (parts.length !== 1) return { problem: 'ルビは、一つの段落の中の文字を選ぶと付けられます。' };
  const [{ chars, range }] = parts;
  const chosen = chars.slice(...range);
  // ルビは書式の内側に書くので、途中で書式が変わると、読みも分かれて二重に出る。
  const style = ({ bold, color, size, font, link, dots }) => [bold || false, color || '', size || 100, font || '', link || '', dots || false].join('\n');
  if (new Set(chosen.map(style)).size > 1) return { problem: 'ルビを付けるには、選ぶ文字の書式をそろえるか、書式の同じ文字だけを選びます。' };
  return { reading: chosen.find(({ ruby }) => ruby)?.ruby.reading ?? '' };
}

function linkNote(message, error = false) {
  $('link-note').textContent = message;
  $('link-note').classList.toggle('error', error);
}

/** リンクの小窓を開くとき、対象の文字を決める。 */
function openLink() {
  linkNote('');
  const { start, end } = selection();
  if (start === end && !styleNow().link) selectAround(start);
  const chosen = selection();
  const link = styleNow().link;
  const possible = chosen.start !== chosen.end || Boolean(link);
  if (!possible) linkNote('リンクにする文字を、先に選んでください。');
  $('link-fields').hidden = !possible;
  $('page-link').value = link ?? '';
  $('page-link-remove').hidden = $('page-link-open').hidden = !link;
  if (link) $('page-link-open').href = link;
}

function useLink(value) {
  if (setLink(value) === false) return;
  $('link-menu').hidePopover();
  startEditing();
}
$('page-link-set').addEventListener('click', () => useLink($('page-link').value));
$('page-link-remove').addEventListener('click', () => useLink(''));
for (const [field, use] of [[$('page-link'), ({ value }) => useLink(value)], [$('page-ruby'), (field) => { field.blur(); $('more-menu').hidePopover(); }]]) {
  field.addEventListener('keydown', (event) => {
    if (event.key !== 'Enter' || event.isComposing || event.keyCode === 229) return;
    event.preventDefault();
    use(field);
  });
}
$('link-menu').addEventListener('beforetoggle', ({ newState }) => { if (newState === 'open') openLink(); });
$('link-menu').addEventListener('toggle', ({ newState }) => { if (newState === 'open' && !$('link-fields').hidden) $('page-link').focus(); });
$('more-menu').addEventListener('beforetoggle', ({ newState }) => {
  if (newState !== 'open') return;
  const { start, end } = selection();
  if (start === end) selectAround(start);
  const { reading, problem } = rubyNow();
  $('page-ruby').disabled = Boolean(problem);
  $('page-ruby').value = reading ?? '';
  $('more-note').textContent = problem ?? '';
});
tool('page-undo', 'click', () => travel(-1));
tool('page-redo', 'click', () => travel(1));
tool('image-width', 'change', ({ value }) => changeImage({ width: clampWidth(Number(value) || 100) }));
tool('chart-width', 'change', ({ value }) => resizePicked(clampWidth(Number(value) || 100)));
tool('object-remove', 'click', removePicked);
$('chart-edit').addEventListener('click', () => openChart(picked.start));
tool('image-caption', 'change', ({ value }) => changeImage({ caption: value.trim() }));
tool('place-flow', 'click', () => pickedFrame()?.box && returnFrame());
// 全面から離すときは、用紙の大きさのままにしない。
tool('image-free', 'click', () => changeFrame({ x: '右', y: '上', ...($('frame-full').getAttribute('aria-pressed') === 'true' && { width: '45%', height: null }) }));
for (const field of [$('image-caption'), $('frame-caption')]) {
  field.addEventListener('keydown', (event) => {
    if (event.key !== 'Enter' || event.isComposing || event.keyCode === 229) return;
    // 移った先の紙面に、改行として届かないようにする。
    event.preventDefault();
    event.target.blur();
    // 紙面に戻り、選んだ物を続けて動かしたり消したりできるようにする。
    if (editing) startEditing();
  });
}
tool('frame-caption', 'change', ({ value }) => renameFrame(value.trim()));
for (const key of ['x', 'y', 'page', 'background', 'border']) tool(`frame-${key}`, 'change', ({ value }) => changeFrame({ [key]: value || null }));
for (const key of ['width', 'height']) tool(`frame-${key}`, 'change', ({ value }) => changeFrame({ [key]: Number(value) > 0 ? `${Number(value)}%` : null }));
tool('frame-full', 'click', () => changeFrame({ full: true }));
tool('frame-return', 'click', returnFrame);
tool('column-width', 'change', ({ value }) => {
  const at = gridAt();
  const width = Number(value) > 0 ? Math.min(Math.max(Number(value), 1), 100) : null;
  if (at) setColumns((before, i) => (i === at.span[1] ? width : before));
});
for (const button of $('table-tools').querySelectorAll('[data-table]')) button.addEventListener('click', () => { changeTable(button.dataset.table); startEditing(); });

/** 組み直した後に呼ぶ。 */
function sheetChanged() {
  if (sheet && !broken) readSpots();
  showSelection(revealing);
  revealing = false;
  if (charted) showChartNote();
}

/** 書きかけの空の行にカーソルがあるとき、その行にも場所を取るよう、カーソルの位置を返す。 */
function unfinishedAt() {
  if (!editing || picked || source) return undefined;
  const text = $('text').value;
  const at = $('text').selectionEnd;
  const block = blockAt(text, at);
  return block && isPlain(block) && !text.slice(block.from, block.to).trim() ? at : undefined;
}

// ---- 取り消し。「文章」の欄と紙面で同じ履歴を使う。

const HISTORY = 200;
/** 文章と、すべての設定の履歴。 */
const past = { states: [], now: -1, time: 0, kind: null, during: null, replacing: false, typed: false, converting: null };

const stateNow = () => {
  const { text, ...settings } = readForm();
  return { text, settings: JSON.stringify(settings) };
};

/** 二つの設定で、値の違う欄の名前。 */
function changedSettings(before, after) {
  const [old, now] = [before, after].map((settings) => JSON.parse(settings));
  return Object.keys(now).filter((name) => JSON.stringify(old[name]) !== JSON.stringify(now[name]));
}

/** 続けて打った文字と、同じ欄を続けて変えた設定は、まとめて一回で取り消す。 */
function keepHistory() {
  const state = stateNow();
  const { states, now } = past;
  const before = states[now];
  if (before?.text === state.text && before.settings === state.settings) {
    past.typed = false;
    return;
  }
  let kind = null;
  let during = null;
  if (before && before.text === state.text) kind = `設定 ${changedSettings(before.settings, state.settings)}`;
  else {
    const { from, to, grown } = difference(before?.text ?? '', state.text);
    const line = state.text.slice(from, to + grown).includes('\n');
    // 書式を変えるなどの操作は、打った文字とまとめない。
    if (past.typed && Math.abs(grown) <= 4 && !line && before?.settings === state.settings) kind = grown < 0 ? 'remove' : 'add';
    // 日本語入力は、始めてから確定するまでを一回とする。
    during = composing ?? past.converting;
  }
  const joins = now > 0 && now === states.length - 1 && (past.replacing || (during ? during === past.during : kind && kind === past.kind && Date.now() - past.time < 1000));
  // 前の操作を戻すボタンは、次の変更をした後は使えない。
  if (before) {
    $('toast').hidden = true;
    if (!openingSample) closeWelcome();
  }
  states.splice(joins ? now : now + 1, Infinity, state);
  if (states.length > HISTORY) states.shift();
  Object.assign(past, { now: states.length - 1, time: Date.now(), kind, during, replacing: false, typed: false });
}

function travel(step) {
  const state = past.states[past.now + step];
  if (!state || composing || past.converting) return;
  $('toast').hidden = true;
  const now = stateNow();
  past.now += step;
  past.kind = null;
  restoreImages(state.text);
  if (state.settings !== now.settings) {
    writeForm(JSON.parse(state.settings));
    if (state.text === now.text) toast(step < 0 ? '設定を一つ前に戻しました。' : '設定をやり直しました。');
  }
  if (state.text === now.text) return changed(0);
  const { from, to, grown } = difference(now.text, state.text);
  const added = state.text.slice(from, to + grown);
  if (editing) return applyEdit(from, to, added, to + grown);
  // 入れ替えたところを選んだままにすると、次に打った文字で消えてしまう。
  $('text').setRangeText(added, from, to, 'start');
  changed(0);
}

/** 直前の変更だけを戻すボタン。ほかの変更をした後は、何もしない。 */
function undoLast() {
  const last = past.states[past.now];
  return ['元に戻す', () => { if (past.states[past.now] === last) travel(-1); }];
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
}
addEventListener('keydown', (event) => {
  const key = event.key.toLowerCase();
  if (!(event.ctrlKey || event.metaKey) || event.altKey || (key !== 'z' && key !== 'y')) return;
  // 決まる前の値を入れている欄では、その欄の取り消しに任せる。
  if (event.isComposing || event.target.closest?.('dialog, [popover], #object, #template-name')) return;
  event.preventDefault();
  travel(key === 'z' && !event.shiftKey ? -1 : 1);
});

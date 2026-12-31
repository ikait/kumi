'use strict';
// 書体、色、文字の書式、ひな形の決まり。ブラウザーの画面と MCP サーバーの両方で使う。

const PAPER_SIZES = { A4: [210, 297], 'A4-landscape': [297, 210], A5: [148, 210], A6: [105, 148], B5: [182, 257], B6: [128, 182] };

/** ひな形に含めない、文書ごとの設定。 */
const CONTENT_SETTINGS = ['title', 'subtitle', 'author', 'date'];

/** 同じ書体の太字。太字がない書体では undefined。 */
function boldOf(fonts, font) {
  if (font.variable || font.weight >= 600) return font;
  const family = fonts.filter((other) => other.family === font.family && other.italic === font.italic && other.weight >= 600);
  return family.sort((a, b) => Math.abs(a.weight - 700) - Math.abs(b.weight - 700))[0];
}

/**
 * 選んだ書体を、エンジンの設定と、番号ごとに読み込む書体に直す。
 * fonts は登録した書体の一覧。body は mincho、gothic か書体の名前、heading はそのほかに same、latin は same か書体の名前。
 */
function chooseFonts(fonts, { body, heading = 'same', latin = 'same' }) {
  const slots = {};
  const missing = [];
  const bundled = ['mincho', 'gothic', 'same'];
  const find = (name) => {
    if (bundled.includes(name)) return undefined;
    const font = fonts.find((font) => font.name === name);
    if (!font) missing.push(name);
    return font;
  };
  const put = (slot, font, weight) => { if (font) slots[slot] = { font, weight: font.variable ? weight : 0 }; };
  const [bodyFont, headingFont, latinFont] = [body, heading, latin].map(find);
  if (bodyFont) {
    put(4, bodyFont, 400);
    put(5, boldOf(fonts, bodyFont), 700);
  }
  put(6, headingFont, 700);
  if (latinFont) {
    put(7, latinFont, 400);
    put(8, boldOf(fonts, latinFont), 700);
  }
  // 字形のない文字には、見た目の近い同梱の書体を使う。見つからない書体の代わりはゴシックにする。
  const sans = (name, font) => (font ? font.sans : name !== 'mincho');
  return {
    slots,
    missing: [...new Set(missing)],
    options: {
      sans: sans(body, bodyFont),
      sansHeadings: heading === 'same' ? null : sans(heading, headingFont),
      ownFonts: Object.keys(slots).map(Number),
    },
  };
}

const COLOR = /^\s*(赤|青|緑|橙|紫|茶|灰|red|blue|green|orange|purple|brown|gray|#[0-9a-f]{6})\s*$/i;
const FONTS = { 本文: '本文', body: '本文', 見出し: '見出し', heading: '見出し', 明朝: '明朝', mincho: '明朝', ゴシック: 'ゴシック', gothic: 'ゴシック' };
/** リンクに使える URL。 */
const LINK = /^(?:https?:\/\/|mailto:)[^\s\p{Cc}]+$/iu;

/** `[文字]{赤 size=150% font=ゴシック}` の `{` と `}` の間を読む。colors は登録した色。読めない記述があれば null を返す。 */
function readLook(inside, colors = []) {
  const isColor = (name) => COLOR.test(name) || colors.some((swatch) => swatch.name === name.trim());
  if (isColor(inside)) return { color: inside.trim() };
  const look = {};
  const names = [];
  for (const word of inside.replace(/\s*=\s*/g, '=').replace(/\s+%/g, '%').split(/[ 　\t,、]+/).filter(Boolean)) {
    const [, key, value] = word.match(/^([^=]*)=(.*)$/) ?? [];
    if (key === undefined) names.push(word);
    else if (key === 'size' && /^(?:\d+\.?\d*|\.\d+)%$/.test(value) && parseFloat(value) >= 25 && parseFloat(value) <= 400) look.size = parseFloat(value);
    else if (key === 'font' && Object.hasOwn(FONTS, value)) look.font = FONTS[value];
    else return null;
  }
  if (names.length) look.color = names.join(' ');
  return Object.keys(look).length && (!names.length || isColor(look.color)) ? look : null;
}

/** 紙面に使う、同梱する書体の番号。 */
function bundledFonts(options) {
  const [body, heading] = [options.sans, options.sansHeadings ?? options.sans].map((sans) => (sans ? 2 : 0));
  const needed = new Set([body]);
  if (options.cover || options.contents || /^(?:#{1,3}[ 　]|\s*[[［]\s*囲み)/m.test(options.text)) needed.add(heading + 1);
  const text = [options.text, options.title, options.subtitle, options.author, options.date].join('\n');
  if (/^\s*\||\*\*/m.test(text)) needed.add(body + 1);
  // 文の途中で書体を選ぶと、太字と重ねることもある。
  for (const [, name] of text.matchAll(/\{[^{}\n]*font\s*=\s*(明朝|mincho|ゴシック|gothic|見出し|heading|本文|body)[^{}\n]*\}/g)) {
    const slot = { 明朝: 0, mincho: 0, ゴシック: 2, gothic: 2, 見出し: heading, heading }[name] ?? body;
    needed.add(slot).add(slot + 1);
  }
  return [...needed];
}

/** 文書の設定から、ひな形のファイルの内容を作る。 */
function makeTemplate(name, settings) {
  const kept = Object.entries(settings).filter(([key]) => !CONTENT_SETTINGS.includes(key));
  return { format: 'kumi-template', version: 1, name, settings: Object.fromEntries(kept) };
}

if (typeof module === 'object') module.exports = { PAPER_SIZES, CONTENT_SETTINGS, chooseFonts, bundledFonts, readLook, LINK, makeTemplate };

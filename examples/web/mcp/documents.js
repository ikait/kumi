// 文書の設定、ひな形、ファイルへの保存。
import { mkdir, open, readdir, readFile, rename, stat, writeFile } from 'node:fs/promises';
import { createHash, randomUUID } from 'node:crypto';
import { homedir } from 'node:os';
import { basename, extname, join, resolve } from 'node:path';
import { z } from 'zod';
import look from '../site/look.js';

const PAPERS = look.PAPER_SIZES;
const hex = (use) => z.string().regex(/^#[0-9a-fA-F]{6}$/, '#0b5d4e のような形で指定してください').describe(`${use}。#0b5d4e のような形で指定する`);
const fontName = z.string().trim().min(1).max(200);

const margin = (side) => z.number().min(0).max(200).describe(`${side}の余白（mm）`);
const settingShape = {
  direction: z.enum(['vertical', 'horizontal']).describe('組み方向。vertical は縦書き、horizontal は横書き'),
  paper: z.union([
    z.enum(Object.keys(PAPERS)),
    z.object({ width: z.number().min(50).max(600), height: z.number().min(50).max(600) }),
  ]).describe('用紙。B5 と B6 は JIS。そのほかの寸法は幅と高さ（mm）で指定する'),
  marginTop: margin('上'),
  marginBottom: margin('下'),
  marginSide: margin('左右'),
  columns: z.int().min(1).max(4).describe('段数'),
  bodyFont: fontName.describe('本文の書体。mincho は明朝、gothic はゴシック。利用者の書体は、list_templates の fonts にある name で指定する'),
  headingFont: fontName.describe('見出しの書体。same は本文と同じ。ほかは bodyFont と同じように指定する'),
  latinFont: fontName.describe('英数字だけに使う書体。same は本文や見出しと同じ。ほかは利用者の書体の name で指定する'),
  headingColor: hex('見出しと表紙の題名の色'),
  textColor: hex('本文の色'),
  accentColor: hex('表の罫線、グラフの最初の系列、箇条書きの記号、区切りの線の色'),
  filledHeader: z.boolean().describe('表の見出しの行を accentColor で塗る。文字は、読みやすい白か黒になる'),
  colors: z.array(z.object({
    name: z.string().trim().min(1).max(20).regex(/^[^[\]{}\n]+$/, '色の名前に括弧は使えません').describe('色の名前'),
    value: hex('色'),
  })).max(20).describe('名前を付けた色。会社の色などを登録し、原稿で [文字]{名前} と書いて使う。指定すると一覧の全体を入れ替える'),
  fontSize: z.number().min(5).max(40).describe('本文の文字の大きさ（pt）。見出しは本文に比例する'),
  lineHeight: z.number().min(1.5).max(2.5).describe('行送り。文字の大きさに対する倍率'),
  justify: z.boolean().describe('行の両端をそろえる'),
  indent: z.boolean().describe('段落の先頭を一字下げる'),
  proportional: z.boolean().describe('かなの間を詰める'),
  hanging: z.boolean().describe('句読点を行末にぶら下げる'),
  pageNumbers: z.boolean().describe('ページ番号を付ける。表紙には付かず、その次のページを 1 とする'),
  title: z.string().max(200).describe('文書の題名。表紙、柱、PDF の題名になる。改行は表紙にだけ出る。空なら、原稿の最初の見出しを使う'),
  cover: z.boolean().describe('表紙を付ける。原稿の最初の大見出しが題名と同じか、題名が空のときは、その見出しを本文から表紙に移す'),
  subtitle: z.string().max(200).describe('表紙に置く副題'),
  author: z.string().max(200).describe('表紙に置く作成者'),
  date: z.string().max(100).describe('表紙に置く日付。書いたまま出る'),
  contents: z.boolean().describe('目次を付ける。見出しから自動で作り、PDF では行を押すとそのページに移る'),
  contentsDepth: z.int().min(1).max(3).describe('目次に載せる見出しの段階の数。1 は章だけ、2 は章と節'),
  chapterBreaks: z.boolean().describe('章を新しいページから始める。章は、題名を除いていちばん大きい見出し'),
  runningHead: z.enum(['none', 'title', 'chapter', 'both']).describe('柱（上の余白に繰り返す文字）。title は題名、chapter は章の見出し、both は両方'),
  facing: z.boolean().describe('見開きにする。両面に印刷してとじる冊子に使う。柱とページ番号を外側に、とじしろを内側に置き、表紙の裏に白いページを入れる'),
  gutter: z.number().min(0).max(50).describe('とじる側の余白に加える幅（mm）'),
};
export const Settings = z.strictObject(settingShape);
/** 一部だけを変えるときの設定。 */
export const SomeSettings = Settings.partial();

export const PARTS = {
  title: '', cover: false, subtitle: '', author: '', date: '', contents: false, contentsDepth: 2, chapterBreaks: false, runningHead: 'none', facing: false, gutter: 0,
};
const LOOK = { latinFont: 'same', headingColor: '#000000', textColor: '#000000', accentColor: '#000000', filledHeader: false, colors: [] };
const COMMON = { ...PARTS, ...LOOK, columns: 1, lineHeight: 1.75, justify: true, indent: true, proportional: false, hanging: false, pageNumbers: true };
export const TEMPLATES = {
  report: {
    title: '横書きの報告書（A4）',
    use: '報告書、議事録、提案書、説明資料',
    settings: { ...COMMON, direction: 'horizontal', paper: 'A4', marginTop: 25, marginBottom: 25, marginSide: 25, bodyFont: 'gothic', headingFont: 'gothic', fontSize: 10.5 },
  },
  booklet: {
    title: '縦書きの冊子（A5）',
    use: '小説、随筆、文集、読み物',
    settings: { ...COMMON, direction: 'vertical', paper: 'A5', marginTop: 20, marginBottom: 20, marginSide: 18, bodyFont: 'mincho', headingFont: 'mincho', fontSize: 10 },
  },
  notice: {
    title: '横書きの案内（A4 一枚）',
    use: 'お知らせ、掲示、催しの案内',
    settings: { ...COMMON, direction: 'horizontal', paper: 'A4', marginTop: 35, marginBottom: 30, marginSide: 30, bodyFont: 'mincho', headingFont: 'gothic', fontSize: 14, lineHeight: 1.9, indent: false, pageNumbers: false },
  },
};

export const Name = z.string().trim().min(1).max(60)
  .regex(/^[^\\/:*?"<>|\p{C}]+$/u, '名前に使えない記号があります')
  .refine((name) => !/^\.|\.$/.test(name), '名前の最初と最後にピリオドは使えません')
  .describe('文書の名前。保存するファイルの名前にもなる');

// 後から加えた設定は、それより前に保存した文書では初めの値にする。
const StoredSettings = z.preprocess((settings) => ({ ...PARTS, ...LOOK, ...settings }), Settings);
const Stored = z.object({ format: z.literal('kumi-document'), version: z.literal(1), settings: StoredSettings, text: z.string(), pdfHash: z.string().nullable().default(null), pressHash: z.string().nullable().default(null) });

const StoredTemplate = z.object({ format: z.literal('kumi-template'), version: z.literal(1), name: Name, settings: z.preprocess((settings) => ({ ...COMMON, ...settings }), Settings) });

/** エンジンに渡す設定、番号ごとの書体、見つからない書体の名前を返す。 */
export function engineOptions({ settings, text }, fonts = []) {
  const { direction, paper, bodyFont, headingFont, latinFont, ...rest } = settings;
  const chosen = look.chooseFonts(fonts, { body: bodyFont, heading: headingFont, latin: latinFont });
  const [width, height] = typeof paper === 'string' ? PAPERS[paper] : [paper.width, paper.height];
  return { ...chosen, options: { ...rest, ...chosen.options, text, width, height, vertical: direction === 'vertical' } };
}

/** 一か所だけに一致する文字列を、順に置き換える。 */
export function applyEdits(text, edits) {
  for (const { find, replace } of edits) {
    const count = text.split(find).length - 1;
    if (count !== 1) throw new Error(`「${find.slice(0, 40)}」は原稿に ${count} か所あります。一か所だけに一致するように、前後の文も含めて指定してください。`);
    text = text.replace(find, () => replace);
  }
  return text;
}

/** 原稿の記法で表せない Markdown を挙げる。 */
const CHART_KINDS = ['棒グラフ', '横棒グラフ', '積み上げ棒グラフ', '折れ線グラフ', '円グラフ'];
/** 「[…グラフ]」で始まる行と、空の行を除いた次の行。 */
const CHART_LINE = /^[ \t　]*(?:\[([^\]\n]*(?:グラフ|チャート))\s*\](?![({])|［([^］\n]*(?:グラフ|チャート))\s*］)[^\n]*(?:\n\s*([^\n]*))?/gm;

const unclosed = (line) => ({ kind: 'broken_box', text: line.slice(0, 60), message: '囲みになっていません。「[囲み] 題名」の行で始め、「[囲み終わり]」だけの行で終えてください。囲みの中に囲みは書けません。' });

export function unsupported(text, colors = []) {
  const names = new Set(colors.map(({ name }) => name));
  // 登録した色は使えるので、調べる前に除く。
  text = text.replace(/\]\{([^}\n]*)\}/g, (whole, name) => (names.has(name.trim()) ? ']{赤}' : whole));
  const checks = [
    [/^(?!([ \t　]*!\[[^\]\n]*\]\([^)\n]*\)(\{[^}\n]*\})?)+[ \t　]*$).*!\[[^\]\n]*\]\([^)\n]*\)/m, '文の途中の画像'],
    [/(?<!!)\[[^\]\n]+\]\([^)\n]+\)/, 'リンク'],
    [/^```/m, 'コードの枠'],
    [/^#{4,} /m, '4 段目以下の見出し'],
    [/^> /m, '引用（>）'],
    [/\[(?!囲み\]|\s*(?:横|積み上げ)?棒グラフ\s*\]|\s*(?:折れ線|円)グラフ\s*\])[^\]\n]+\]\{(?!\s*(?:赤|青|緑|橙|紫|茶|灰|red|blue|green|orange|purple|brown|gray|#[0-9a-fA-F]{6})\s*\})[^}\n]*\}/, '使えない色'],
    [/<\/?(?:b|strong|em|i|u|br|span|div|p|table)\b[^>\n]*>/i, 'HTML'],
  ];
  const charts = [...text.matchAll(CHART_LINE)].filter(([, kind, wide, next]) => !CHART_KINDS.includes((kind ?? wide).trim()) || !/^\s*\|.*\|\s*$/.test(next ?? ''));
  const broken = charts.slice(0, 1).map(([whole]) => ({ kind: 'broken_chart', text: whole.trim().split('\n')[0].slice(0, 60), message: `グラフになっていません。種類は${CHART_KINDS.join('、')}のどれかにし、次の行から「| 項目 | 数 |」の形の表を書いてください。` }));
  const lines = text.split('\n').map((line) => line.trim());
  let open = null;
  for (const line of lines) {
    const starts = /^(\[囲み\]|［囲み］)/.test(line);
    const ends = /^(\[囲み終わり\]|［囲み終わり］)$/.test(line);
    if ((starts && open) || (ends && !open)) broken.push(unclosed(open ?? line));
    if (starts) open = line;
    if (ends) open = null;
  }
  if (open) broken.push(unclosed(open));
  return broken.concat(checks.flatMap(([pattern, name]) => {
    const found = text.match(pattern);
    return found ? [{ kind: 'unsupported_markup', text: found[0].trim().slice(0, 60), message: `${name}の記法には対応していません。記号がそのまま紙面に出るので、別の書き方にしてください。` }] : [];
  }));
}

const IMAGE_LIMIT = 30e6;
const FONT_LIMIT = 100e6;
const FONT_FILE = /\.(otf|ttf|ttc|otc)$/i;

/** 利用者のパソコンにあるファイルを読む。 */
export async function readUserFile(path, limit, tooLarge) {
  const source = resolve(path.replace(/^~(?=[\\/])/, homedir()));
  let file;
  try {
    file = await open(source);
    if ((await file.stat()).size > limit) throw new Error(tooLarge);
    return { source, bytes: await file.readFile() };
  } catch (error) {
    if (['ENOENT', 'EACCES', 'EPERM', 'EISDIR'].includes(error.code)) throw new Error(`${source} を読めませんでした。利用者のパソコンにあるファイルの場所を指定してください。`);
    throw error;
  } finally {
    await file?.close();
  }
}

/** 同じ名前のファイルを上書きせずに書き、使った名前を返す。同じ内容のファイルがあれば、それを使う。 */
async function keepFile(folder, base, extension, bytes) {
  await mkdir(folder, { recursive: true });
  for (let number = 1; ; number++) {
    const name = `${base}${number > 1 ? `-${number}` : ''}${extension}`;
    try {
      await writeFile(join(folder, name), bytes, { flag: 'wx' });
      return name;
    } catch (error) {
      if (error.code !== 'EEXIST') throw error;
      if (bytes.equals(await readFile(join(folder, name)))) return name;
    }
  }
}

function imageType(bytes) {
  if (bytes[0] === 0xff && bytes[1] === 0xd8) return '.jpg';
  return bytes.subarray(0, 4).equals(Buffer.from([0x89, 0x50, 0x4e, 0x47])) ? '.png' : undefined;
}

export class Documents {
  constructor(folder) {
    this.folder = folder;
  }

  #path(name, extension) {
    return join(this.folder, `${name}${extension}`);
  }

  async create(name, content) {
    await mkdir(this.folder, { recursive: true });
    const document = { format: 'kumi-document', version: 1, ...content, pdfHash: null, pressHash: null };
    try {
      await writeFile(this.#path(name, '.kumi.json'), JSON.stringify(document, null, 2), { flag: 'wx' });
    } catch (error) {
      if (error.code === 'EEXIST') throw new Error(`「${name}」という文書はすでにあります。別の名前にするか、update_document で変更してください。`);
      throw error;
    }
    return document;
  }

  async read(name) {
    let source;
    try {
      source = await readFile(this.#path(name, '.kumi.json'), 'utf8');
    } catch (error) {
      if (error.code === 'ENOENT') throw new Error(`「${name}」という文書はありません。create_document で作ってください。`);
      throw error;
    }
    try {
      return Stored.parse(JSON.parse(source));
    } catch {
      throw new Error(`「${name}」のファイルの内容が正しくありません。`);
    }
  }

  async write(name, document) {
    await this.#replace(this.#path(name, '.kumi.json'), JSON.stringify(document, null, 2));
  }

  /** press は入稿用の PDF のとき true。普通の PDF とは別のファイルにする。 */
  async writePdf(name, document, bytes, press = false) {
    const path = this.#path(name, press ? '_入稿用.pdf' : '.pdf');
    const key = press ? 'pressHash' : 'pdfHash';
    const hash = (content) => createHash('sha256').update(content).digest('hex');
    // 利用者が同じ場所に置いた別の PDF を失わないよう、前に書き出した内容のままのときだけ置き換える。
    const existing = await readFile(path).catch((error) => {
      if (error.code === 'ENOENT') return null;
      throw error;
    });
    if (existing && hash(existing) !== document[key]) {
      throw new Error(`${path} には、この文書から作ったものではない PDF か、後から変更した PDF があります。上書きしないので、その PDF を移すか名前を変えてから、もう一度保存してください。`);
    }
    await this.#replace(path, bytes);
    await this.write(name, { ...document, [key]: hash(bytes) });
    return path;
  }

  /** 画像を文書のフォルダーに写し、原稿に書く名前を返す。元のファイルが動いても、文書を直せるようにする。 */
  async addImage(name, path, check) {
    await this.read(name);
    const { source, bytes } = await readUserFile(path, IMAGE_LIMIT, '画像が大きすぎます。30 MB までの画像を使ってください。');
    const type = imageType(bytes);
    if (!type) throw new Error('使える画像は JPEG と PNG です。ほかの形式は、先に変換してください。');
    check(bytes);
    const base = basename(source, extname(source)).normalize('NFC').replace(/[()[\]{}]/g, '_').slice(0, 60);
    return keepFile(this.#path(name, '.images'), base, type, bytes);
  }

  /** 書体のファイルを、どの文書からも使えるように写す。 */
  async addFont(path, read) {
    const { source, bytes } = await readUserFile(path, FONT_LIMIT, '書体のファイルが大きすぎます。100 MB までのファイルを使ってください。');
    const fonts = read(bytes);
    const type = extname(source).toLowerCase();
    await keepFile(join(this.folder, 'fonts'), basename(source, extname(source)).normalize('NFC').slice(0, 60), FONT_FILE.test(type) ? type : '.otf', bytes);
    return fonts;
  }

  #fonts = new Map();

  /** 利用者の書体の一覧。変わっていないファイルは読み直さない。 */
  async fonts(read) {
    const folder = join(this.folder, 'fonts');
    const files = (await readdir(folder).catch(() => [])).filter((file) => FONT_FILE.test(file)).sort();
    const known = new Map();
    for (const file of files) {
      const path = join(folder, file);
      try {
        const { mtimeMs, size } = await stat(path);
        const key = `${path}/${mtimeMs}/${size}`;
        known.set(key, this.#fonts.get(key) ?? read(await readFile(path)).map((font) => ({ ...font, key, path })));
      } catch {
        // 使えない書体のファイルがあっても、ほかの書体で組めるようにする。
      }
    }
    this.#fonts = known;
    return [...known.values()].flat();
  }

  /** ひな形として保存する。 */
  async saveTemplate(name, settings) {
    const folder = join(this.folder, 'templates');
    await mkdir(folder, { recursive: true });
    const template = look.makeTemplate(name, settings);
    try {
      await writeFile(join(folder, `${name}.json`), JSON.stringify(template, null, 2), { flag: 'wx' });
    } catch (error) {
      if (error.code === 'EEXIST') throw new Error(`「${name}」というひな形はすでにあります。別の名前にしてください。`);
      throw error;
    }
    return template;
  }

  /** 利用者のパソコンにある、ひな形のファイルを読む。 */
  async readTemplate(path) {
    const { source, bytes } = await readUserFile(path, 1e6, 'ひな形のファイルではありません。');
    try {
      return StoredTemplate.parse(JSON.parse(bytes));
    } catch {
      throw new Error(`${source} は、ひな形のファイルではないか、内容が正しくありません。`);
    }
  }

  async templates() {
    const folder = join(this.folder, 'templates');
    const files = (await readdir(folder).catch(() => [])).filter((file) => file.endsWith('.json')).sort();
    const templates = await Promise.all(files.map((file) => this.readTemplate(join(folder, file)).catch(() => null)));
    return templates.filter(Boolean);
  }

  /** 原稿で使っている画像を読む。文書の画像のフォルダーの外は読まない。 */
  async images(name, text) {
    const folder = this.#path(name, '.images');
    const known = await readdir(folder).catch(() => []);
    const used = known.filter((image) => text.includes(`](${image})`));
    const contents = await Promise.all(used.map(async (image) => [image, await readFile(join(folder, image))]));
    return new Map(contents.filter(([, bytes]) => imageType(bytes)));
  }

  /** 途中で止まっても元のファイルが残るよう、書き終えてから入れ替える。 */
  async #replace(path, content) {
    const temporary = `${path}.${randomUUID()}.tmp`;
    await writeFile(temporary, content, { flag: 'wx' });
    await rename(temporary, path);
  }
}

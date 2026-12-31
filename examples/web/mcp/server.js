#!/usr/bin/env node
// AI エージェントが日本語の紙面を作り、見て直し、PDF にするための MCP サーバー。
import { homedir } from 'node:os';
import { basename, dirname, join, resolve } from 'node:path';
import { fileURLToPath, pathToFileURL } from 'node:url';
import { McpServer } from '@modelcontextprotocol/server';
import { serveStdio } from '@modelcontextprotocol/server/stdio';
import { z } from 'zod';
import { applyEdits, Documents, engineOptions, Name, PARTS, readUserFile, SomeSettings, TEMPLATES, unsupported } from './documents.js';
import { Engine } from './engine.js';

const documents = new Documents(resolve(process.argv[2] || process.env.KUMI_DOCUMENTS || join(homedir(), 'Documents', 'Kumi')));
const engine = new Engine(process.env.KUMI_ASSETS || dirname(fileURLToPath(import.meta.url)));

const NOTATION = `原稿の記法:
- 改行ごとに一つの段落になる。空の行は無視する。段落の先頭の字下げは自動で付くので、全角の空白を入れない
- 「# 見出し」「## 見出し」「### 見出し」は大、中、小の見出し
- 「**太字**」は太字。「[文字]{赤}」は文字の色で、赤、青、緑、橙、紫、茶、灰、設定の colors に登録した名前か「#0b5d4e」のような値を使う。二つを重ねて「[**文字**]{赤}」とも書ける。どちらも大事なところだけに使う
- 「[文字]{size=150%}」は文字の大きさで、前後の文字に対する割合を 25〜400% で書く。「[文字]{font=ゴシック}」は書体で、明朝、ゴシック、見出し、本文から選ぶ。「[文字]{赤 size=150% font=見出し}」のように、色とまとめて書ける。目立たせる数字、注記の小さな文字、固有の表記のように、理由のあるところだけに使う。見出しの代わりには使わない
- 「[文字](https://example.com/)」はリンクで、PDF で押すと開く。http、https、mailto だけを使える。紙で読む資料では、URL の文字も本文か表に書く
- 「> 文章」は引用。続けて書いた行は、一つの引用の別の段落になる。出典を次の行に普通の段落で書く
- 「- 項目」は箇条書き、「1. 項目」は番号付き。行の先頭に半角の空白を2つずつ加えると入れ子になる
- 「漢字《かんじ》」はルビ。「｜ABC《エービーシー》」は ｜ から後ろにルビを付ける
- 「《《強調》》」は傍点
- 「---」だけの行は区切りの線。「===」だけの行は改ページ
- 「| 品名 | 数 |」のように両端を | で囲んだ行が続くと表。二行目を「|---|--:|」にすると一行目が見出しになる。--: は右ぞろえ、:-: は中央ぞろえ。数の列は右ぞろえにする。セルの中のルビには全角の ｜ を使う
- 表の列の幅は内容から自動で決まる。変えるときは、二行目を「|--- 40%|--:|」のように、線の後に本文の幅に対する割合を書く。すべての列に書き、合計を100%より小さくすると、幅の狭い表になる
- 表のセルをつなぐには、つなぐ側のセルに「<」（左のセルと）か「^」（上のセルと）だけを書く。例: 「| 区分 | 2025年度 | < |」「| ^ | 上期 | 下期 |」「|---|--:|--:|」。このように線の行を三行目より後に置くと、その上がすべて見出しになる。つないだ全体は長方形にし、見出しと本文はつながない。記号の文字として出すには「\\<」「\\^」と書く
- 「[棒グラフ] 月ごとの来館者（人）」のような行の次に表を書くと、表の代わりにグラフが出る。種類は、棒グラフ、横棒グラフ、積み上げ棒グラフ、折れ線グラフ、円グラフ。] の後は題名で、単位も題名に書く。表は、一行目が系列の名前、二行目が「|---|--:|」、一列目が項目の名前、二列目から後が数値。「1,200」「3.5%」「▲12」のように書いた数値はそのまま棒の上などに出る。値がないセルは空にする。題名の後に「{width=60%}」を続けると幅が決まる
- グラフの選び方: 量を比べるなら棒グラフ、名前が長いか項目が多いなら横棒グラフ、時間の変化は折れ線グラフ、合計と内訳は積み上げ棒グラフ、全体に占める割合で項目が6個以下なら円グラフ。単位の違う数を一つのグラフに混ぜない。数値は利用者が渡したものか、出典を確かめたものだけを使い、作らない。細かな値まで読ませたいときは表にする
- 「![説明](画像の名前)」だけの行は画像。説明は画像の下に出る。「{width=60%}」を続けると、本文の幅に対する大きさを決める。一行に並べて書くと、横に並ぶ。画像は先に add_image で加え、返った名前を書く
- 画像の後に「{x=右 y=下 width=40%}」のように位置を書くと、紙面のその場所に置き、本文がよけて流れる。x は 左、中央、右、左端、右端、y は 上、中央、下、上端、下端。左端や上端などの「端」は用紙の端、ほかは余白の内側にそろう。「x=20%」「y=30mm」のように、余白の内側の左上からの長さでも指定できる。width と height は % か mm で、両方を書いた写真は枠に合わせて切り取る。ページは、すぐ後に書いた文章と同じになる。「page=3」で、紙面に出るページ番号でも選べる
- 表紙の写真は「![](写真.jpg){page=表紙 全面}」。表紙の文字は写真の上に重なる。設定の cover も必要
- 囲み記事は「[囲み] 題名{x=右 y=上 width=45%}」の行で始め、「[囲み終わり]」だけの行で終える。間には、段落、見出し、箇条書き、表、画像、グラフを書ける。囲みの中に囲みは書けない。width を省くと、縦書きでは高さ、横書きでは幅が 45% になる。残りの長さは文章に合わせて決まる。「background=#f2f2ee」で地の色、「border=なし」か色で線を変える
- 囲みは、要点、用語の説明、事例のように、本文の流れから外して読ませたいものに使う。一ページに二つまでを目安にし、同じ角に重ねない
- HTML、文の途中の画像は使えない`;

const INSTRUCTIONS = `日本語の縦書きと横書きの紙面を組み、PDF を作る道具です。次の順に使ってください。
1. list_templates でひな形を選び、create_document に原稿を渡す。
2. 結果の issues を見て、update_document で直す。
3. render_preview で紙面の画像を見て、見出し、余白、ページの終わり方を確かめる。気になる点を直し、もう一度見る。
4. 何ページもある資料では、設定の cover、contents、runningHead、chapterBreaks で表紙、目次、柱、章ごとの改ページを付ける。目次や表紙を原稿に手で書かない。作成者や日付は、利用者が伝えたものだけを入れる。
5. export_pdf で PDF を保存し、場所を伝える。印刷所に渡すものなら export_press_pdf を使う。
会社の書体や色を使うよう頼まれたら、書体は add_font で加え、色は設定の colors、headingColor、accentColor に入れる。できた見た目を次の資料にも使うときは、save_template でひな形にする。利用者が保存したひな形があり、頼まれた資料に合うなら、それを先に選ぶ。
利用者が渡した原稿は、頼まれないかぎり言い換えたり削ったりせず、設定で整えてください。

${NOTATION}`;

const Layout = z.object({
  pages: z.number().describe('ページ数'),
  lastPageFill: z.number().describe('最後のページが埋まっている割合。0 から 1'),
  headings: z.array(z.object({ text: z.string(), depth: z.number(), page: z.number() })).describe('題名を除いた見出しと、そのページ。depth は章を 0 とした深さ。page は render_preview に渡す番号で、紙面に出る番号とは表紙の分だけ違う'),
  issues: z.array(z.object({ kind: z.string(), page: z.number().optional(), text: z.string().optional(), message: z.string() })).describe('直すべき点。空なら問題は見つかっていない'),
});

const userFonts = () => documents.fonts((bytes) => engine.readFont(bytes));

async function layout(name, document) {
  const { missing, ...look } = engineOptions(document, await userFonts());
  const result = engine.compose(look, await documents.images(name, document.text));
  const fonts = missing.map((text) => ({ kind: 'missing_font', text, message: '書体が見つからず、同梱の書体で組んでいます。ファイルを add_font で加えるか、設定の書体を変えてください。' }));
  return { ...result, issues: [...fonts, ...unsupported(document.text, document.settings.colors), ...result.issues] };
}

const describeFont = ({ name, weight, variable, japanese }) => ({ name, weight, variable, japanese });

async function findTemplate(id) {
  if (Object.hasOwn(TEMPLATES, id)) return TEMPLATES[id].settings;
  const saved = (await documents.templates()).find(({ name }) => name === id);
  if (!saved) throw new Error(`「${id}」というひな形はありません。list_templates で確かめてください。`);
  return saved.settings;
}

const reply = (value) => ({ content: [{ type: 'text', text: JSON.stringify(value) }], structuredContent: value });

const withFile = (value) => ({ ...reply(value), content: [...reply(value).content, { type: 'resource_link', uri: pathToFileURL(value.path).href, name: basename(value.path), mimeType: 'application/pdf' }] });

// 読んでから書くまでの間に別の変更が入らないよう、一つずつ処理する。
let queue = Promise.resolve();
const inOrder = (action) => (input) => {
  const result = queue.then(() => action(input));
  queue = result.catch(() => {});
  return result;
};

function createServer() {
  const server = new McpServer({ name: 'kumi', title: 'Kumi 組版', version: '0.1.0' }, { instructions: INSTRUCTIONS });
  const tool = (name, config, action) => server.registerTool(name, {
    ...config,
    annotations: { readOnlyHint: false, destructiveHint: false, openWorldHint: false, ...config.annotations },
  }, inOrder(action));

  tool('list_templates', {
    title: 'ひな形の一覧',
    description: 'ひな形と、それぞれの設定、利用者が加えた書体、原稿の記法を返す。saved が true のひな形は、利用者が保存したもの。',
    inputSchema: z.object({}),
    annotations: { readOnlyHint: true },
  }, async () => reply({
    templates: [
      ...Object.entries(TEMPLATES).map(([id, template]) => ({ id, ...template })),
      ...(await documents.templates()).map(({ name, settings }) => ({ id: name, title: name, saved: true, settings })),
    ],
    fonts: (await userFonts()).map(describeFont),
    notation: NOTATION,
  }));

  tool('add_font', {
    title: '書体を加える',
    description: '利用者のパソコンにある OTF、TTF、TTC の書体を加え、設定の bodyFont、headingFont、latinFont で使う name を返す。太字も使うときは、同じ書体の太字のファイルも加える。japanese が false の書体は英数字だけに使われ、和文は同梱の書体で組む。PDF に入れることを許していない書体は加えられない。',
    inputSchema: z.object({ path: z.string().min(1).describe('書体のファイルの場所。絶対パスか、~/ で始まるパス') }),
  }, async ({ path }) => reply({ fonts: (await documents.addFont(path, (bytes) => engine.readFont(bytes))).map(describeFont) }));

  tool('save_template', {
    title: 'ひな形を保存する',
    description: '文書の書式（用紙、書体、色など）を、ほかの文書でも使えるひな形として保存する。原稿、題名、副題、作成者、日付は含めない。ブラウザーのデモなどで書き出したひな形のファイルを加えるときは、document の代わりに path を指定する。',
    inputSchema: z.object({
      name: Name.describe('ひな形の名前').optional(),
      document: Name.optional().describe('元にする文書の名前。name も指定する'),
      path: z.string().min(1).optional().describe('ひな形のファイルの場所。name を省くと、ファイルの中の名前にする'),
    }),
  }, async ({ name, document, path }) => {
    if ((document === undefined) === (path === undefined)) throw new Error('document か path のどちらか一つを指定してください。');
    if (document !== undefined && !name) throw new Error('name に、ひな形の名前を指定してください。');
    const source = path === undefined ? await documents.read(document) : await documents.readTemplate(path);
    const id = name ?? source.name;
    if (Object.hasOwn(TEMPLATES, id)) throw new Error(`「${id}」は初めからあるひな形の名前なので、使えません。`);
    const { settings } = await documents.saveTemplate(id, source.settings);
    return reply({ id, settings });
  });

  tool('create_document', {
    title: '文書を作る',
    description: `ひな形と原稿から文書を作り、保存する。ページ数と直すべき点を返す。\n\n${NOTATION}`,
    inputSchema: z.object({
      name: Name,
      template: z.string().min(1).describe('ひな形の id。report は A4 横書き、booklet は A5 縦書き、notice は A4 一枚の案内。利用者が保存したひな形は、list_templates の id で指定する'),
      text: z.string().min(1).max(500_000).describe('原稿の全文'),
      settings: SomeSettings.optional().describe('ひな形から変える設定だけを指定する'),
    }),
    outputSchema: Layout.extend({ name: z.string() }),
  }, async ({ name, template, text, settings }) => {
    const content = { settings: { ...PARTS, ...await findTemplate(template), ...settings }, text };
    // 組めない設定の文書を残さないよう、先に組む。
    const result = await layout(name, content);
    await documents.create(name, content);
    return reply({ name, ...result });
  });

  tool('get_document', {
    title: '文書を読む',
    description: '保存した文書の原稿、設定、ページ数、直すべき点を返す。以前に作った文書の続きを始めるときに使う。',
    inputSchema: z.object({ name: Name }),
    annotations: { readOnlyHint: true },
  }, async ({ name }) => {
    const document = await documents.read(name);
    return reply({ name, settings: document.settings, text: document.text, ...await layout(name, document) });
  });

  tool('update_document', {
    title: '文書を直す',
    description: '文書の設定か原稿を変え、保存する。ページ数と直すべき点を返す。原稿の一部を直すときは edits を使う。',
    inputSchema: z.object({
      name: Name,
      settings: SomeSettings.optional().describe('変える設定だけを指定する'),
      edits: z.array(z.object({
        find: z.string().min(1).describe('原稿の中で一か所だけに一致する文字列'),
        replace: z.string().describe('置き換える文字列。空にすると削除する'),
      })).optional().describe('原稿の一部の置き換え。上から順に行う'),
      text: z.string().min(1).max(500_000).optional().describe('原稿の全文を入れ替えるときに指定する。edits とは同時に使えない'),
    }),
    outputSchema: Layout.extend({ name: z.string() }),
    annotations: { destructiveHint: true },
  }, async ({ name, settings, edits, text }) => {
    if (text !== undefined && edits) throw new Error('text と edits は同時に使えません。');
    const document = await documents.read(name);
    const changed = { ...document, settings: { ...document.settings, ...settings }, text: text ?? applyEdits(document.text, edits ?? []) };
    const result = await layout(name, changed);
    await documents.write(name, changed);
    return reply({ name, ...result });
  });

  tool('add_image', {
    title: '画像を加える',
    description: '利用者のパソコンにある JPEG か PNG の画像を、文書に加える。返った markup を、原稿の置きたい場所に update_document で入れる。会話に添付された画像は読めないので、ファイルの場所を利用者に尋ねる。',
    inputSchema: z.object({ name: Name, path: z.string().min(1).describe('画像のファイルの場所。絶対パスか、~/ で始まるパス') }),
  }, async ({ name, path }) => {
    const image = await documents.addImage(name, path, (bytes) => engine.checkImage(bytes));
    return reply({ image, markup: `![説明](${image})` });
  });

  tool('render_preview', {
    title: '紙面を見る',
    description: '指定したページを画像で返す。PDF と同じ紙面になる。',
    inputSchema: z.object({
      name: Name,
      pages: z.array(z.int().min(1)).min(1).max(4).default([1]).describe('見るページ。1 から数え、一度に 4 ページまで'),
      width: z.int().min(300).max(2000).default(900).describe('画像の幅（画素）。細かな文字を確かめるときは大きくする'),
    }),
    annotations: { readOnlyHint: true },
  }, async ({ name, pages, width }) => {
    await layout(name, await documents.read(name));
    return {
      content: pages.flatMap((page) => [
        { type: 'text', text: `${page} ページ目` },
        { type: 'image', mimeType: 'image/png', data: engine.png(page, width).toString('base64') },
      ]),
    };
  });

  tool('export_pdf', {
    title: 'PDF を保存する',
    description: '文書を PDF にし、文書と同じフォルダーに保存する。保存した場所を返す。同じ文書の前の PDF は置き換える。',
    inputSchema: z.object({ name: Name }),
    annotations: { destructiveHint: true, idempotentHint: true },
  }, async ({ name }) => {
    const document = await documents.read(name);
    const result = await layout(name, document);
    const path = await documents.writePdf(name, document, engine.pdf());
    const value = { path, ...result };
    return withFile(value);
  });

  tool('export_press_pdf', {
    title: '入稿用の PDF を保存する',
    description: '印刷所に渡す PDF を PDF/X-4 の形式で作り、文書と同じフォルダーに「名前_入稿用.pdf」として保存する。色を CMYK に変え、端に届く写真と色を塗り足しまで広げ、トンボを付ける。画像の解像度の不足、端に近すぎる文字、中綴じに合わないページ数を issues で返すので、利用者に伝えて直す。塗り足し、トンボ、色の定義に印刷所の指定があれば、それに合わせる。',
    inputSchema: z.object({
      name: Name,
      bleed: z.number().min(0).max(20).default(3).describe('塗り足しの幅（mm）。国内では 3 mm が多い'),
      marks: z.boolean().default(true).describe('トンボを付ける。印刷所が不要としているときは false'),
      profile: z.string().min(1).optional().describe('印刷所から受け取った CMYK の ICC プロファイルの場所。絶対パスか、~/ で始まるパス。省くと Japan Color 2011 Coated（コート紙）'),
    }),
    annotations: { destructiveHint: true, idempotentHint: true },
  }, async ({ name, bleed, marks, profile }) => {
    const document = await documents.read(name);
    const result = await layout(name, document);
    const own = profile && (await readUserFile(profile, 20e6, '色の定義のファイルが大きすぎます。20 MB までのファイルを使ってください。')).bytes;
    const made = engine.pressPdf({ bleed, marks, date: new Date() }, own);
    const issues = [...result.issues.filter(({ kind }) => kind !== 'missing_image'), ...engine.pressIssues()];
    if (result.pages > 4 && result.pages % 4) issues.push({ kind: 'page_count', message: `中綴じの冊子にするなら、ページ数を 4 の倍数にします。あと ${4 - result.pages % 4} ページ必要です。ほかのとじ方なら、このままで構いません。` });
    const path = await documents.writePdf(name, document, made.bytes, true);
    return withFile({ path, colorProfile: made.profile, ...result, issues });
  });

  return server;
}

serveStdio(createServer);

// ビルドしたサーバーを、AI エージェントと同じように標準入出力で使って確かめる。
import assert from 'node:assert/strict';
import { execFileSync } from 'node:child_process';
import { existsSync, mkdtempSync, readdirSync, readFileSync, rmSync, writeFileSync } from 'node:fs';
import { tmpdir } from 'node:os';
import { dirname, join, resolve } from 'node:path';
import { after, test } from 'node:test';
import { fileURLToPath } from 'node:url';
import { Client } from '@modelcontextprotocol/client';
import { StdioClientTransport } from '@modelcontextprotocol/client/stdio';

const root = resolve(dirname(fileURLToPath(import.meta.url)), '../../..');
const folder = mkdtempSync(join(tmpdir(), 'kumi-mcp-'));
const client = new Client({ name: 'kumi-test', version: '1.0.0' });
await client.connect(new StdioClientTransport({ command: process.execPath, args: [join(root, 'dist/mcp/server.js'), folder] }));
after(async () => {
  await client.close();
  rmSync(folder, { recursive: true });
});

async function call(name, args) {
  const result = await client.callTool({ name, arguments: args });
  assert.ok(!result.isError, result.content[0]?.text);
  return result;
}
const value = async (...args) => (await call(...args)).structuredContent;
async function refused(name, args, message) {
  let text;
  try {
    const result = await client.callTool({ name, arguments: args });
    assert.ok(result.isError);
    text = result.content[0].text;
  } catch (error) {
    if (error instanceof assert.AssertionError) throw error;
    text = error.message;
  }
  assert.match(text, message);
}
const sample = (name) => readFileSync(join(root, `examples/web/site/samples/${name}.txt`), 'utf8');

test('道具と使い方を伝える', async () => {
  const { tools } = await client.listTools();
  const manifest = JSON.parse(readFileSync(join(root, 'dist/mcp/manifest.json')));
  assert.deepEqual(tools.map((tool) => tool.name), manifest.tools.map((tool) => tool.name));
  assert.match(client.getInstructions(), /render_preview/);
});

test('どのひな形でも、見本の原稿を問題なく組める', async () => {
  const { templates } = await value('list_templates', {});
  for (const { id } of templates) {
    for (const name of ['booklet', 'report']) {
      const { issues } = await value('create_document', { name: `${id} ${name}`, template: id, text: sample(name) });
      assert.deepEqual(issues.filter(({ kind }) => kind !== 'short_last_page'), []);
    }
  }
});

test('原稿から作り、直し、見て、PDF にする', async () => {
  const name = '議事録';
  const first = await value('create_document', { name, template: 'report', text: '# 議事録\n[決定](a)は次のとおりです。\n\n- 予算を承認する😀' });
  assert.deepEqual(first.issues.map(({ kind }) => kind), ['unsupported_markup', 'missing_glyph']);
  const second = await value('update_document', {
    name,
    settings: { direction: 'vertical', paper: { width: 100, height: 150 } },
    edits: [{ find: '[決定](a)', replace: '《《決定》》' }, { find: '😀', replace: '。' }],
  });
  assert.deepEqual(second.issues, []);
  const { content } = await call('render_preview', { name, width: 500 });
  const image = Buffer.from(content[1].data, 'base64');
  assert.deepEqual([image.readUInt32BE(16), image.readUInt32BE(20)], [500, 750]);

  const { path } = await value('export_pdf', { name });
  assert.equal(path, join(folder, '議事録.pdf'));
  assert.match(execFileSync('pdfinfo', [path]).toString(), /Pages:\s+1\n[^]*Page size:\s+283\.4\d* x 425\.1/);
  assert.match(execFileSync('pdftotext', ['-raw', path, '-']).toString().replace(/\s/g, ''), /予算を承認する。/);
  // 直した後の PDF で、前の PDF を置き換える。
  await call('update_document', { name, settings: { paper: 'A5' } });
  await call('export_pdf', { name });
  assert.match(execFileSync('pdfinfo', [path]).toString(), /Page size:\s+419/);

  // 同じ場所に置かれた別の PDF は残す。
  writeFileSync(path, 'ほかの PDF');
  await refused('export_pdf', { name }, /この文書から作ったものではない/);
  assert.equal(readFileSync(path, 'utf8'), 'ほかの PDF');

  const saved = await value('get_document', { name });
  assert.equal(saved.settings.paper, 'A5');
  assert.equal(saved.text, '# 議事録\n《《決定》》は次のとおりです。\n\n- 予算を承認する。');
  assert.deepEqual(readdirSync(folder).filter((file) => file.endsWith('.tmp')), []);
});

test('太字、色、番号付きの箇条書きを使う', async () => {
  const name = '書式';
  const text = '# 書式\n**太字**と[赤い字]{赤}\n1. 一つ目\n  - 内側\n1. 二つ目\n- **注意**';
  const made = await value('create_document', { name, template: 'report', text, settings: { headingColor: '#0b4f9e' } });
  assert.deepEqual(made.issues, []);
  const { path } = await value('export_pdf', { name });
  const found = execFileSync('pdftotext', ['-layout', path, '-']).toString();
  assert.match(found, /太字と赤い字[^]*1\.\s*一つ目[^]*内側[^]*2\.\s*二つ目/);
  assert.match(execFileSync('pdffonts', [path]).toString(), /Bold[^]*Regular|Regular[^]*Bold/);
  // 大きさ、書体、リンク、引用も使える。
  const styled = await value('update_document', { name, text: '[**大**]{赤 size=150% font=ゴシック}と[案内](https://example.com/a_(b))\n> 引用した文。' });
  assert.deepEqual(styled.issues.filter(({ kind }) => kind === 'unsupported_markup'), []);
  const bytes = readFileSync((await value('export_pdf', { name })).path);
  assert.ok(bytes.includes('(https://example.com/a_') && bytes.includes('/URI'));
  const wrong = await value('update_document', { name, text: '[色]{ピンク}<b>太字</b>' });
  assert.deepEqual(wrong.issues.map(({ kind }) => kind), ['unsupported_markup', 'unsupported_markup']);

  // 見出しの色がなかったころに保存した文書も読める。
  const file = join(folder, `${name}.kumi.json`);
  const old = JSON.parse(readFileSync(file, 'utf8'));
  delete old.settings.headingColor;
  writeFileSync(file, JSON.stringify(old));
  assert.equal((await value('get_document', { name })).settings.headingColor, '#000000');
});

test('表と画像を入れる', async () => {
  const name = '図表';
  await call('create_document', { name, template: 'report', text: '# 図表\n| 品名 | 数 |\n|---|--:|\n| りんご | 1,200 |\n終わり。' });
  // 試しに使う画像は、紙面を書き出して作る。
  const { content } = await call('render_preview', { name, width: 1200 });
  const source = join(folder, '元の画像 (1).png');
  writeFileSync(source, Buffer.from(content[1].data, 'base64'));
  const { image, markup } = await value('add_image', { name, path: source });
  assert.equal(image, '元の画像 _1_.png');
  assert.equal((await value('add_image', { name, path: source })).image, image);
  // 元の画像がなくなっても使える。
  rmSync(source);
  const edits = [{ find: '終わり。', replace: `${markup}{width=50%}\n終わり。` }];
  const issues = async () => (await value('get_document', { name })).issues.map(({ kind }) => kind);
  assert.deepEqual((await value('update_document', { name, edits })).issues, []);
  const { path } = await value('export_pdf', { name });
  assert.match(execFileSync('pdfimages', ['-list', path]).toString(), /image\s+1200\s+1697/);
  assert.match(execFileSync('pdftotext', ['-layout', path, '-']).toString(), /りんご\s+1,200/);
  await call('update_document', { name, edits: [{ find: image, replace: 'ない.png' }] });
  assert.deepEqual(await issues(), ['missing_image']);

  const broken = join(folder, 'broken.png');
  writeFileSync(broken, Buffer.from([0x89, 0x50, 0x4e, 0x47, 1, 2, 3]));
  await refused('add_image', { name, path: broken }, /画像/);
  await refused('add_image', { name, path: join(root, 'README.md') }, /JPEG と PNG/);
  await refused('add_image', { name, path: join(folder, 'none.png') }, /読めませんでした/);
  assert.deepEqual(readdirSync(join(folder, `${name}.images`)), [image]);
});

test('表の列の幅を決め、セルをつなぎ、つなげないセルを知らせる', async () => {
  // 説明にある例が、そのまま使えることも確かめる。
  const { notation } = await value('list_templates', {});
  const [example] = notation.match(/「\| 区分 .+?「\|---.+?」/);
  const header = [...example.matchAll(/「(.+?)」/g)].map(([, row]) => row).join('\n').replace('|---|', '|--- 40%|');
  const kinds = async (name, text) => (await value('create_document', { name, template: 'report', text })).issues.map(({ kind }) => kind).filter((kind) => kind !== 'short_last_page');
  assert.deepEqual(await kinds('結合', `${header}\n| 本館 | 3,210 | 3,480 |\n| ^ | 記号 | \\< |`), []);
  const { path } = await value('export_pdf', { name: '結合' });
  const text = execFileSync('pdftotext', ['-layout', path, '-']).toString();
  assert.match(text, /記号 +</);
  assert.doesNotMatch(text, /\^|%|---/);
  assert.deepEqual(await kinds('つなげない', '| 品 | 数 |\n|---|--:|\n| ^ | 1 |'), ['broken_merge']);
});

test('表紙、目次、柱を付ける', async () => {
  const name = '年次報告';
  const text = `# 年次報告\n## 概要\n${'本文です。\n'.repeat(60)}### 数字\n本文。\n## 課題\n本文。\n===\n## 付録\n本文。`;
  const settings = { cover: true, subtitle: '2026年度', author: '運営課', date: '2027年1月', contents: true, chapterBreaks: true, runningHead: 'both' };
  const { headings, pages } = await value('create_document', { name, template: 'report', text, settings });
  assert.deepEqual(headings, [
    { text: '概要', depth: 0, page: 3 }, { text: '数字', depth: 1, page: 4 }, { text: '課題', depth: 0, page: 5 }, { text: '付録', depth: 0, page: 6 },
  ]);
  assert.equal(pages, 6);
  const { path } = await value('export_pdf', { name });
  const read = (page) => execFileSync('pdftotext', ['-layout', '-f', page, '-l', page, path, '-']).toString();
  assert.match(read('1'), /年次報告\s+2026\s*年度[^]*2027\s*年\s*1\s*月\s+運営課/);
  assert.match(read('2'), /目次\s+概要\s+2\s+数字\s+3\s+課題\s+4\s+付録\s+5/);
  assert.match(read('4'), /^\s*年次報告\s+概要/);
  await value('update_document', { name, settings: { cover: true, title: '' }, text: '本文だけ' });
  const { issues } = await value('get_document', { name });
  assert.deepEqual(issues.map(({ kind }) => kind), ['untitled_cover', 'empty_contents', 'short_last_page']);
});

test('利用者の書体、色、ひな形を使う', async () => {
  const font = join(root, 'examples/web/engine/tests/fonts/KumiTest.ttf');
  const { fonts } = await value('add_font', { path: font });
  assert.deepEqual(fonts, [{ name: '組みの検査', weight: 400, variable: true, japanese: false }]);
  // 同じファイルを二度加えても、増やさない。
  await call('add_font', { path: font });
  assert.deepEqual(readdirSync(join(folder, 'fonts')), ['KumiTest.ttf']);
  await refused('add_font', { path: join(root, 'README.md') }, /書体のファイルではありません/);

  // ブラウザーのデモが書き出すものと同じ内容のファイル。
  const path = join(root, 'examples/web/tests/template.json');
  const { settings } = JSON.parse(readFileSync(path));
  assert.equal((await value('save_template', { path })).id, '会社の報告書');
  const listed = await value('list_templates', {});
  assert.deepEqual(listed.fonts, fonts);
  const saved = listed.templates.find(({ id }) => id === '会社の報告書');
  assert.ok(saved.saved);
  for (const [name, wanted] of Object.entries(settings)) assert.deepEqual(saved.settings[name], wanted);

  const name = '会社の資料';
  const text = '# Title 見出し\n[ABC]{社の赤}の本文と[別]{社の青}\n- 項目';
  const first = await value('create_document', { name, template: '会社の報告書', text, settings: { title: '題名', author: '作成者' } });
  assert.deepEqual(first.issues.map(({ kind, text }) => [kind, text]), [['missing_font', 'Noto Serif JP'], ['unsupported_markup', '[別]{社の青}']]);
  const second = await value('update_document', { name, settings: { bodyFont: 'mincho', colors: [...settings.colors, { name: '社の青', value: '#003a70' }] } });
  assert.deepEqual(second.issues, []);
  const { path: pdf } = await value('export_pdf', { name });
  assert.match(execFileSync('pdffonts', [pdf]).toString(), /KumiTest/);

  // 文書から作ったひな形には、その文書だけの設定を入れない。
  await call('save_template', { name: '青', document: name });
  const file = JSON.parse(readFileSync(join(folder, 'templates/青.json')));
  assert.equal(file.settings.colors.length, 2);
  for (const content of ['title', 'author', 'text']) assert.ok(!(content in file.settings));
  await refused('save_template', { name: '青', document: name }, /すでにあります/);
  await refused('save_template', { name: 'report', document: name }, /使えません/);
  await refused('save_template', { name: '赤' }, /どちらか一つ/);
  await refused('create_document', { name: '別の資料', template: 'ない', text }, /ひな形はありません/);
});

test('表の数値をグラフにし、読めないグラフを知らせる', async () => {
  const rows = '| 月 | 本館 | 分館 |\n|---|--:|--:|\n| 4月 | 1,200 | 800 |\n| 5月 | 1,500 | 700 |';
  const kinds = ['棒グラフ', '横棒グラフ', '積み上げ棒グラフ', '折れ線グラフ'];
  const text = kinds.map((kind) => `[${kind}]{width=60%}\n\n${rows}`).join('\n');
  const { issues } = await value('create_document', { name: 'グラフ', template: 'report', text });
  assert.deepEqual(issues.filter(({ kind }) => kind !== 'short_last_page'), []);
  const { path } = await value('export_pdf', { name: 'グラフ' });
  assert.match(execFileSync('pdftotext', [path, '-']).toString(), /1,500/);

  const bad = await value('create_document', { name: '直すグラフ', template: 'report', text: `[円グラフ] 比べる\n${rows}\n| 合計 | 未定 | 10 |\n本文\n[レーダーチャート] 使えない\n${rows}` });
  assert.deepEqual(bad.issues.map(({ kind }) => kind).filter((kind) => kind !== 'short_last_page').sort(), ['broken_chart', 'extra_columns', 'not_a_number', 'total_slice']);
  const alone = await value('create_document', { name: '表のないグラフ', template: 'report', text: '[棒グラフ] 題名\n本文' });
  assert.equal(alone.issues[0].kind, 'broken_chart');
});

test('囲み記事を置き、閉じていない囲みと重なりを知らせる', async () => {
  const body = '本文は囲みをよけて流れます。'.repeat(80);
  const box = (place) => `[囲み]{${place}}\n中の文章。\n[囲み終わり]`;
  const kinds = async (name, text) => (await value('create_document', { name, template: 'report', text })).issues.map(({ kind }) => kind).filter((kind) => kind !== 'short_last_page');
  assert.deepEqual(await kinds('囲み', `# 題名\n${box('x=右 y=上 width=40%')}\n${body}`), []);
  assert.deepEqual(await kinds('重なり', `${box('x=右 y=上')}\n${box('x=右 y=上')}\n${body}`), ['frame_overlap']);
  assert.deepEqual(await kinds('ページ違い', `${body}\n${box('page=8')}`), ['frame_page']);
  assert.deepEqual(await kinds('閉じない', `[囲み] 題名\n${body}`), ['broken_box']);
  assert.deepEqual(await kinds('入れ子', `[囲み] 外\n${box('x=左')}\n[囲み終わり]\n${body}`), ['broken_box', 'broken_box']);
});

test('入稿用の PDF を、普通の PDF とは別に保存する', async () => {
  const name = '入稿';
  // 一画素だけの画像を紙面いっぱいに敷き、解像度の不足を知らせることも確かめる。
  const photo = join(folder, '点.png');
  writeFileSync(photo, Buffer.from('iVBORw0KGgoAAAANSUhEUgAAAAEAAAABCAIAAACQd1PeAAAADElEQVR4nGP4z8AAAAMBAQDJ/pLvAAAAAElFTkSuQmCC', 'base64'));
  await call('create_document', { name, template: 'booklet', text: '本文' });
  const { image } = await value('add_image', { name, path: photo });
  await call('update_document', { name, text: `![](${image}){全面 page=1}\n${'===\n本文\n'.repeat(5)}` });
  const plain = await value('export_pdf', { name });
  const made = await value('export_press_pdf', { name });
  assert.equal(made.path, join(folder, '入稿_入稿用.pdf'));
  const about = (path) => execFileSync('pdfinfo', ['-box', path]).toString();
  // A5 に、塗り足しとトンボの分の 15 mm を四方に加えた大きさ。
  assert.match(about(made.path), /MediaBox:\s+0\.00\s+0\.00\s+504\.5\d\s+680\.3\d[^]*PDF subtype:\s+PDF\/X-4/);
  assert.match(about(plain.path), /MediaBox:\s+0\.00\s+0\.00\s+419/);
  assert.equal(made.colorProfile, 'Japan Color 2011 Coated');
  assert.deepEqual(made.issues.filter(({ kind }) => ['low_resolution', 'page_count'].includes(kind)).map(({ kind, page }) => [kind, page]), [['low_resolution', 1], ['page_count', undefined]]);

  // 印刷所の指定に合わせ、前の入稿用の PDF を置き換える。
  const profile = join(root, 'examples/web/engine/tests/press/test-cmyk.icc');
  const own = await value('export_press_pdf', { name, bleed: 5, marks: false, profile });
  assert.equal(own.colorProfile, 'Kumi test CMYK');
  assert.match(about(own.path), /MediaBox:\s+0\.00\s+0\.00\s+447\.8\d/);
  await refused('export_press_pdf', { name, profile: photo }, /CMYK/);
  await refused('export_press_pdf', { name, profile: join(folder, 'none.icc') }, /読めませんでした/);
  await refused('export_press_pdf', { name, bleed: 30 }, /bleed/);
  writeFileSync(own.path, 'ほかの PDF');
  await refused('export_press_pdf', { name }, /この文書から作ったものではない/);
});

test('使えない指定は理由を示し、ファイルを変えない', async () => {
  const name = '確認';
  await call('create_document', { name, template: 'booklet', text: '春。春。' });
  const before = readFileSync(join(folder, `${name}.kumi.json`), 'utf8');
  await refused('create_document', { name, template: 'booklet', text: '別の原稿' }, /すでにあります/);
  await refused('update_document', { name, edits: [{ find: '春', replace: '夏' }] }, /2 か所/);
  await refused('update_document', { name, settings: { marginSide: 70 } }, /余白/);
  await refused('update_document', { name, settings: { font: 'x' } }, /font/);
  await refused('render_preview', { name, pages: [2] }, /全 1 ページ/);
  assert.equal(readFileSync(join(folder, `${name}.kumi.json`), 'utf8'), before);
  await refused('create_document', { name: '失敗', template: 'booklet', text: '本文', settings: { marginBottom: 0 } }, /ページ番号/);
  assert.ok(!existsSync(join(folder, '失敗.kumi.json')));
  await refused('get_document', { name: '../外' }, /記号/);
  await refused('get_document', { name: 'ない' }, /ありません/);

  const other = join(folder, `${name}.pdf`);
  writeFileSync(other, 'ほかの PDF');
  await refused('export_pdf', { name }, /この文書から作ったものではない/);
  assert.equal(readFileSync(other, 'utf8'), 'ほかの PDF');
});

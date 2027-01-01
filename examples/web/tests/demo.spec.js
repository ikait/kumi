const { test, expect } = require('playwright/test');
const { execFileSync } = require('child_process');
const fs = require('fs');
const path = require('path');
const { pathToFileURL } = require('url');

const root = path.resolve(__dirname, '../../..');

async function ready(page, url = '/') {
  const problems = [];
  page.on('pageerror', (error) => problems.push(error.message));
  await page.goto(url);
  await openAll(page);
  return problems;
}

/** 畳んである欄をすべて開き、案内を閉じる。 */
async function openAll(page) {
  await expect(page.locator('#save')).toBeEnabled({ timeout: 30_000 });
  await page.evaluate(() => {
    closeWelcome();
    for (const id of narrow.matches ? [] : ['source', 'panel']) toggle(id, true);
    for (const part of document.querySelectorAll('#panel details')) part.open = true;
  });
}

/** 一覧を開いて選ぶ。 */
async function choose(page, id) {
  await page.evaluate((id) => document.querySelector(id).closest('[popover]').showPopover(), id);
  await page.click(id);
}

/** 紙面の選択を外し、右の欄を体裁に戻す。 */
const leave = (page) => page.evaluate(() => stopEditing());

const pickColor = async (page, name) => {
  await page.click('#page-color');
  await page.locator('#page-colors').getByRole('button', { name, exact: true }).click();
};

/** 設定を変えた後、組み直しが終わるまで待つ。 */
async function settled(page) {
  // 遅い環境でも、組み直しを始める予約より後に確かめるよう、ページの中で待つ。
  await page.evaluate(async () => {
    await new Promise((done) => { setTimeout(done, 250); });
    await running;
  });
}

async function savePdf(page, info) {
  const [download] = await Promise.all([page.waitForEvent('download'), page.click('#save')]);
  const file = info.outputPath('saved.pdf');
  await download.saveAs(file);
  return { file, name: download.suggestedFilename() };
}

/** 画面の 1 ページ目と PDF の 1 ページ目を同じ大きさの画像にし、インクの位置を比べる。 */
async function inkDifference(page, file, info) {
  const width = 1600;
  const image = info.outputPath('pdf');
  execFileSync('pdftoppm', ['-png', '-singlefile', '-scale-to-x', String(width), '-scale-to-y', '-1', file, image]);
  return page.evaluate(async ({ width, png }) => {
    const bitmap = await createImageBitmap(await (await fetch(`data:image/png;base64,${png}`)).blob());
    const canvas = document.createElement('canvas');
    draw(canvas, sheet.pages[0], width / devicePixelRatio);
    // 描画の細かな違いをならすため、8 画素四方ごとの濃さで比べる。
    const inks = [canvas, bitmap].map((source) => {
      const small = new OffscreenCanvas(width, Math.min(canvas.height, bitmap.height));
      const context = small.getContext('2d');
      context.drawImage(source, 0, 0);
      const { data } = context.getImageData(0, 0, small.width, small.height);
      const cells = new Map();
      for (let i = 0; i < data.length; i += 4) {
        const pixel = i / 4;
        const cell = `${Math.floor((pixel % width) / 8)}/${Math.floor(pixel / width / 8)}`;
        cells.set(cell, (cells.get(cell) ?? 0) + 255 - data[i]);
      }
      return cells;
    });
    let [difference, total] = [0, 0];
    for (const [cell, ink] of inks[0]) {
      difference += Math.abs(ink - (inks[1].get(cell) ?? 0));
      total += ink;
    }
    return { difference: difference / total, total };
  }, { width, png: fs.readFileSync(`${image}.png`).toString('base64') });
}

for (const [preset, size] of [['booklet', '419.5'], ['report', '595.2']]) {
  test(`${preset}: 画面と PDF が一致する`, async ({ page }, info) => {
    const problems = await ready(page);
    await page.evaluate((name) => openSample(name), preset);
    // 挿絵の濃さで、文字の位置の違いが目立たなくなるのを防ぐ。
    await page.evaluate(() => { $('text').value = $('text').value.replace(/!\[\].*\n/, ''); changed(0); });
    await settled(page);
    await expect(page.locator('#warning')).toBeHidden();
    const { file, name } = await savePdf(page, info);
    expect(name).toMatch(/.+\.pdf$/);
    const about = execFileSync('pdfinfo', [file]).toString();
    expect(about).toContain(`Page size:       ${size}`);
    expect(Number(about.match(/Pages:\s+(\d+)/)[1])).toBe(await page.locator('.page').count());
    const { difference, total } = await inkDifference(page, file, info);
    expect(total).toBeGreaterThan(100_000);
    expect(difference).toBeLessThan(0.2);
    // 比べ方そのものが、行のずれを見つけられることも確かめる。
    await page.locator('[name=lineHeight]').fill('1.8');
    await settled(page);
    expect((await inkDifference(page, file, info)).difference).toBeGreaterThan(0.5);
    expect(problems).toEqual([]);
  });
}

test('貼り付けた文章と設定が紙面に反映され、次に開いたときも残る', async ({ page }) => {
  await ready(page);
  await page.fill('#text', '# 題名\n春はあけぼの。やうやう白くなりゆく山ぎは。');
  await settled(page);
  expect(await page.evaluate(() => sheet.pages[0].text)).toContain('春はあけぼの。');
  await page.check('[name=direction][value=horizontal]');
  await page.selectOption('[name=paper]', 'custom');
  await page.fill('[name=width]', '100');
  await page.fill('[name=height]', '80');
  await settled(page);
  expect(await page.evaluate(() => [sheet.vertical, Math.round(sheet.width), Math.round(sheet.height)])).toEqual([false, 283, 227]);
  await page.reload();
  await openAll(page);
  await expect(page.locator('#text')).toHaveValue(/春はあけぼの/);
  await expect(page.locator('[name=width]')).toHaveValue('100');
  // 自分の文章は、ひな形を替えても消さない。
  await page.click('[data-preset=report]');
  await settled(page);
  await expect(page.locator('#text')).toHaveValue(/春はあけぼの/);
});

/** ブラウザーで絵を描き、画像のファイルにする。 */
async function picture(page, type) {
  const data = await page.evaluate((type) => {
    const canvas = document.createElement('canvas');
    [canvas.width, canvas.height] = [800, 400];
    const context = canvas.getContext('2d');
    context.fillStyle = '#235';
    context.fillRect(0, 0, 800, 400);
    context.fillStyle = '#fff';
    context.fillRect(100, 100, 200, 200);
    return canvas.toDataURL(type).split(',')[1];
  }, type);
  return Buffer.from(data, 'base64');
}

test('表と画像を入れると、画面と PDF の両方に出て、次に開いたときも残る', async ({ page }, info) => {
  const problems = await ready(page);
  await page.click('[data-preset=report]');
  await page.fill('#text', '# 図表');
  await choose(page, '#add-table');
  await page.setInputFiles('#image-file', [
    { name: '写真.jpg', mimeType: 'image/jpeg', buffer: await picture(page, 'image/jpeg') },
    { name: '写真(2).webp', mimeType: 'image/webp', buffer: await picture(page, 'image/webp') },
  ]);
  await expect(page.locator('#text')).toHaveValue(/\| 二つ目 \|.*\n!\[\]\(写真\.jpg\)\n!\[\]\(写真_2_\.webp\)$/);
  await settled(page);
  await expect(page.locator('#warning')).toBeHidden();
  expect(await page.evaluate(() => sheet.pages.flatMap((page) => page.images).length)).toBe(2);
  const { file } = await savePdf(page, info);
  expect(execFileSync('pdfimages', ['-list', file]).toString().match(/ 800 +400 /g)).toHaveLength(2);
  expect((await inkDifference(page, file, info)).difference).toBeLessThan(0.05);

  await page.reload();
  await openAll(page);
  await expect(page.locator('#warning')).toBeHidden();
  expect(await page.evaluate(() => sheet.pages.flatMap((page) => page.images).length)).toBe(2);
  await page.getByRole('button', { name: '写真.jpg を消す' }).click();
  await expect(page.locator('#text')).not.toHaveValue(/写真\.jpg/);
  await page.locator('#text').fill('![](ない.png)');
  await expect(page.locator('#warning')).toContainText('画像が見つかりません: ない.png');
  await page.setInputFiles('#image-file', { name: 'x.png', mimeType: 'image/png', buffer: Buffer.from('broken') });
  await expect(page.locator('#warning')).toContainText('読み込めませんでした');
  expect(problems).toEqual([]);
});

test('太字、色、箇条書きのボタンで原稿を変え、画面と PDF に同じ色で出す', async ({ page }, info) => {
  await ready(page);
  await page.click('[data-preset=report]');
  await page.click('[data-palette^="#000000"]');
  const text = page.locator('#text');
  await text.fill('# 題名\n大事な予定\n一つ目\n二つ目');
  const select = (start, end) => text.evaluate((field, range) => { field.focus(); field.setSelectionRange(...range); }, [start, end]);
  await select(5, 8);
  await page.click('#page-bold');
  await pickColor(page, '赤');
  await expect(text).toHaveValue('# 題名\n[**大事な**]{赤}予定\n一つ目\n二つ目');
  const end = (await text.inputValue()).length;
  await select(end - 7, end);
  await page.click('#text-tools [data-kind=number]');
  await expect(text).toHaveValue(/予定\n1\. 一つ目\n2\. 二つ目$/);
  await page.click('#text-tools [data-kind=number]');
  await expect(text).toHaveValue(/予定\n一つ目\n二つ目$/);
  // 行末の改行まで選んでも、次の行は変えない。
  await select(end - 7, end - 3);
  await page.click('#text-tools [data-kind=number]');
  await expect(text).toHaveValue(/予定\n1\. 一つ目\n二つ目$/);
  await page.click('#text-tools [data-kind=number]');
  await select(end - 7, end);
  await page.click('#text-tools [data-kind=bullet]');
  await expect(text).toHaveValue(/予定\n- 一つ目\n- 二つ目$/);
  await page.locator('[name=headingColor]').fill('#0b4f9e');
  await settled(page);
  expect(await page.evaluate(() => sheet.pages[0].colors.map(([, color]) => color))).toEqual(['#0b4f9e', '#c00000', '#000000']);
  // 赤と青の画素が、画面と PDF の両方にある。
  const { file } = await savePdf(page, info);
  const image = info.outputPath('colors');
  execFileSync('pdftoppm', ['-png', '-singlefile', '-r', '100', file, image]);
  const found = await page.evaluate(async (png) => {
    const bitmap = await createImageBitmap(await (await fetch(`data:image/png;base64,${png}`)).blob());
    const canvas = document.createElement('canvas');
    draw(canvas, sheet.pages[0], 827 / devicePixelRatio);
    return [canvas, bitmap].map((source) => {
      const copy = new OffscreenCanvas(source.width, source.height);
      const context = copy.getContext('2d');
      context.drawImage(source, 0, 0);
      const { data } = context.getImageData(0, 0, copy.width, copy.height);
      let [red, blue] = [0, 0];
      for (let i = 0; i < data.length; i += 4) {
        if (data[i] > 150 && data[i + 1] < 60 && data[i + 2] < 60) red++;
        if (data[i] < 60 && data[i + 2] > 130) blue++;
      }
      return red > 50 && blue > 50;
    });
  }, fs.readFileSync(`${image}.png`).toString('base64'));
  expect(found).toEqual([true, true]);
});

test('画像を貼り付けやドラッグで入れる', async ({ page }) => {
  await ready(page);
  await page.fill('#text', '文章。');
  const png = (await picture(page, 'image/png')).toString('base64');
  for (const [type, place] of [['paste', '#text'], ['drop', '#text'], ['drop', '#pages']]) {
    await page.evaluate(async ({ type, png, place }) => {
      const blob = await (await fetch(`data:image/png;base64,${png}`)).blob();
      const transfer = new DataTransfer();
      transfer.items.add(new File([blob], `${type}${place.slice(1)}.png`, { type: 'image/png' }));
      const event = type === 'paste' ? new Event('paste', { cancelable: true, bubbles: true }) : new DragEvent('drop', { cancelable: true, bubbles: true, dataTransfer: transfer });
      if (type === 'paste') Object.defineProperty(event, 'clipboardData', { value: transfer });
      document.querySelector(place).dispatchEvent(event);
    }, { type, png, place });
    await expect(page.locator('#text')).toHaveValue(new RegExp(`\\(${type}${place.slice(1)}\\.png\\)`));
  }
  await settled(page);
  expect(await page.evaluate(() => sheet.pages.flatMap((page) => page.images).length)).toBe(3);
});

test('表紙、目次、柱、改ページを付け、次に開いたときも残る', async ({ page }, info) => {
  await ready(page);
  await page.click('[data-preset=report]');
  await page.fill('#text', '# 一章\n本文。\n## 節\n本文。');
  await choose(page, '#add-break');
  await expect(page.locator('#text')).toHaveValue(/\n===\n$/);
  await page.fill('#text', '# 一章\n本文。\n## 節\n本文。\n===\n# 二章\n本文。');
  await expect(page.locator('.page')).toHaveCount(2);
  await expect(page.locator('[name=author]')).toBeHidden();
  await page.check('[name=cover]');
  await page.fill('[name=title]', '報告書の\n題名');
  await page.fill('[name=author]', '作成者の名前');
  await page.check('[name=contents]');
  await page.selectOption('[name=runningHead]', 'title');
  await expect(page.locator('.page')).toHaveCount(4);
  const rows = page.locator('.page').nth(1).getByRole('button');
  await expect(rows).toHaveCount(3);
  await rows.last().click();
  await expect(page.locator('.page').nth(3)).toBeInViewport();

  const { file, name } = await savePdf(page, info);
  expect(name).toBe('報告書の題名.pdf');
  expect(fs.readFileSync(file).includes('/Outlines')).toBe(true);
  await page.reload();
  await openAll(page);
  await expect(page.locator('.page')).toHaveCount(4);
  // ひな形を替えても、表紙と目次は外さない。
  await page.click('[data-preset=booklet]');
  await expect(page.locator('[name=direction][value=vertical]')).toBeChecked();
  await expect(page.locator('[name=cover]')).toBeChecked();
});

/** 原稿の `text` の始まりにある文字の、画面での位置。`ratio` は、行の向きで文字のどこを押すか。 */
function spotOf(page, text, ratio = 0.1) {
  return page.evaluate(([text, ratio]) => {
    const start = $('text').value.indexOf(text);
    const spot = spots.find((spot) => spot.start === start);
    const view = $('pages').children[spot.page];
    view.scrollIntoView({ block: 'nearest' });
    const { left, top, width } = view.getBoundingClientRect();
    const scale = width / sheet.width;
    const [along, across] = [(spot.along + spot.length * ratio) * scale, spot.across * scale];
    return sheet.vertical ? [left + across, top + along] : [left + along, top + across];
  }, [text, ratio]);
}

/** 原稿を、カーソルのある段落だけ、選択を〔〕で囲んで返す。 */
const around = (page) => page.evaluate(() => {
  const text = $('text').value;
  const { start, end } = selection();
  const [from, to] = [lineAt(text, start).from, lineAt(text, end).to];
  return `${text.slice(from, start)}〔${text.slice(start, end)}〕${text.slice(end, to)}`;
});

const MANUSCRIPT = '# 題名\n　一段落**太字**の漢字《かんじ》です。\n\n二段落目。\n- 項目一\n| 品 | 数 |\n|---|--:|\n| りんご | 3 |\n| なし |  |\n終わり。';

for (const preset of ['booklet', 'report']) {
  test(`${preset}: 紙面を押して、文字を直接直す`, async ({ page }, info) => {
    const problems = await ready(page);
    await page.click(`[data-preset=${preset}]`);
    await page.fill('#text', MANUSCRIPT);
    await settled(page);
    const [previous, next, , down] = preset === 'booklet'
      ? ['ArrowUp', 'ArrowDown', 'ArrowRight', 'ArrowLeft'] : ['ArrowLeft', 'ArrowRight', 'ArrowUp', 'ArrowDown'];

    // 画面の文字の位置と、原稿の文字が過不足なく対応する。
    expect(await page.evaluate(() => {
      const text = $('text').value;
      const written = [];
      for (let at = 0; at <= text.length;) {
        const line = lineAt(text, at);
        for (const block of line.blocks) written.push(...charsOf(text, block).map(({ start, end }) => `${start}-${end}`));
        at = line.to + 1;
      }
      const shown = spots.filter(({ start, end }) => start < end).map(({ start, end }) => `${start}-${end}`);
      return written.join() === shown.join();
    })).toBe(true);

    // 打った文字は、前の文字の書式を引き継ぐ。記号の途中や読みの中には入らない。
    await page.mouse.click(...await spotOf(page, '太'));
    await expect(page.locator('.caret')).toHaveCount(1);
    await page.keyboard.type('あ');
    await page.keyboard.press(next);
    await page.keyboard.press(next);
    await page.keyboard.type('い');
    expect(await around(page)).toBe('　一段落あ**太字い〔〕**の漢字《かんじ》です。');
    await settled(page);
    await page.mouse.click(...await spotOf(page, '字《', 0.8));
    await page.keyboard.type('を');
    expect(await around(page)).toBe('　一段落あ**太字い**の漢字《かんじ》を〔〕です。');
    for (let i = 0; i < 3; i++) await page.keyboard.press('Backspace');
    expect(await around(page)).toBe('　一段落あ**太字い**の〔〕です。');

    // 改行で段落を分け、書きかけの空の行にもカーソルを出す。PDF には空の行を残さない。
    await page.keyboard.press('Enter');
    await page.keyboard.press(previous);
    await page.keyboard.press('Enter');
    await settled(page);
    expect(await around(page)).toBe('　〔〕');
    await expect(page.locator('.caret')).toHaveCount(1);
    await savePdf(page, info);
    expect(await page.evaluate(() => sheet.pages.flatMap(({ spots }) => spots.filter((_, i) => i % 6 === 0 && spots[i] === spots[i + 1])).length)).toBe(1);

    // 段落の先頭で消すと、前の段落につながる。
    await page.mouse.click(...await spotOf(page, '二段'));
    await page.keyboard.press('Backspace');
    await page.keyboard.type('、');
    expect(await around(page)).toBe('　です。、〔〕二段落目。');

    // 段落をまたいで選び、消し、取り消す。
    await settled(page);
    await page.mouse.click(...await spotOf(page, '題'));
    await page.keyboard.press('Shift+End');
    await page.keyboard.press(`Shift+${down}`);
    await page.keyboard.press('Backspace');
    expect(await page.inputValue('#text')).toMatch(/^# (?!題)/);
    await page.keyboard.press('ControlOrMeta+z');
    expect(await page.inputValue('#text')).toMatch(/^# 題名\n/);
    await page.keyboard.press('ControlOrMeta+Shift+z');
    expect(await page.inputValue('#text')).toMatch(/^# (?!題)/);
    expect(problems).toEqual([]);
  });
}

test('紙面で、日本語入力の途中の文字も組み、確定で一回分の取り消しにする', async ({ page }) => {
  const problems = await ready(page);
  await page.fill('#text', MANUSCRIPT);
  await settled(page);
  await page.mouse.click(...await spotOf(page, '字**'));
  // 変換の途中の出来事を、ブラウザーと同じ順で起こす。
  const compose = (type, data) => page.evaluate(([type, data]) => {
    if (type !== 'compositionstart') typing.value = ` ${data}`;
    if (type === 'compositionupdate') typing.dispatchEvent(new InputEvent('input', { isComposing: true, data }));
    else typing.dispatchEvent(new CompositionEvent(type, { data }));
  }, [type, data]);
  await compose('compositionstart', '');
  for (const text of ['に', 'にほ', 'にほん']) await compose('compositionupdate', text);
  await settled(page);
  expect(await around(page)).toBe('　一段落**太にほん〔〕字**の漢字《かんじ》です。');
  await expect(page.locator('.composing')).toHaveCount(1);
  await compose('compositionupdate', '日本');
  await compose('compositionend', '日本');
  await settled(page);
  expect(await around(page)).toBe('　一段落**太日本〔〕字**の漢字《かんじ》です。');
  await expect(page.locator('.composing')).toHaveCount(0);
  await page.keyboard.press('ControlOrMeta+z');
  await expect(page.locator('#text')).toHaveValue(MANUSCRIPT);

  // 「文章」の欄での変換も、一回で取り消せる。
  await page.fill('#text', '前');
  await page.evaluate(async () => {
    const text = $('text');
    text.focus();
    text.dispatchEvent(new CompositionEvent('compositionstart', { bubbles: true }));
    for (const typed of ['と', 'とうきょう', '東京']) {
      text.value = `前${typed}`;
      text.dispatchEvent(new InputEvent('input', { bubbles: true, isComposing: true }));
    }
    text.dispatchEvent(new CompositionEvent('compositionend', { bubbles: true }));
    await new Promise((resolve) => setTimeout(resolve, 20));
  });
  await page.keyboard.press('ControlOrMeta+z');
  await expect(page.locator('#text')).toHaveValue('前');
  expect(problems).toEqual([]);
});

test('紙面の上で、段落の種類、太字、色、表を変える', async ({ page }) => {
  const problems = await ready(page);
  await page.click('[data-preset=report]');
  await page.fill('#text', MANUSCRIPT);
  await settled(page);
  await page.mouse.dblclick(...await spotOf(page, 'りんご'));
  expect(await around(page)).toBe('| 〔りんご〕 | 3 |');
  await page.waitForTimeout(600);
  await page.mouse.click(...await spotOf(page, '終わ'), { clickCount: 3 });
  expect(await around(page)).toBe('〔終わり。〕');
  await page.click('#page-bold');
  await expect(page.locator('#page-bold')).toHaveAttribute('aria-pressed', 'true');
  await pickColor(page, '赤');
  await page.selectOption('#page-kind', 'h2');
  await expect(page.locator('#text')).toHaveValue(/\n## \[\*\*終わり。\*\*\]\{赤\}$/);
  // 選んだ文字の置き換えは、一回で取り消せる。次の段落の先頭まで選んでも、その段落は変えない。
  await page.fill('#text', 'あいう\nえお');
  await settled(page);
  await page.mouse.click(...await spotOf(page, 'い'));
  await page.keyboard.press('Shift+ArrowRight');
  await page.keyboard.type('か');
  await expect(page.locator('#text')).toHaveValue('あかう\nえお');
  await page.keyboard.press('ControlOrMeta+z');
  await expect(page.locator('#text')).toHaveValue('あいう\nえお');
  // 書式の変更は、直前に打った文字とは別に取り消す。組み合わせた絵文字は、一度に消す。
  await settled(page);
  await page.mouse.click(...await spotOf(page, 'い'));
  await page.keyboard.type('👩‍💻');
  await page.keyboard.press('Backspace');
  await expect(page.locator('#text')).toHaveValue('あいう\nえお');
  await page.evaluate(() => {
    insert('x');
    select(0, 1);
    toggleBold();
  });
  await expect(page.locator('#text')).toHaveValue('**あ**xいう\nえお');
  await page.keyboard.press('ControlOrMeta+z');
  await expect(page.locator('#text')).toHaveValue('あxいう\nえお');
  // カーソルを動かした後に打った文字も、別に取り消す。
  await page.evaluate(() => {
    select(2);
    insert('y');
    select(0);
    insert('z');
  });
  await expect(page.locator('#text')).toHaveValue('zあxyいう\nえお');
  await page.keyboard.press('ControlOrMeta+z');
  await expect(page.locator('#text')).toHaveValue('あxyいう\nえお');
  await page.fill('#text', 'あいう\nえお');

  await settled(page);
  await page.mouse.click(...await spotOf(page, 'あ'));
  for (let i = 0; i < 4; i++) await page.keyboard.press('Shift+ArrowRight');
  await page.selectOption('#page-kind', 'h2');
  await expect(page.locator('#text')).toHaveValue('## あいう\nえお');

  await page.fill('#text', MANUSCRIPT.replace('終わり。', '## [**終わり。**]{赤}'));
  await settled(page);
  await page.waitForTimeout(600);
  await page.mouse.click(...await spotOf(page, '終わ'), { clickCount: 3 });
  await pickColor(page, '本文の色');
  await page.click('#page-bold');
  await expect(page.locator('#text')).toHaveValue(/\n## 終わり。$/);

  await settled(page);
  await page.mouse.click(...await spotOf(page, '3 |'));
  await expect(page.locator('#table-tools')).toBeVisible();
  await page.keyboard.press('Tab');
  await page.keyboard.press('Tab');
  await page.keyboard.type('5|');
  await page.keyboard.press('Tab');
  await page.keyboard.type('かき');
  await expect(page.locator('#text')).toHaveValue(/\| なし \| 5\\\| \|\n\| かき \|  \|\n/);
  await page.click('[data-table=column-add]');
  await page.click('[data-table=row-remove]');
  await expect(page.locator('#text')).toHaveValue(/\| 品 \|  \| 数 \|\n\|---\|---\|--:\|\n\| りんご \|  \| 3 \|\n\| なし \|  \| 5\\\| \|\n## 終わり。$/);
  await settled(page);
  await expect(page.locator('#warning')).toBeHidden();

  // 選んだセルで Enter を押しても、中身は消えない。
  await page.fill('#text', '| 甲 | 乙 |\n| 丙 | 丁 |\n**前後**');
  await settled(page);
  await page.mouse.click(...await spotOf(page, '甲'));
  await page.keyboard.press('Tab');
  await page.keyboard.press('Enter');
  expect(await around(page)).toBe('| 丙 | 〔丁〕 |');
  await expect(page.locator('#text')).toHaveValue(/乙/);

  // 太字の途中に何行も貼り付けても、書式の記号は段落ごとに閉じる。
  await page.mouse.click(...await spotOf(page, '後'));
  await page.evaluate(() => insert('一行目\n[二]{赤}行目'));
  await expect(page.locator('#text')).toHaveValue(/\n\*\*前\*\*一行目\n\[二\]\{赤\}行目\*\*後\*\*$/);

  // 二行目より後の「---」は、そろえ方ではなくセルの文字として扱う。
  await page.fill('#text', '| 項目 |\n|---|\n| --- |\n| 終了 |');
  await settled(page);
  await page.mouse.click(...await spotOf(page, '--- |'));
  await page.keyboard.press('Delete');
  await expect(page.locator('#text')).toHaveValue('| 項目 |\n|---|\n| -- |\n| 終了 |');

  // 原稿の欄に移っても道具を使え、どちらからも離れると編集を終える。
  await page.click('#text');
  expect(await page.evaluate(() => source)).toBe(true);
  await page.evaluate(() => document.activeElement.blur());
  await expect(page.locator('.caret')).toHaveCount(0);
  await expect(page.locator('#text-tools')).toBeHidden();
  await expect(page.locator('#page-hint')).toBeVisible();
  expect(problems).toEqual([]);
});

test('紙面の上で、一部の文字の大きさと書体を変え、リンクと引用を付ける', async ({ page }, info) => {
  const problems = await ready(page);
  await page.click('[data-preset=report]');
  await page.fill('#text', '前の行。\n\n売上は二倍です。\n\n次の行。');
  await settled(page);
  const choose = async (text, count) => {
    await page.mouse.click(...await spotOf(page, text));
    for (let i = 0; i < count; i++) await page.keyboard.press('Shift+ArrowRight');
  };
  await leave(page);
  await expect(page.locator('#page-size')).toBeHidden();
  await choose('二倍', 2);
  await expect(page.locator('#page-size')).toHaveValue('10.5');
  await page.fill('#page-size', '21');
  await page.press('#page-size', 'Enter');
  await page.click('#more-open');
  await page.selectOption('#page-font', 'ゴシック');
  await page.keyboard.press('Escape');
  await pickColor(page, '赤');
  await expect(page.locator('#text')).toHaveValue(/\n売上は\[二倍\]\{赤 size=200% font=ゴシック\}です。\n/);
  await settled(page);
  expect(await around(page)).toContain('二倍〕');
  await expect(page.locator('#page-size')).toHaveValue('21');
  await expect(page.locator('#page-font')).toHaveValue('ゴシック');
  await expect(page.locator('#page-colors [aria-pressed=true]')).toHaveText('赤');
  // 書式の違う文字をまとめて選んだときは、どちらの大きさも示さない。
  await choose('上は', 3);
  await expect(page.locator('#page-size')).toHaveValue('');

  // 選んだ文字にリンクを付ける。押せない URL は理由を示す。
  const link = async (value) => {
    await page.click('#page-link-edit');
    await page.fill('#page-link', value);
    await page.press('#page-link', 'Enter');
  };
  await choose('次の', 2);
  await link('javascript:alert(1)');
  await expect(page.locator('#link-note')).toContainText('リンクには');
  await expect(page.locator('#page-link')).toHaveValue('javascript:alert(1)');
  await expect(page.locator('#text')).toHaveValue(/\n次の行。$/);
  await page.fill('#page-link', 'example.com/a(b)');
  await page.click('#page-link-set');
  await expect(page.locator('#text')).toHaveValue(/\n\[次の\]\(https:\/\/example\.com\/a%28b%29\)行。$/);
  await expect(page.locator('#link-menu')).toBeHidden();
  await settled(page);
  await page.click('#page-link-edit');
  await expect(page.locator('#page-link-open')).toHaveAttribute('href', 'https://example.com/a%28b%29');
  await page.keyboard.press('Escape');
  const { file } = await savePdf(page, info);
  expect(fs.readFileSync(file).includes('(https://example.com/a')).toBe(true);
  expect((await inkDifference(page, file, info)).difference).toBeLessThan(0.2);
  // リンクの中にカーソルを置くだけで、全体の行き先を替えられる。
  await choose('次の', 0);
  await page.keyboard.press('ArrowRight');
  await link('taro@example.com');
  await expect(page.locator('#text')).toHaveValue(/\n\[次の\]\(mailto:taro@example\.com\)行。$/);
  await settled(page);
  await page.click('#page-link-edit');
  await page.click('#page-link-remove');
  await expect(page.locator('#text')).toHaveValue(/\n次の行。$/);

  // ルビと傍点は、覚えにくい記号を書かなくても付けられる。
  await settled(page);
  await choose('売上', 2);
  await page.click('#more-open');
  await page.fill('#page-ruby', 'うりあげ');
  await page.press('#page-ruby', 'Enter');
  await expect(page.locator('#text')).toHaveValue(/\n｜売上《うりあげ》は/);
  await settled(page);
  // 書式が途中で変わる範囲には、読みが二重に出るので付けない。
  await choose('二倍', 3);
  await page.click('#more-open');
  await expect(page.locator('#page-ruby')).toBeDisabled();
  await expect(page.locator('#more-note')).toContainText('書式をそろえる');
  await page.keyboard.press('Escape');
  await choose('次の', 1);
  await page.click('#more-open');
  await page.check('#page-dots');
  await page.keyboard.press('Escape');
  await expect(page.locator('#text')).toHaveValue(/\n《《次》》の行。$/);
  // 傍点とルビは重ねられる。
  await settled(page);
  await choose('次', 1);
  await page.click('#more-open');
  await page.fill('#page-ruby', 'つぎ');
  await page.press('#page-ruby', 'Enter');
  await expect(page.locator('#text')).toHaveValue(/\n《《｜次《つぎ》》》の行。$/);
  await settled(page);
  expect(await page.evaluate(() => spots.map(({ start, end }) => $('text').value.slice(start, end)).join(''))).not.toMatch(/[》｜]の/);
  const reread = () => page.evaluate(() => readInline('《《｜次《つぎ》》》の').map(({ c, dots, ruby }) => [c, Boolean(dots), ruby?.reading ?? '']));
  expect(await reread()).toEqual([['次', true, 'つぎ'], ['の', false, '']]);
  await choose('次', 1);
  await page.click('#more-open');
  await expect(page.locator('#page-ruby')).toHaveValue('つぎ');
  await page.fill('#page-ruby', '');
  await page.press('#page-ruby', 'Enter');
  await expect(page.locator('#text')).toHaveValue(/\n《《次》》の行。$/);

  // 引用は、改行しても続き、空の行で終わる。
  await settled(page);
  await choose('前の', 0);
  await page.selectOption('#page-kind', 'quote');
  await settled(page);
  await page.keyboard.press('End');
  await page.keyboard.press('Enter');
  await page.keyboard.type('続き');
  await expect(page.locator('#text')).toHaveValue(/^> 前の行。\n> 続き\n\n｜売上《うりあげ》は/);
  await settled(page);
  const [quoted, plain] = [await spotOf(page, '続き'), await spotOf(page, '売上')];
  expect(quoted[0] - plain[0]).toBeGreaterThan(10);
  await page.keyboard.press('Enter');
  await page.keyboard.press('Enter');
  await page.keyboard.type('外');
  await expect(page.locator('#text')).toHaveValue(/^> 前の行。\n> 続き\n外\n\n｜売上《うりあげ》は/);
  expect(problems).toEqual([]);
});

test('大きさの違う文字とリンクがあっても、一行をまたいで動ける', async ({ page }) => {
  await ready(page);
  const text = '上の行。\n前[大]{size=400%}中[案内](https://example.com/)後\n下の行。\n![左](a.png)![右](b.png)';
  for (const preset of ['report', 'booklet']) {
    await page.click(`[data-preset=${preset}]`);
    await page.fill('#text', text);
    await settled(page);
    const found = await page.evaluate(() => {
      const line = (at) => rows[spots.find(({ start }) => start === $('text').value.indexOf(at)).row].spots.map(({ start }) => $('text').value[start]).join('');
      const after = (at, key, options = {}) => {
        startEditing();
        select($('text').value.indexOf(at));
        $('typing').dispatchEvent(new KeyboardEvent('keydown', { key, bubbles: true, ...options }));
        return $('text').value.slice(0, $('text').selectionEnd).split('\n').length;
      };
      const [down, up] = sheet.vertical ? ['ArrowLeft', 'ArrowRight'] : ['ArrowDown', 'ArrowUp'];
      return [line('前'), line('左'), after('上の', down), after('後', down), after('下の', up), after('前[', up)];
    });
    expect(found).toEqual(['前大中案内後', '左', 2, 3, 2, 1]);
  }
});

test('原稿の書式は、紙面で直しても同じ見た目のまま残る', async ({ page }) => {
  await ready(page);
  const lines = await page.evaluate(() => {
    swatches.push({ name: '社の青', value: '#003366' });
    const written = (text) => writeInline(readInline(text)).text;
    return ['[甲[乙]{size=50%}]{size=200%}', '[1] [甲[乙]]{font=明朝}', '[甲]乙]{size=50%}', '[[甲]{赤}[乙](https://b.example/)](https://a.example/(c))', '![図](https://a.example/)', '[甲]{社の青 size = 80 %}', '[甲]{size=900%}[乙](ftp://a)', '**[甲《こう》]{font=gothic}**']
      .map((text) => [written(text), written(written(text)) === written(text)]);
  });
  expect(lines).toEqual([
    '[甲]{size=200%}乙', '[1] [甲[乙]]{font=明朝}', '[甲]乙]{size=50%}', '[[甲]{赤}[乙](https://b.example/)](https://a.example/(c))', '![図](https://a.example/)', '[甲]{社の青 size=80%}', '[甲]{size=900%}[乙](ftp://a)', '[**甲《こう》**]{font=ゴシック}',
  ].map((text) => [text, true]));
});

test('つなげなかった記号も、紙面の上で直せる', async ({ page }) => {
  const problems = await ready(page);
  await page.fill('#text', '| 品 | 数 |\n|---|--:|\n| ^ | 丙 |\n| 甲 | < |\n| ^ | 乙 |');
  await settled(page);
  await page.mouse.click(...await spotOf(page, '^'));
  await page.keyboard.press('Tab');
  expect(await around(page)).toBe('| ^ | 〔丙〕 |');
  await page.keyboard.press('Shift+Tab');
  expect(await around(page)).toBe('| 〔^〕 | 丙 |');
  await page.keyboard.type('丁');
  await expect(page.locator('#text')).toHaveValue(/\n\| 丁 \| 丙 \|\n/);


  // Enter では、つないだセルも含めて、すぐ下のセルに移る。
  await page.fill('#text', '| 甲 | 乙 |\n| 丙 | < |\n| 丁 | 戊 |');
  await settled(page);
  await page.mouse.click(...await spotOf(page, '乙'));
  await page.keyboard.press('Enter');
  expect(await around(page)).toBe('| 〔丙〕 | < |');
  await page.keyboard.press('Enter');
  expect(await around(page)).toBe('| 〔丁〕 | 戊 |');

  // 記号と同じ文字のセルも、つなぐと文字のまま続く。
  await page.fill('#text', '| \\< | 乙 |\n| 丙 | 丁 |');
  await settled(page);
  await page.mouse.click(...await spotOf(page, '\\<'));
  await page.click('[data-table=join-column]');
  await expect(page.locator('#text')).toHaveValue('| < 乙 | < |\n| 丙 | 丁 |');
  expect(problems).toEqual([]);
});

test('長い表の下のほうでも、列の境をつかめる', async ({ page }) => {
  await ready(page);
  await page.click('[data-preset=report]');
  await page.fill('#text', `| 品 | 数 |\n|---|--:|\n${'| 甲 | 一 |\n'.repeat(20)}| 終 | 二 |`);
  await settled(page);
  await page.mouse.click(...await spotOf(page, '終'));
  const covers = await page.evaluate(() => {
    const caret = document.querySelector('.caret').getBoundingClientRect();
    return [...document.querySelectorAll('.column-edge')].some((edge) => { const { top, bottom } = edge.getBoundingClientRect(); return top < caret.bottom && bottom > caret.top; });
  });
  expect(covers).toBe(true);
});

test('紙面の上で、表の列の幅を変え、セルをつなぐ', async ({ page }, info) => {
  const problems = await ready(page);
  const text = page.locator('#text');
  await page.click('[data-preset=report]');
  await page.fill('#text', '| 年 | 春 | 秋 |\n|---|--:|--:|\n| 甲 | 一 | 二 |\n| 乙 | 三 | 四 |\n終わり');
  await settled(page);
  await page.mouse.click(...await spotOf(page, '春'));
  // 道具が増えても、押した紙面は動かない。
  const top = () => page.evaluate(() => Math.round($('pages').firstElementChild.getBoundingClientRect().top));
  const shown = await top();
  // 紙面を送っても、つかめる印は残り、入力を受け取る欄はカーソルに付いていく。
  expect(await page.evaluate(async () => {
    const edge = document.querySelector('.column-edge');
    const caret = document.querySelector('.caret');
    const { style, scrollTop: before } = $('pages');
    const padding = style.paddingBottom;
    style.paddingBottom = '600px';
    $('pages').scrollTop = before + 20;
    await new Promise((done) => { setTimeout(done, 100); });
    const apart = Math.abs(document.querySelector('#typing').getBoundingClientRect().top - caret.getBoundingClientRect().top);
    const kept = edge.isConnected && caret.isConnected;
    const sent = $('pages').scrollTop > before;
    $('pages').scrollTop = before;
    style.paddingBottom = padding;
    return { kept, near: apart < 1, sent };
  })).toEqual({ kept: true, near: true, sent: true });
  // 操作しない間は、印を描き直さない。
  expect(await page.evaluate(async () => {
    const wait = (time) => new Promise((done) => { setTimeout(done, time); });
    await wait(200);
    let changes = 0;
    const watch = new MutationObserver((list) => { changes += list.length; });
    watch.observe($('pages'), { subtree: true, childList: true, attributes: true });
    await wait(300);
    watch.disconnect();
    return changes;
  })).toBe(0);
  await page.mouse.click(...await spotOf(page, '終わり'));
  await expect(page.locator('#table-tools')).toBeHidden();
  expect(await top()).toBe(shown);
  await page.mouse.click(...await spotOf(page, '春'));
  await page.click('[data-table=join-column]');
  await expect(text).toHaveValue(/^\| 年 \| 春 秋 \| < \|\n\|---\|--:\|--:\|\n/);
  // 見出しと本文はつなげない。
  await expect(page.locator('[data-table=join-row]')).toBeDisabled();
  await page.click('[data-table=row-add]');
  await page.keyboard.type('上');
  await expect(text).toHaveValue(/^\| 年 \| 春 秋 \| < \|\n\|---\|--:\|--:\|\n\| +\| 上 \| +\|\n\| 甲 /);
  await page.click('[data-table=row-remove]');
  await settled(page);

  await page.mouse.click(...await spotOf(page, '甲'));
  await page.click('[data-table=join-row]');
  await expect(text).toHaveValue(/\| 甲 乙 \| 一 \| 二 \|\n\| \^ \| 三 \| 四 \|\n終わり$/);
  await settled(page);
  // つないだ範囲に足した行と列も、つないだままにする。
  await page.mouse.click(...await spotOf(page, '三'));
  await page.click('[data-table=column-add]');
  await expect(text).toHaveValue(/^\| 年 \| 春 秋 \| < \| < \|\n\|---\|--:\|---\|--:\|\n/);
  await page.click('#page-undo');
  await settled(page);
  expect(await page.evaluate(() => sheet.pages[0].tables[0][2].length)).toBe(4);

  // 列の境をつかんで動かす。
  const edge = page.locator('.column-edge').first();
  const { x, y, height } = await edge.boundingBox();
  const { wide } = await page.evaluate(() => ({ wide: sheet.pages[0].tables[0][3] / sheet.width * document.querySelector('.page').clientWidth }));
  await page.mouse.move(x + 0.5, y + height - 4);
  await page.mouse.down();
  await page.mouse.move(x + 0.5 + wide * 0.1, y + height - 4, { steps: 4 });
  await page.mouse.up();
  await expect(text).toHaveValue(/\|--- \d+%\|--: \d+%\|--: \d+%\|/);
  const shares = async () => (await text.inputValue()).match(/\d+(?=%)/g).map(Number);
  const moved = await shares();
  expect(moved.reduce((a, b) => a + b)).toBe(100);
  await settled(page);
  const drawn = await page.evaluate(() => { const [, , edges, full] = sheet.pages[0].tables[0]; return edges[1] / full * 100; });
  expect(Math.abs(drawn - moved[0])).toBeLessThan(0.6);
  await page.fill('#column-width', '20');
  await page.locator('#column-width').blur();
  await expect(text).toHaveValue(/--: 20%/);
  await page.fill('#column-width', '');
  await page.locator('#column-width').blur();
  await expect.poll(async () => (await shares()).length).toBe(2);

  await settled(page);
  await page.mouse.click(...await spotOf(page, '甲'));
  await page.click('[data-table=split]');
  await expect(text).toHaveValue(/\| 甲 乙 \| 一 \| 二 \|\n\| +\| 三 \| 四 \|\n終わり$/);
  // つなぐ記号と同じ文字を打つと、文字として出す。
  await page.mouse.click(...await spotOf(page, '四'));
  await page.keyboard.press('Shift+End');
  await page.keyboard.press('Home');
  await page.keyboard.press('Shift+End');
  await page.keyboard.type('<');
  await expect(text).toHaveValue(/\| 三 \| \\< \|\n終わり$/);
  await settled(page);
  const { file } = await savePdf(page, info);
  // 文字が少なく、細い線の描き方の違いが目立つので、広めに取る。
  expect((await inkDifference(page, file, info)).difference).toBeLessThan(0.3);
  expect(problems).toEqual([]);
});

test('ルビの一部と、ページをまたぐ表の見出しを、紙面で直す', async ({ page }) => {
  const problems = await ready(page);
  await page.click('[data-preset=report]');
  await page.fill('#text', '東京《とうきょう》へ');
  await settled(page);
  await page.mouse.click(...await spotOf(page, '東'));
  await page.keyboard.press('Shift+ArrowRight');
  await page.click('#page-bold');
  await expect(page.locator('#text')).toHaveValue('**東京《とうきょう》**へ');
  await page.keyboard.press('ArrowRight');
  await page.keyboard.press('Enter');
  await expect(page.locator('#text')).toHaveValue('**東《とうきょう》**\n**京**へ');

  // 半角の「|」で始めたルビの前にも、カーソルを出す。
  await page.fill('#text', '|abc《えーびーしー》です。');
  await settled(page);
  await page.mouse.click(...await spotOf(page, 'abc'));
  expect(await around(page)).toBe('〔〕|abc《えーびーしー》です。');
  await expect(page.locator('.caret')).toHaveCount(1);

  await page.fill('#text', `| 品名 | 数 |\n|---|--:|\n${Array.from({ length: 80 }, (_, i) => `| 品${i} | ${i} |`).join('\n')}`);
  await settled(page);
  expect(await page.locator('.page').count()).toBeGreaterThan(1);
  await page.mouse.click(...await spotOf(page, '品3 '));
  await expect(page.locator('.caret')).toHaveCount(1);
  await page.keyboard.press('ArrowDown');
  await page.keyboard.type('あ');
  expect(await around(page)).toBe('| あ〔〕品4 | 4 |');
  // 次のページの最初の行から上に動くと、繰り返した見出しを飛ばして前のページに移る。
  await settled(page);
  const first = await page.evaluate(() => {
    const row = rows.find((row) => row.page === 1 && !row.repeated);
    select(row.spots[0].start);
    return Number($('text').value.slice(row.spots[0].start).match(/\d+/)[0]);
  });
  await page.keyboard.press('ArrowUp');
  expect(await around(page)).toContain(`品${first - 1} |`);
  expect(problems).toEqual([]);
});

test('紙面の画像を選び、端を動かして大きさを変える', async ({ page }) => {
  const problems = await ready(page);
  for (const preset of ['report', 'booklet']) {
    await page.click(`[data-preset=${preset}]`);
    await page.fill('#text', '本文です。');
    await page.setInputFiles('#image-file', { name: '写真.jpg', mimeType: 'image/jpeg', buffer: await picture(page, 'image/jpeg') });
    await expect(page.locator('#text')).toHaveValue(/写真/);
    await settled(page);
    const middle = await page.evaluate(() => {
      const [, , [x, y, width, height]] = sheet.pages[0].frames[0];
      const { left, top, width: shown } = $('pages').children[0].getBoundingClientRect();
      const scale = shown / sheet.width;
      return [left + (x + width / 2) * scale, top + (y + height / 2) * scale];
    });
    await page.mouse.click(...middle);
    const before = await page.locator('.picked').boundingBox();
    const [right, bottom] = [before.x + before.width, before.y + before.height];
    await page.mouse.move(right, bottom);
    await page.mouse.down();
    await page.mouse.move(right - before.width / 4, bottom - before.height / 4, { steps: 3 });
    await page.mouse.up();
    await settled(page);
    await expect(page.locator('#text')).toHaveValue(/\{width=\d+%\}$/);
    const after = await page.locator('.picked').boundingBox();
    expect(Math.abs(after.width / before.width - 0.5)).toBeLessThan(0.05);
    await page.fill('#image-caption', '説明の文');
    await page.keyboard.press('Enter');
    await expect(page.locator('#text')).toHaveValue(/!\[説明の文\]/);
    await expect(page.locator('#typing')).toBeFocused();
    await page.keyboard.press('Delete');
    await expect(page.locator('#text')).toHaveValue('本文です。');
  }
  expect(problems).toEqual([]);
});

const manuscript = (page) => page.locator('#text').inputValue();
/** 紙面の座標（pt）を、画面の座標に直す。 */
const onScreen = (page, index, x, y) => page.evaluate(([index, x, y]) => {
  const { left, top, width, height } = $('pages').children[index].getBoundingClientRect();
  return [left + x / sheet.width * width, top + y / sheet.height * height];
}, [index, x, y]);
const boxesOf = (page, index = 0) => page.evaluate((index) => sheet.pages[index].boxes.map(([start, end, rect, story, troubles]) => ({ start, end, rect, story, troubles })), index);

/** 紙面の (x, y) を押したまま、画面の上で (dx, dy) だけ動かして離す。 */
async function drag(page, [x, y], [toX, toY]) {
  await page.mouse.move(x, y);
  await page.mouse.down();
  await page.mouse.move((x + toX) / 2, (y + toY) / 2, { steps: 3 });
  await page.mouse.move(toX, toY, { steps: 3 });
  await page.mouse.up();
  await settled(page);
}

const STORY = `# 記事\n${'本文は枠をよけて流れます。'.repeat(30)}\n[囲み] 要点{x=右 y=上 width=40%}\n一つ目の段落。\n二つ目の段落。\n[囲み終わり]\n${'続きの本文です。'.repeat(60)}`;

for (const direction of ['horizontal', 'vertical']) {
  test(`囲み記事を紙面で動かし、大きさを変え、中の文章を直す（${direction}）`, async ({ page }, info) => {
    const problems = await ready(page);
    await page.click('[data-preset=report]');
    await page.check(`[value=${direction}]`, { force: true });
    await page.fill('#text', STORY);
    await settled(page);
    const [first] = await boxesOf(page);
    expect(first).toMatchObject({ story: true, troubles: [] });
    // 本文の文字は、囲みの中に入らない。
    const crossing = () => page.evaluate(() => {
      const [[start, end, [x, y, width, height]]] = sheet.pages[0].boxes;
      return spots.filter((spot) => {
        const [left, top] = sheet.vertical ? [spot.across, spot.along + spot.length / 2] : [spot.along + spot.length / 2, spot.across];
        const inside = left > x && left < x + width && top > y && top < y + height;
        return spot.page === 0 && inside !== (spot.start >= start && spot.start < end);
      }).length;
    });
    expect(await crossing()).toBe(0);

    // 中の文字を押すと、その段落を直せる。
    await page.mouse.click(...await spotOf(page, '一つ目', 0.1));
    await page.keyboard.type('新しい');
    await settled(page);
    expect(await manuscript(page)).toContain('\n新しい一つ目の段落。\n');
    await expect(page.locator('.story')).toBeVisible();
    await expect(page.locator('#frame-tools')).toBeHidden();

    // 囲みを選んで道具の段が増えても、紙面は動かない。
    const top = () => page.locator('.page').first().evaluate((page) => Math.round(page.getBoundingClientRect().top));
    const shownAt = await top();
    await page.keyboard.press('Escape');
    await expect(page.locator('#frame-tools')).toBeVisible();
    expect(Math.abs(await top() - shownAt)).toBeLessThan(5);
    await page.mouse.click(...await spotOf(page, 'の段落。\n[囲み終わり]', 0.1));
    await expect(page.locator('#frame-tools')).toBeHidden();

    // 縁をつかんで、左下の角に動かす。
    const [{ rect }] = await boxesOf(page);
    const area = await page.evaluate(() => sheet.area[0]);
    const grab = await onScreen(page, 0, rect[0] + 2, rect[1] + rect[3] / 2);
    const release = await onScreen(page, 0, area[0] + 4, area[1] + area[3] - rect[3] / 2 - 3);
    await drag(page, grab, release);
    expect(await manuscript(page)).toContain('[囲み] 要点{x=左 y=下 width=40%}\n');
    expect(await crossing()).toBe(0);
    await expect(page.locator('#frame-x')).toHaveValue('左');

    // 矢印のキーで少し動かす。
    await page.keyboard.press('ArrowRight');
    await page.keyboard.press('ArrowRight');
    await settled(page);
    expect(await manuscript(page)).toContain('{x=2% y=下 width=40%}');

    // 右上の角を動かして、大きさを変える。
    const handle = await page.locator('.picked .ne').boundingBox();
    const corner = [handle.x + 8, handle.y + 8];
    await drag(page, corner, [corner[0] + 40, corner[1] - 40]);
    const [resized] = await boxesOf(page);
    const side = direction === 'vertical' ? 3 : 2;
    if (direction === 'horizontal') expect(resized.rect[side]).toBeGreaterThan(rect[side] + 10);
    else expect(await manuscript(page)).toMatch(/height=[\d.]+%/);

    // 道具で、題名と色を変える。
    await page.fill('#frame-caption', '大事な点');
    await page.press('#frame-caption', 'Enter');
    await page.selectOption('#frame-background', '薄い灰');
    await settled(page);
    expect(await manuscript(page)).toMatch(/\[囲み\] 大事な点\{x=2% .*background=#f2f2ee\}/);
    const { file } = await savePdf(page, info);
    expect((await inkDifference(page, file, info)).difference).toBeLessThan(0.2);

    // 囲みを外すと、文章は本文に残る。取り消すと戻る。
    const [{ rect: last }] = await boxesOf(page);
    await page.mouse.click(...await onScreen(page, 0, last[0] + 2, last[1] + last[3] / 2));
    const boxed = await manuscript(page);
    await page.click('#frame-return');
    await settled(page);
    expect(await manuscript(page)).toContain('\n### 大事な点\n新しい一つ目の段落。\n二つ目の段落。\n続きの');
    await page.click('#page-undo');
    await settled(page);
    expect(await manuscript(page)).toBe(boxed);
    expect(problems).toEqual([]);
  });
}

test('見出しがなくても、囲みの題名を組める', async ({ page }) => {
  await ready(page);
  const needed = await page.evaluate(() => ['[囲み] 題名\n中。\n[囲み終わり]', '中。'].map((text) => bundledFonts({ ...engineOptions(readForm()), text, cover: false, contents: false }).length));
  expect(needed).toEqual([2, 1]);
});

test('囲みの始まりと終わりを、紙面での編集で壊さない', async ({ page }) => {
  const problems = await ready(page);
  await page.click('[data-preset=report]');
  const text = '前の段落。\n[囲み] 題名{x=右 y=上}\n中の一。\n中の二。\n[囲み終わり]\n後の段落。';
  const at = (part, offset = 0) => text.indexOf(part) + offset;
  const edit = async (from, to, action) => {
    await page.fill('#text', text);
    await settled(page);
    await page.evaluate(([from, to]) => { source = false; startEditing(); select(from, to); }, [from, to]);
    await action();
    await settled(page);
    return manuscript(page);
  };
  const press = (...keys) => async () => { for (const key of keys) await page.keyboard.press(key); };
  // 外から中までを消しても、枠は残る。
  expect(await edit(at('段落'), at('の一'), press('Delete'))).toBe('前の\n[囲み] {x=右 y=上}\nの一。\n中の二。\n[囲み終わり]\n後の段落。');
  expect(await edit(at('の二'), text.lastIndexOf('段落'), press('Delete'))).toBe('前の段落。\n[囲み] 題名{x=右 y=上}\n中の一。\n中\n[囲み終わり]\n段落。');
  // 全体を含めて消すと、枠も消える。
  expect(await edit(at('段落'), text.lastIndexOf('段落'), press('Delete'))).toBe('前の段落。');
  // 段落の端で消しても、枠の外とはつながらない。
  expect(await edit(at('中の一'), at('中の一'), press('Backspace'))).toBe(text);
  expect(await edit(at('\n[囲み終'), at('\n[囲み終'), press('Delete'))).toBe(text);
  expect(await edit(at('後の'), at('後の'), press('Backspace'))).toBe(text);
  expect(await page.evaluate(() => ({ editing, picked, focus: document.activeElement.id, warning: $('warning').firstElementChild.textContent }))).toEqual({ editing: true, picked: { start: at('[囲み]') }, focus: 'typing', warning: '' });
  await expect(page.locator('.picked')).toBeVisible();
  expect(await edit(at('後の'), at('後の'), press('Backspace', 'Backspace'))).toBe('前の段落。\n後の段落。');
  // 題名の途中で改行すると、残りは最初の段落になる。
  expect(await edit(at('名{'), at('名{'), press('Enter'))).toBe('前の段落。\n[囲み] 題{x=右 y=上}\n名\n中の一。\n中の二。\n[囲み終わり]\n後の段落。');
  expect(await edit(at('\n[囲み終'), at('\n[囲み終'), async () => { await page.keyboard.press('Enter'); await page.keyboard.type('三'); })).toContain('中の二。\n三\n[囲み終わり]');
  // 太字と段落の種類は、囲みの行を変えない。
  expect(await edit(0, text.length, () => page.click('#page-bold'))).toContain('\n[囲み] **題名**{x=右 y=上}\n**中の一。**\n**中の二。**\n[囲み終わり]\n');
  expect(await edit(0, text.length, () => page.selectOption('#page-kind', 'bullet'))).toBe('- 前の段落。\n[囲み] 題名{x=右 y=上}\n- 中の一。\n- 中の二。\n[囲み終わり]\n- 後の段落。');
  // 閉じていない囲みは、書いた文字のまま出す。
  await page.fill('#text', '[囲み] 閉じていない\n本文。');
  await settled(page);
  expect(await page.evaluate(() => [sheet.pages[0].boxes.length, sheet.pages[0].text])).toEqual([0, expect.stringContaining('[囲み]')]);
  expect(problems).toEqual([]);
});

test('写真を本文から離して置き、ほかのページと表紙に移す', async ({ page }, info) => {
  const problems = await ready(page);
  await page.click('[data-preset=report]');
  await page.fill('#text', `# 記事\n${'一ページ目の本文です。\n'.repeat(30)}===\n${'二ページ目の本文です。\n'.repeat(30)}`);
  await page.evaluate(() => $('text').setSelectionRange(4, 4));
  await page.setInputFiles('#image-file', { name: '写真.png', mimeType: 'image/png', buffer: await picture(page, 'image/png') });
  await expect(page.locator('#images li')).toHaveCount(1);
  await settled(page);
  const inFlow = await page.evaluate(() => sheet.pages[0].frames[0][2]);
  await page.mouse.click(...await onScreen(page, 0, inFlow[0] + inFlow[2] / 2, inFlow[1] + inFlow[3] / 2));
  await page.click('#image-free');
  await settled(page);
  expect(await manuscript(page)).toContain('![](写真.png){x=右 y=上}');
  await page.fill('#frame-width', '30');
  await page.press('#frame-width', 'Enter');
  await settled(page);
  let [{ rect, story }] = await boxesOf(page);
  expect(story).toBe(false);

  // 次のページの中央に動かす。
  await page.locator('.page').nth(1).evaluate((next) => { $('pages').scrollTop = next.offsetTop - $('pages').offsetTop - $('pages').clientHeight / 2; });
  await page.waitForTimeout(100);
  const area = await page.evaluate(() => sheet.area[1]);
  const middle = await onScreen(page, 1, area[0] + area[2] / 2 + 2, area[1] + 90);
  const from = await onScreen(page, 0, rect[0] + rect[2] / 2, rect[1] + rect[3] / 2);
  if (from[1] < 60) {
    // つかむところが見えないときは、道具でページを選ぶ。
    await page.selectOption('#frame-page', '2');
    await page.selectOption('#frame-x', '中央');
  } else await drag(page, from, middle);
  await settled(page);
  expect(await manuscript(page)).toMatch(/page=2/);
  expect(await boxesOf(page)).toEqual([]);
  [{ rect }] = await boxesOf(page, 1);

  // ないページを指定すると、理由を示す。
  await page.evaluate(() => { $('text').value = $('text').value.replace('page=2', 'page=9'); changed(0); });
  await settled(page);
  await expect(page.locator('.notice')).toHaveAttribute('title', /9 ページがない/);
  await expect(page.locator('#frame-note')).toContainText('9 ページがない');

  // 表紙の全体に敷いても、表紙の文字を選べる。
  await leave(page);
  await page.check('[name=cover]');
  await settled(page);
  await page.click('.notice');
  await page.selectOption('#frame-page', '表紙');
  await page.click('#frame-full');
  await settled(page);
  expect(await manuscript(page)).toContain('![](写真.png){page=表紙 全面}');
  await expect(page.locator('.notice')).toHaveCount(0);
  const { file } = await savePdf(page, info);
  expect((await inkDifference(page, file, info)).difference).toBeLessThan(0.2);
  await page.locator('#pages').evaluate((pages) => { pages.scrollTop = 0; });
  await page.mouse.click(...await onScreen(page, 0, 30, 30));
  await expect(page.locator('#frame-tools')).toBeVisible();
  const title = await page.evaluate(() => sheet.pages[0].glyphs.slice(2, 4));
  await page.mouse.click(...await onScreen(page, 0, ...title));
  await expect(page.locator('[name=title]')).toBeFocused();

  // 本文の中に戻す。
  await page.mouse.click(...await onScreen(page, 0, 30, 30));
  await page.click('#place-flow');
  await settled(page);
  expect(await manuscript(page)).toMatch(/!\[\]\(写真\.png\)\n/);
  expect(problems).toEqual([]);
});

test('囲みを入れるボタンと、表紙に写真を敷くボタンを使う', async ({ page }) => {
  const problems = await ready(page);
  await page.click('[data-preset=report]');
  await page.fill('#text', '題名\n一つ目。\n二つ目。\n| 甲 | 乙 |\n| 1 | 2 |\n終わり。');
  await settled(page);
  await page.evaluate(() => { const at = $('text').value.indexOf('一つ'); $('text').setSelectionRange(at, at + 7); });
  await choose(page, '#add-box');
  await settled(page);
  expect(await manuscript(page)).toContain('題名\n[囲み]{x=右 y=上}\n一つ目。\n二つ目。\n[囲み終わり]\n| 甲');
  await page.evaluate(() => { const at = $('text').value.indexOf('甲'); select(at); });
  await choose(page, '#add-box');
  await settled(page);
  expect(await manuscript(page)).toContain('| 1 | 2 |\n[囲み] 題名{x=右 y=下}\nここに文章を書きます。\n[囲み終わり]\n終わり。');
  // 新しい囲みは空いている隅に入る。同じところに動かすと、重なりを知らせる。
  await expect(page.locator('.notice')).toHaveCount(0);
  await page.evaluate(() => { stopEditing(); $('text').value = $('text').value.replace('y=下', 'y=上'); changed(0); });
  await expect(page.locator('.notice').first()).toHaveAttribute('title', /重なって/);
  await leave(page);
  await page.check('[name=cover]');
  await page.setInputFiles('#cover-file', { name: '表紙.png', mimeType: 'image/png', buffer: await picture(page, 'image/png') });
  await expect.poll(() => manuscript(page)).toMatch(/終わり。\n!\[\]\(表紙\.png\)\{page=表紙 全面\}$/);
  await settled(page);
  expect((await boxesOf(page))[0].rect[0]).toBe(0);
  expect(problems).toEqual([]);
});

test('グラフを加えて数値を直し、紙面の上でも選んで変える', async ({ page }, info) => {
  const problems = await ready(page);
  const text = page.locator('#text');
  for (const preset of ['booklet', 'report']) {
    await page.click(`[data-preset=${preset}]`);
    await page.fill('#text', '前の文章。');
    await choose(page, '#add-chart');
    await page.fill('#chart-title', '来館者（人）');
    await page.selectOption('#chart-kind', '折れ線グラフ');
    await page.locator('#chart-grid input').nth(2).focus();
    // 表計算ソフトからの貼り付け。
    await page.evaluate(() => {
      const data = new DataTransfer();
      data.setData('text/plain', '4月\t1,200\t80\r\n5月\t1,500\t未定\r\n6月\t900\ta|b\r\n');
      // Firefox は、ClipboardEvent に渡した内容を捨てる。
      const event = new Event('paste', { bubbles: true, cancelable: true });
      Object.defineProperty(event, 'clipboardData', { value: data });
      document.activeElement.dispatchEvent(event);
    });
    await expect(page.locator('#chart-note')).toContainText('「未定」「a|b」');
    await page.getByLabel('2行目の系列2').fill('95');
    await page.getByLabel('3行目を消す').click();
    await expect(page.locator('#chart-note')).toBeHidden();
    const chart = `[折れ線グラフ] 来館者（人）${preset === 'booklet' ? '{width=45%}' : ''}\n| 項目 | 数 |  |\n|---|--:|--:|\n| 4月 | 1,200 | 80 |\n| 5月 | 1,500 | 95 |`;
    await expect(text).toHaveValue(`前の文章。\n${chart}`);
    await page.click('#chart-close');
    await settled(page);
    await expect(page.locator('.picked')).toBeVisible();

    // 開いてから閉じるまでは、一回で取り消す。
    await page.click('#page-undo');
    await expect(text).toHaveValue(/^前の文章。\n\[棒グラフ\][^]*三つ目 \| 25 \|$/);
    await page.click('#page-redo');
    await expect(text).toHaveValue(`前の文章。\n${chart}`);
    await settled(page);

    // 題名は紙面の上で直せる。改行すると、グラフの次に段落ができる。
    await page.evaluate(() => { startEditing(); select($('text').value.indexOf('（人）')); });
    await page.keyboard.type('の数');
    await page.keyboard.press('Enter');
    await page.keyboard.type('後の文章。');
    const renamed = chart.replace('来館者（', '来館者の数（');
    await expect(text).toHaveValue(`前の文章。\n${renamed}\n後の文章。`);

    // 次の段落の先頭で消すと、グラフを選ぶ。
    await page.evaluate(() => select($('text').value.indexOf('後の')));
    await page.keyboard.press('Backspace');
    await settled(page);
    await page.keyboard.press('ArrowDown');
    await expect(text).toHaveValue(/（人）\{width=\d+%\}\n/);
    await settled(page);
    const { file } = await savePdf(page, info);
    expect(execFileSync('pdftotext', [file, '-']).toString()).toContain('1,500');
    expect((await inkDifference(page, file, info)).difference).toBeLessThan(0.2);
    await page.evaluate(() => { startEditing(); pick($('text').value.indexOf('[折れ線')); });
    await page.keyboard.press('Enter');
    await expect(page.locator('#chart')).toBeVisible();
    await page.keyboard.press('Escape');
    await settled(page);
    await page.click('#object-remove');
    await expect(text).toHaveValue('前の文章。\n後の文章。');
  }

  // 表の中で押すと、表を残して、同じ数値のグラフを加える。
  const table = '| 品名 | 数 |\n|---|--:|\n| 本 | 3 |';
  await page.fill('#text', `${table}\n終わり`);
  await page.evaluate(() => $('text').setSelectionRange(4, 4));
  await choose(page, '#add-chart');
  await page.click('#chart-close');
  await expect(text).toHaveValue(`${table}\n[棒グラフ]\n${table}\n終わり`);
  await settled(page);

  // つないだセルは、グラフの一行の見出しと、一つずつの数値に直す。
  await page.fill('#text', '| 月 | 来館者 | < |\n| ^ | 本館 | 分館 |\n|---|--:|--:|\n| 4月 | 3 | < |\n終わり');
  await page.evaluate(() => $('text').setSelectionRange(4, 4));
  await choose(page, '#add-chart');
  await page.click('#chart-close');
  await expect(text).toHaveValue(/\n\[棒グラフ\]\n\| 月 \| 本館 \|\n\|---\|--:\|\n\| 4月 \| 3 \|\n終わり$/);

  // 見出しのない表では、先頭の行の数値も見て、残す列を決める。
  await page.fill('#text', '| 甲 | 100 | 1 | 注 |\n| 乙 |  | 2 | 注 |');
  await page.evaluate(() => $('text').setSelectionRange(3, 3));
  await choose(page, '#add-chart');
  await page.click('#chart-close');
  await expect(text).toHaveValue(/\[棒グラフ\]\n\| 甲 \| 100 \| 1 \|\n\| 乙 \|  \| 2 \|$/);

  // 見出しを示す行がない表でも、題名を変えるだけでは数値を失わない。
  for (const [rows, kept] of [
    ['| 4月 | １００ |\n| 5月 | ２００ |', '|  |  |\n|---|--:|\n| 4月 | １００ |\n| 5月 | ２００ |'],
    ['| 組 | 数 |\n|---|--:|\n| < | 10 |\n| \\^ | 20 |', '| 組 | 数 |\n|---|--:|\n| < | 10 |\n| ^ | 20 |'],
    ['| 月 | 売上2025 |\n| 4月 | 100 |', '| 月 | 売上2025 |\n|---|--:|\n| 4月 | 100 |'],
  ]) {
    await page.fill('#text', `[棒グラフ] 題名\n${rows}`);
    await settled(page);
    const marks = () => page.evaluate(() => sheet.pages[0].shapes.filter(([, , stroke]) => !stroke).length);
    const before = await marks();
    await page.evaluate(() => openChart(0));
    await page.fill('#chart-title', '新しい題名');
    await page.click('#chart-close');
    await expect(text).toHaveValue(`[棒グラフ] 新しい題名\n${kept}`);
    await settled(page);
    expect(await marks()).toBe(before);
  }
  // 数値の見分け方を、engine/src/chart.rs の検査と同じ例で確かめる。
  expect(await page.evaluate(() => ['1,200', '▲3.5%', '−12', '￥９８０', '約12万人', '**5**'].filter((cell) => !isNumber(cell)))).toEqual([]);
  expect(await page.evaluate(() => ['', '未定', '10〜20', '1/2', '1億2000万', '第3期', '3-4', '1.2.3'].filter(isNumber))).toEqual([]);

  // グラフをまたいで選んだ文字を消すと、グラフも消える。
  await page.fill('#text', `始めの文章\n[円グラフ] 題名\n${table}\n終わりの文章`);
  await settled(page);
  await page.evaluate(() => { startEditing(); select(3, $('text').value.length - 2); });
  await page.keyboard.press('Delete');
  await expect(text).toHaveValue('始めの文章');
  expect(problems).toEqual([]);
});

const LATIN_FONT = path.join(root, 'examples/web/engine/tests/fonts/KumiTest.ttf');
const SERIF_FONT = path.join(root, 'dist/web/fonts/NotoSerifJP-Regular.otf');

/** 紙面の文字ごとの、書体の番号と色。 */
const looks = (page) => page.evaluate(() => {
  const { glyphs, colors, text } = sheet.pages[0];
  let color = '#000000';
  return Object.fromEntries([...text].map((c, index) => {
    color = colors.find(([at]) => at === index)?.[1] ?? color;
    return [c, `${glyphs[index * 6]} ${color}`];
  }));
});

test('書体と色を加え、ひな形として保存し、ほかの文章に使う', async ({ page }, info) => {
  const problems = await ready(page);
  await page.click('[data-preset=report]');
  await page.fill('#text', '# 見A\n本B文\n| 表 | C |\n|---|---|\n| 値 | 1 |');
  await page.setInputFiles('#font-file', [LATIN_FONT, SERIF_FONT]);
  await expect(page.locator('#fonts li')).toHaveCount(2);
  await page.setInputFiles('#font-file', { name: '違う.ttf', mimeType: 'font/ttf', buffer: Buffer.from('text') });
  await expect(page.locator('#warning')).toContainText('「違う.ttf」を追加できませんでした');
  // 組んでいる途中に起きたことも、次に組み直した後まで知らせる。
  await page.evaluate(() => { refresh(); notice = '途中の知らせ'; changed(0); });
  await settled(page);
  await expect(page.locator('#warning p')).toHaveText('途中の知らせ');
  await expect(page.locator('#fonts li')).toHaveText([/Noto Serif JP/, /組みの検査/]);
  await page.selectOption('[name=family]', 'Noto Serif JP');
  await expect(page.locator('#font-note')).toContainText('「Noto Serif JP」の太字は、初めからある書体で組みます');
  await page.selectOption('[name=headings]', 'gothic');
  await page.selectOption('[name=latin]', '組みの検査');
  await page.fill('[name=headingColor]', '#003a70');
  await page.fill('[name=textColor]', '#222222');
  await page.fill('[name=accentColor]', '#003a70');
  await page.check('[name=filledHeader]');
  await page.click('#add-color');
  await page.fill('#colors [type=text]', '社の赤');
  await page.keyboard.press('Tab');
  await page.fill('#colors [type=color]', '#c8102e');
  await page.selectOption('[name=paper]', 'custom');
  await page.fill('[name=width]', '200');
  await page.fill('[name=height]', '250');
  await page.evaluate(() => {
    const at = $('text').value.indexOf('文');
    $('text').setSelectionRange(at, at + 1);
  });
  await page.locator('#text').focus();
  await pickColor(page, '社の赤');
  await expect(page.locator('#text')).toHaveValue(/本B\[文\]\{社の赤\}/);
  await settled(page);
  expect(await looks(page)).toMatchObject({
    見: '3 #003a70', A: '8 #003a70', 本: '4 #222222', B: '7 #222222', 文: '4 #c8102e', 表: '1 #ffffff', C: '8 #ffffff', 値: '4 #222222',
  });
  await expect(page.locator('#warning')).toBeHidden();
  const { file } = await savePdf(page, info);
  expect((await inkDifference(page, file, info)).difference).toBeLessThan(0.2);

  // 書き出した内容は、MCP サーバーの検査でも同じファイルを読んで確かめる。
  await page.fill('#template-name', '会社の報告書');
  await page.click('#template-save');
  const [download] = await Promise.all([page.waitForEvent('download'), page.getByRole('button', { name: '会社の報告書 を書き出す' }).click()]);
  expect(download.suggestedFilename()).toBe('会社の報告書.json');
  const template = path.join(__dirname, 'template.json');
  expect(JSON.parse(fs.readFileSync(await download.path()))).toEqual(JSON.parse(fs.readFileSync(template)));

  // 色の名前を変えると原稿も変わり、消すと同じ見た目のまま値になる。
  await page.fill('#colors [type=text]', '朱');
  await page.keyboard.press('Tab');
  await expect(page.locator('#text')).toHaveValue(/\[文\]\{朱\}/);
  await page.locator('#colors').getByRole('button').click();
  await expect(page.locator('#text')).toHaveValue(/\[文\]\{#c8102e\}/);

  // 次に開いたときも残り、別の書式から戻せる。
  await page.click('[data-preset=booklet]');
  await settled(page);
  await page.reload();
  await openAll(page);
  await page.fill('#text', '本B[文]{社の赤}');
  await page.getByRole('button', { name: '会社の報告書 を使う' }).click();
  await settled(page);
  await expect(page.locator('#text')).toHaveValue('本B[文]{社の赤}');
  expect(await looks(page)).toMatchObject({ 本: '4 #222222', B: '7 #222222', 文: '4 #c8102e' });
  expect(await page.evaluate(() => [sheet.vertical, Math.round(sheet.width)])).toEqual([false, 567]);

  // 書体を消しても、選んだ名前は残し、代わりの書体で組む。
  await page.locator('#fonts li', { hasText: 'Noto Serif JP' }).getByRole('button').click();
  await expect(page.locator('#warning')).toContainText('書体のファイルがないので、初めからある書体で組んでいます: Noto Serif JP');
  await expect(page.locator('[name=family]')).toHaveValue('Noto Serif JP');
  expect((await looks(page)).本).toBe('2 #222222');

  // ほかの人から受け取ったファイルも使える。同じ名前のひな形は残す。
  await page.setInputFiles('#template-file', template);
  await expect(page.locator('#templates li span')).toHaveText(['会社の報告書', '会社の報告書-2']);
  await page.setInputFiles('#template-file', { name: '違う.json', mimeType: 'application/json', buffer: Buffer.from('{}') });
  await expect(page.locator('#warning')).toContainText('ひな形のファイルではありません');
  expect(problems).toEqual([]);
});

test('ひな形を使うと、定型の用紙も、保存したときの設定に戻る', async ({ page }) => {
  const problems = await ready(page);
  for (const preset of ['booklet', 'report']) {
    await page.click(`[data-preset=${preset}]`);
    await page.selectOption('[name=columns]', '4');
    await page.selectOption('[name=runningHead]', 'both');
    await page.fill('[name=gutter]', '3');
    await page.check('[name=facing]');
    await settled(page);
    const values = await page.evaluate(() => readForm());
    await page.fill('#template-name', preset);
    await page.click('#template-save');
    await page.click(`[data-preset=${preset === 'booklet' ? 'report' : 'booklet'}]`);
    await page.selectOption('[name=runningHead]', 'none');
    await page.getByRole('button', { name: `${preset} を使う` }).click();
    await settled(page);
    // 文章は、ひな形に含めない。
    expect(await page.evaluate(() => readForm())).toEqual({ ...values, text: expect.any(String) });
    await expect(page.locator('#save')).toBeEnabled();
  }
  // 選択肢にない値は使わず、今の設定を残す。
  const broken = { format: 'kumi-template', version: 1, name: 5, settings: { paper: 'A0', direction: '斜め', columns: 9, fontSize: '大', runningHead: 1, colors: [null, 1, { name: 2, value: '#000000' }, { name: '[', value: '#000000' }, { name: '色', value: 3 }] } };
  const before = await page.evaluate(() => readForm());
  await page.setInputFiles('#template-file', { name: '壊れた.json', mimeType: 'application/json', buffer: Buffer.from(JSON.stringify(broken)) });
  await settled(page);
  await page.getByRole('button', { name: 'ひな形 を使う' }).click();
  await settled(page);
  expect(await page.evaluate(() => readForm())).toEqual(before);
  expect(problems).toEqual([]);
});

test('設定、ひな形、画像の削除も、文章を失わずに取り消せる', async ({ page }) => {
  const problems = await ready(page);
  await page.fill('#text', '自分で書いた長い文章です。');
  await page.selectOption('[name=paper]', '210x297');
  await page.keyboard.press('ControlOrMeta+z');
  await expect(page.locator('[name=paper]')).toHaveValue('148x210');
  await expect(page.locator('#text')).toHaveValue('自分で書いた長い文章です。');
  await page.keyboard.press('ControlOrMeta+Shift+z');
  await expect(page.locator('[name=paper]')).toHaveValue('210x297');
  await page.fill('[name=marginTop]', '40');
  await page.click('[data-preset=booklet]');
  await expect(page.locator('[name=marginTop]')).toHaveValue('20');
  await page.locator('#toast').getByRole('button', { name: '元に戻す' }).click();
  await expect(page.locator('[name=marginTop]')).toHaveValue('40');
  await expect(page.locator('[name=paper]')).toHaveValue('210x297');
  await page.setInputFiles('#image-file', { name: '写真.png', mimeType: 'image/png', buffer: await picture(page, 'image/png') });
  await expect(page.locator('#text')).toHaveValue(/写真/);
  await settled(page);
  await page.getByRole('button', { name: '写真.png を消す' }).click();
  await expect(page.locator('#text')).toHaveValue('自分で書いた長い文章です。');
  await page.click('#page-undo');
  await settled(page);
  await expect(page.locator('#text')).toHaveValue(/写真/);
  await expect(page.locator('#warning')).toBeHidden();
  expect(await page.evaluate(() => sheet.pages.flatMap((page) => page.images).length)).toBe(1);

  // 使っていない画像を消したときは、画像だけを戻す。
  await page.fill('#text', '画像のない文章。');
  await page.getByRole('button', { name: /^写真.png（使っていません） を消す/ }).click();
  await expect(page.locator('#images li')).toHaveCount(0);
  await page.locator('#toast').getByRole('button', { name: '元に戻す' }).click();
  await expect(page.locator('#images li')).toHaveCount(1);
  await expect(page.locator('#text')).toHaveValue('画像のない文章。');

  // 登録した色の値も、紙面と保存に反映し、取り消せる。
  await page.click('#add-color');
  await page.fill('#text', '[色]{会社の色}の文章。');
  await page.fill('#colors [type=color]', '#aa2200');
  await settled(page);
  const shown = () => page.evaluate(() => sheet.pages[0].colors.map(([, color]) => color));
  expect(await shown()).toContain('#aa2200');
  expect(await page.evaluate(() => JSON.parse(localStorage.getItem(STORE)).colors[0].value)).toBe('#aa2200');
  await page.click('#page-undo');
  await settled(page);
  expect(await shown()).toContain('#0b5d4e');
  expect(problems).toEqual([]);
});

test('入れた物は、今見ている紙面の近くに入り、選んだ状態になる', async ({ page }) => {
  const problems = await ready(page);
  await page.click('[data-preset=report]');
  await page.fill('#text', Array.from({ length: 150 }, (_, i) => `${i}番目の段落です。`).join('\n'));
  await settled(page);
  await leave(page);
  await page.locator('.page').nth(2).evaluate((shown) => shown.scrollIntoView());
  for (const [id, shown] of [['#add-table', '#table-tools'], ['#add-box', '#frame-tools'], ['#add-chart', '#chart-tools']]) {
    await choose(page, id);
    if (id === '#add-chart') await page.click('#chart-close');
    await settled(page);
    await expect(page.locator(shown)).toBeVisible();
    await expect(page.locator('.page .picked, .page .caret').first()).toBeInViewport();
    await page.keyboard.press('Escape');
  }
  const text = await manuscript(page);
  expect(text.indexOf('| 項目')).toBeGreaterThan(text.indexOf('40番目'));
  expect(problems).toEqual([]);
});

test('文章を貼り付けて始め、見本と白紙からも前の文書に戻れる', async ({ page }) => {
  const problems = [];
  page.on('pageerror', (error) => problems.push(error.message));
  await page.goto('/');
  await expect(page.locator('#save')).toBeEnabled({ timeout: 30_000 });
  await page.click('#welcome-paste');
  await expect(page.locator('#paste-use')).toBeDisabled();
  await page.fill('#paste-text', '# 議事録\n決まったこと。');
  await page.click('#paste-use');
  await expect(page.locator('#welcome')).toBeHidden();
  await expect(page.locator('#doc-title')).toHaveText('議事録');
  await expect(page.locator('#text')).toHaveValue('# 議事録\n決まったこと。');
  // 短い行は見出しに、点で始まる行は箇条書きにし、貼ったままにも戻せる。
  const letter = '会報 第12号\n\n秋の集まりには、三十人が参加しました。\n次の集まりについて\n次の集まりは、十二月に図書館の二階で開きます。申し込みは要りません。\n\n持ち物\n・筆記用具\n・上着\n\n山田 太郎';
  await choose(page, '#new-paste');
  await page.fill('#paste-text', letter);
  await page.click('#paste-use');
  await expect(page.locator('#text')).toHaveValue('# 会報 第12号\n\n秋の集まりには、三十人が参加しました。\n## 次の集まりについて\n次の集まりは、十二月に図書館の二階で開きます。申し込みは要りません。\n\n## 持ち物\n- 筆記用具\n- 上着\n\n山田 太郎');
  await expect(page.locator('#doc-title')).toHaveText('会報 第12号');
  await page.getByRole('button', { name: '貼ったままに戻す' }).click();
  await expect(page.locator('#text')).toHaveValue(letter);
  // 全体が入れ替わる取り消しの後は、何も選ばない。
  await page.click('#page-undo');
  await expect(page.locator('#text')).toHaveValue('# 議事録\n決まったこと。');
  expect(await page.evaluate(() => $('text').selectionStart === $('text').selectionEnd)).toBe(true);
  for (const id of ['#sample-report', '#new-blank']) {
    await choose(page, id);
    await expect(page.locator('#text')).not.toHaveValue(/議事録/);
    await page.locator('#toast button').click();
    await expect(page.locator('#toast')).toBeHidden();
    await expect(page.locator('#text')).toHaveValue('# 議事録\n決まったこと。');
  }
  await page.reload();
  await expect(page.locator('#save')).toBeEnabled({ timeout: 30_000 });
  await expect(page.locator('#welcome')).toBeHidden();
  expect(problems).toEqual([]);
});

test('体裁の見出しは、どこを押しても開き、同じ体裁では取り消しを勧めない', async ({ page }) => {
  const problems = await ready(page);
  for (const section of await page.locator('details.section').all()) await section.evaluate((details) => { details.open = false; });
  for (const share of [0.1, 0.3, 0.5, 0.7, 0.97]) {
    for (const id of ['paper', 'layout', 'letters', 'colors', 'cover', 'running']) {
      const summary = page.locator(`#section-${id} > summary`);
      const { width, height } = await summary.boundingBox();
      await summary.click({ position: { x: width * share, y: height / 2 } });
      await expect(page.locator(`#section-${id}`)).toHaveAttribute('open', '');
      await summary.click({ position: { x: width * share, y: height / 2 } });
    }
  }
  await page.click('[data-preset=report]');
  await expect(page.locator('#toast button')).toBeVisible();
  await page.click('[data-preset=report]');
  await expect(page.locator('#toast button')).toHaveCount(0);
  expect(problems).toEqual([]);
});

test('貼り付けた文章の種類に合わせて、見出しを付けるか、そのままにする', async ({ page }) => {
  await ready(page);
  const dress = (text) => page.evaluate((text) => dressUp(text), text);
  // 年度で始まる題名と、番号の付いた章。所属、氏名、日付は本文のままにする。
  const report = (await dress('2026年度 事業報告書\n総務部 山田太郎\n2027年1月15日\n\n1. はじめに\n事業の拡大に取り組みました。\n2. 実績\n・新規の契約が十二件\n(1) 売上\n一割増えました。'));
  expect(report.text).toBe('# 2026年度 事業報告書\n総務部 山田太郎\n2027年1月15日\n\n## 1. はじめに\n事業の拡大に取り組みました。\n## 2. 実績\n- 新規の契約が十二件\n### (1) 売上\n一割増えました。');
  expect(report.count).toEqual({ headings: 4, items: 1, tables: 0 });
  expect((await dress('令和8年度 事業報告\n1. 概要\n本年度は増えました。')).text).toBe('# 令和8年度 事業報告\n## 1. 概要\n本年度は増えました。');
  expect((await dress('懇親会のご案内\n\n1. 日時\n1月20日 14時\n2. 場所\n本館の三階')).text).toBe('# 懇親会のご案内\n\n## 1. 日時\n1月20日 14時\n## 2. 場所\n本館の三階');
  // 「■」は、同じ印が続くときだけ箇条書きにする。
  expect((await dress('定例会議 議事録\n\n■議題\n1. 予算\n2. 新製品\n\n■決定事項\n・据え置く\n・四月に出す\n【次回】\n二月に開く。')).text).toBe('# 定例会議 議事録\n\n## 議題\n1. 予算\n2. 新製品\n\n## 決定事項\n- 据え置く\n- 四月に出す\n## 次回\n二月に開く。');
  expect((await dress('持ち物です。\n■筆記用具\n■上着')).text).toBe('持ち物です。\n- 筆記用具\n- 上着');
  expect((await dress('打ち合わせメモ\n\n予算の件\n日程の件')).text).toBe('# 打ち合わせメモ\n\n予算の件\n日程の件');
  expect((await dress('会報\n\n活動報告\n(1) 里山歩き\n晴れでした。')).text).toBe('# 会報\n\n## 活動報告\n### (1) 里山歩き\n晴れでした。');
  // 表計算ソフトから写した表。
  const sheets = await dress('売上です。\n品目\t数\tメモ\nりんご\t1,200\ta|b\nみかん\t\t');
  expect(sheets.text).toBe('売上です。\n| 品目 | 数 | メモ |\n|---|--:|---|\n| りんご | 1,200 | a\\|b |\n| みかん |  |  |');
  expect(sheets.count.tables).toBe(1);
  for (const plain of [
    '山田 太郎 様\n\n拝啓\n時下ますますご清祥のこととお喜び申し上げます。\n敬具',
    '雨の朝\n窓の外は雨\n\n歩き出す\n傘の中',
    '用意する物は次の通りです。\n1. 筆記用具\n2. 上着\n3. 弁当\n\n雨の日は休みです。',
    '**太字**のある文章\n\n本文です。',
  ]) expect((await dress(plain)).text).toBe(plain);
});

test('図表をどの順に続けて入れても、混ざらない', async ({ page }) => {
  const problems = await ready(page);
  const kinds = ['table', 'chart', 'box', 'rule', 'break'];
  const shapes = () => page.evaluate(() => {
    const text = $('text').value;
    const found = [];
    for (let at = 0; at <= text.length;) {
      const line = lineAt(text, at);
      const chart = chartAt(text, at);
      const rows = ['table', 'rule'].includes(line.kind) && !chart ? tableLines(text, line) : null;
      if (chart) found.push(`chart ${chart.rows.length}`);
      else if (rows) found.push(`table ${rows.length}`);
      else if (text.slice(line.from, line.to).trim()) found.push(text.slice(line.from, line.to).slice(0, 4));
      at = (chart?.to ?? rows?.at(-1).to ?? line.to) + 1;
    }
    return found;
  });
  const alone = { table: ['table 4'], chart: ['chart 5'], box: ['[囲み]', 'ここに文', '[囲み終'], rule: ['---'], break: ['==='] };
  for (const first of kinds) {
    for (const second of kinds) {
      await page.evaluate(() => { stopEditing(); $('text').value = '本文。\n次。\n| 後 | 表 |\n| 1 | 2 |'; changed(0); });
      await settled(page);
      await page.evaluate(() => { source = false; startEditing(); select(1); });
      for (const kind of [first, second]) {
        await page.evaluate((kind) => { $(`add-${kind}`).click(); if (kind === 'chart') $('chart').close(); }, kind);
        await settled(page);
      }
      const now = await shapes();
      // 表の次のグラフは、表の数値を写す。
      const wanted = [...alone[first], ...(`${first} ${second}` === 'table chart' ? ['chart 4'] : alone[second]), 'table 2', '本文。', '次。'];
      expect([...now].sort(), `${first} の次に ${second}`).toEqual(wanted.sort());
      expect(await page.evaluate(() => sheet.pages.flatMap(({ boxes }) => boxes.flatMap(([, , , , troubles]) => troubles)))).toEqual([]);
    }
  }
  expect(problems).toEqual([]);
});

test('編集を終えてから続けて入れても、入れた順に並ぶ', async ({ page }) => {
  const problems = await ready(page);
  await page.fill('#text', '一つ目の段落。\n二つ目の段落。\n三つ目の段落。');
  await settled(page);
  await page.evaluate(() => { source = false; startEditing(); select(2); });
  await choose(page, '#add-chart');
  await page.click('#chart-close');
  for (const id of ['#add-table', '#add-box']) {
    await settled(page);
    await page.keyboard.press('Escape');
    await page.keyboard.press('Escape');
    expect(await page.evaluate(() => editing)).toBe(false);
    await choose(page, id);
  }
  await expect(page.locator('#text')).toHaveValue(/^一つ目の段落。\n\[棒グラフ\][^]*\| 三つ目[^]*\n\n\| 項目 \| 内容[^]*二つ目[^]*\[囲み\][^]*\[囲み終わり\]\n二つ目の段落。/);
  expect(problems).toEqual([]);
});

test('拡大を勧めるのは一度だけで、拡大した後も続けて打てる', async ({ page }) => {
  const problems = await ready(page);
  await page.evaluate(() => openSample('report'));
  await settled(page);
  await leave(page);
  await page.setViewportSize({ width: 900, height: 700 });
  await page.selectOption('#zoom', 'page');
  await page.mouse.click(...await spotOf(page, '本報告は'));
  await page.getByRole('button', { name: '拡大する' }).click();
  await expect(page.locator('.caret')).toBeInViewport();
  await page.keyboard.type('追記');
  await expect(page.locator('#text')).toHaveValue(/追記/);
  await expect(page.locator('#text-tools')).toBeVisible();
  expect(problems).toEqual([]);
});

test('表の直後の囲みは表を壊さず、編集を終えた後は選んでいた文字を囲まない', async ({ page }) => {
  const problems = await ready(page);
  await page.fill('#text', '一行目。\n二行目。');
  await settled(page);
  await page.evaluate(() => { source = false; startEditing(); select(0, 3); });
  await page.keyboard.press('Escape');
  await choose(page, '#add-box');
  await expect(page.locator('#text')).toHaveValue(/^一行目。\n[^]*\[囲み\] 題名/);
  await page.fill('#text', '一行目。');
  await settled(page);
  await choose(page, '#add-table');
  await settled(page);
  await choose(page, '#add-box');
  await expect(page.locator('#text')).toHaveValue(/\| 二つ目 \|[^\n]*\n\[囲み\] 題名/);
  // 表からグラフを作るときは、数値のない列を除く。
  await page.fill('#text', '| 月 | 担当 | 数 |\n|---|---|--:|\n| 四月 | 山田 | 30 |');
  await page.evaluate(() => { source = false; startEditing(); select($('text').value.indexOf('四月')); });
  await choose(page, '#add-chart');
  await expect(page.locator('#text')).toHaveValue(/\[棒グラフ\] \{width=45%\}\n\| 月 \| 数 \|\n\|---\|--:\|\n\| 四月 \| 30 \|$/);
  expect(problems).toEqual([]);
});

test('使えない設定は理由を示し、直すと元に戻る', async ({ page }) => {
  await ready(page);
  await page.fill('[name=marginSide]', '100');
  await expect(page.locator('#warning')).toContainText('余白');
  await expect(page.locator('#save')).toBeDisabled();
  // 紙面は最後に組めたまま残し、直す欄に使える値を示す。
  await expect(page.locator('.page').first()).toBeVisible();
  await expect(page.locator('[name=marginSide]')).toHaveAttribute('aria-invalid', 'true');
  await expect(page.locator('.field-error')).toContainText('mm 以下');
  await page.fill('[name=marginTop]', '500');
  await expect(page.locator('.field-error')).toContainText('0〜200');
  await page.fill('[name=marginTop]', '20');
  await page.fill('[name=marginSide]', '18');
  await expect(page.locator('#save')).toBeEnabled();
  await expect(page.locator('#warning')).toBeHidden();
});

test('入稿用の PDF を、塗り足しとトンボを付けて CMYK で保存する', async ({ page }, info) => {
  const problems = await ready(page);
  const [name, buffer] = ['photo.png', await picture(page, 'image/png')];
  await page.setInputFiles('#image-file', { name, mimeType: 'image/png', buffer });
  // 画像の読み込みは後で終わる。原稿に入るのを待ってから、文章を入れ替える。
  await expect(page.locator('#text')).toHaveValue(/photo\.png/);
  await page.fill('#text', `![](${name}){全面 page=1}\n${'===\n本文\n'.repeat(5)}`);
  await settled(page);
  const saved = async () => {
    const [download] = await Promise.all([page.waitForEvent('download'), page.click('#press-save')]);
    const file = info.outputPath(download.suggestedFilename());
    await download.saveAs(file);
    return { file, about: execFileSync('pdfinfo', ['-box', file]).toString() };
  };
  await choose(page, '#press-open');
  await expect(page.locator('#press-size')).toHaveText('仕上がり 148 × 210 mm、6 ページ');
  await expect(page.locator('#press-issues')).toContainText(/1 ページ目解像度が \d+ ppi/);
  await expect(page.locator('#press-issues')).toContainText('あと 2 ページ必要です');
  const first = await saved();
  expect(first.file).toMatch(/_入稿用\.pdf$/);
  expect(fs.readFileSync(first.file).includes('(JCS2011)')).toBe(true);
  expect(first.about).toMatch(/MediaBox:\s+0\.00\s+0\.00\s+504\.5[^]*TrimBox:\s+42\.5[^]*PDF\/X-4/);
  expect(execFileSync('pdfimages', ['-list', first.file]).toString()).toMatch(/image\s+800\s+400\s+cmyk/);

  // 端に敷いた写真が、塗り足しまで届く。
  const image = info.outputPath('press');
  execFileSync('pdftoppm', ['-png', '-singlefile', '-r', '72', first.file, image]);
  const at = (x, y) => page.evaluate(async ({ x, y, png }) => {
    const bitmap = await createImageBitmap(await (await fetch(`data:image/png;base64,${png}`)).blob());
    const context = new OffscreenCanvas(bitmap.width, bitmap.height).getContext('2d');
    context.drawImage(bitmap, 0, 0);
    return Math.max(...context.getImageData(x, y, 1, 1).data.slice(0, 3));
  }, { x, y, png: fs.readFileSync(`${image}.png`).toString('base64') });
  expect(await at(37, 60)).toBeLessThan(200);
  expect(await at(30, 60)).toBe(255);

  // 保存し終えると窓を閉じ、紙面の上で知らせる。
  await expect(page.locator('#press')).toBeHidden();
  await expect(page.locator('#toast')).toContainText('_入稿用.pdf');
  await expect(page.locator('#status')).toBeEmpty();
  await choose(page, '#press-open');
  // 印刷所の指定は、次に開いたときも残る。
  await page.setInputFiles('#press-file', path.join(root, 'examples/web/engine/tests/press/test-cmyk.icc'));
  await expect(page.locator('#press-profile option:checked')).toHaveText('Kumi test CMYK');
  await page.uncheck('#press-marks');
  await page.fill('#press-bleed', '5');
  await page.locator('#press-bleed').blur();
  await page.reload();
  await openAll(page);
  await choose(page, '#press-open');
  await expect(page.locator('#press-profile option:checked')).toHaveText('Kumi test CMYK');
  const second = await saved();
  expect(second.about).toMatch(/MediaBox:\s+0\.00\s+0\.00\s+447\.8/);
  expect(fs.readFileSync(second.file).includes('(Custom)')).toBe(true);

  await choose(page, '#press-open');
  await page.setInputFiles('#press-file', { name: 'wrong.icc', mimeType: 'application/octet-stream', buffer });
  await expect(page.locator('#press-note')).toContainText('CMYK');
  await page.fill('#press-bleed', '30');
  await page.click('#press-save');
  await expect(page.locator('#press-note')).toContainText('0〜20 mm');
  // 直すところを押すと、そのページに移る。
  await page.locator('#press-issues button').first().click();
  await expect(page.locator('#press')).toBeHidden();
  expect(problems).toEqual([]);
});

test('印刷の画面を開くか、PDF を開くリンクを出す', async ({ page, browserName }) => {
  await page.addInitScript(() => {
    // 印刷の画面は操作できないので、呼ばれたことだけを記録する。
    const { get } = Object.getOwnPropertyDescriptor(HTMLIFrameElement.prototype, 'contentWindow');
    Object.defineProperty(HTMLIFrameElement.prototype, 'contentWindow', {
      get() {
        const real = get.call(this);
        return this.title === '印刷用の PDF' ? { focus() {}, print() { window.printed = real !== null; } } : real;
      },
    });
  });
  await ready(page);
  await choose(page, '#print');
  const link = page.locator('#toast a');
  await expect(link).toHaveText('PDF を開く');
  expect(await link.evaluate(async (a) => (await (await fetch(a.href)).text()).slice(0, 5))).toBe('%PDF-');
  if (browserName === 'chromium' && await page.evaluate(() => navigator.pdfViewerEnabled)) {
    await expect.poll(() => page.evaluate(() => window.printed)).toBe(true);
  }
});

test('スマートフォンの幅で横にはみ出さない', async ({ page }) => {
  await page.setViewportSize({ width: 375, height: 700 });
  await ready(page);
  expect(await page.evaluate(() => document.documentElement.scrollWidth)).toBe(375);
  // 欄の右端が、隠れた部分に出ていない。
  await page.click('#panel-open');
  await page.click('#add-color');
  expect(await page.evaluate(() => Math.max(...[...form.querySelectorAll('input, select, button, textarea')].filter((field) => field.offsetParent).map((field) => field.getBoundingClientRect().right)))).toBeLessThanOrEqual(375);
  await expect(page.locator('.page').first()).toBeAttached();
});

test('スマートフォンでは紙面を先に見せ、指で選んで直し、いつでも保存できる', async ({ browser, browserName }) => {
  test.skip(browserName === 'firefox', 'Firefox では、スマートフォンの画面をまねできない。');
  const context = await browser.newContext({ viewport: { width: 390, height: 844 }, isMobile: true, hasTouch: true, baseURL: 'http://127.0.0.1:8123' });
  const page = await context.newPage();
  await page.goto('/');
  await expect(page.locator('#save')).toBeEnabled({ timeout: 30_000 });
  await expect(page.locator('.page').first()).toBeInViewport({ ratio: 0.5 });
  await page.touchscreen.tap(...await spotOf(page, '駅前の時計', 0.5));
  await settled(page);
  await expect(page.locator('#text-tools')).toBeVisible();
  for (const id of ['#save', '#page-undo', '#page-done', '#more-open']) await expect(page.locator(id)).toBeInViewport({ ratio: 1 });
  // 端のつまみで、選ぶ範囲を広げる。
  await page.evaluate(() => { const at = $('text').value.indexOf('駅前'); select(at, at + 2); });
  await expect(page.locator('.selection-end')).toHaveCount(2);
  const [x, y] = await page.locator('.selection-end').last().evaluate((end) => { const { left, top } = end.getBoundingClientRect(); return [left, top]; });
  await page.locator('.selection-end').last().dispatchEvent('pointerdown', { clientX: x, clientY: y, pointerId: 1, pointerType: 'touch' });
  await page.evaluate(([x, y]) => {
    for (const type of ['pointermove', 'pointerup']) dispatchEvent(new PointerEvent(type, { clientX: x, clientY: y + 45, pointerId: 1, pointerType: 'touch' }));
  }, [x, y]);
  expect(await page.evaluate(() => { const { start, end } = selection(); return $('text').value.slice(start, end).length; })).toBeGreaterThan(3);
  await page.tap('#page-done');
  await page.tap('#panel-open');
  await expect(page.locator('#panel')).toBeInViewport();
  await expect(page.locator('.page').first()).toBeInViewport();
  await context.close();
});

test('一つの HTML にまとめた版は、ファイルを開くだけで動く', async ({ page }, info) => {
  const problems = await ready(page, pathToFileURL(path.join(root, 'dist/kumi-web-demo.html')).href);
  const { file } = await savePdf(page, info);
  expect(fs.readFileSync(file).subarray(0, 5).toString()).toBe('%PDF-');
  expect(problems).toEqual([]);
});

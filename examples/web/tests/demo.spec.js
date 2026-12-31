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
  await expect(page.locator('#save')).toBeEnabled({ timeout: 30_000 });
  return problems;
}

/** 設定を変えた後、組み直しが終わるまで待つ。 */
async function settled(page) {
  await page.waitForTimeout(250);
  await page.evaluate(() => running);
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
    await page.click(`[data-preset=${preset}]`);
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
  await page.locator('.segments span', { hasText: '横書き' }).click();
  await page.selectOption('[name=paper]', 'custom');
  await page.fill('[name=width]', '100');
  await page.fill('[name=height]', '80');
  await settled(page);
  expect(await page.evaluate(() => [sheet.vertical, Math.round(sheet.width), Math.round(sheet.height)])).toEqual([false, 283, 227]);
  await page.reload();
  await expect(page.locator('#save')).toBeEnabled({ timeout: 30_000 });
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
  await page.click('#add-table');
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
  await expect(page.locator('#save')).toBeEnabled({ timeout: 30_000 });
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
  const text = page.locator('#text');
  await text.fill('# 題名\n大事な予定\n一つ目\n二つ目');
  const select = (start, end) => text.evaluate((field, range) => { field.focus(); field.setSelectionRange(...range); }, [start, end]);
  await select(5, 8);
  await page.click('#bold');
  await page.selectOption('#color', '赤');
  await expect(text).toHaveValue('# 題名\n[**大事な**]{赤}予定\n一つ目\n二つ目');
  const end = (await text.inputValue()).length;
  await select(end - 7, end);
  await page.click('[data-list=number]');
  await expect(text).toHaveValue(/予定\n1\. 一つ目\n2\. 二つ目$/);
  await page.click('[data-list=number]');
  await expect(text).toHaveValue(/予定\n一つ目\n二つ目$/);
  // 行末の改行まで選んでも、次の行は変えない。
  await select(end - 7, end - 3);
  await page.click('[data-list=number]');
  await expect(text).toHaveValue(/予定\n1\. 一つ目\n二つ目$/);
  await page.click('[data-list=number]');
  await select(end - 7, end);
  await page.click('[data-list=bullet]');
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
  for (const type of ['paste', 'drop']) {
    await page.evaluate(async ({ type, png }) => {
      const blob = await (await fetch(`data:image/png;base64,${png}`)).blob();
      const transfer = new DataTransfer();
      transfer.items.add(new File([blob], `${type}.png`, { type: 'image/png' }));
      const event = type === 'paste' ? new Event('paste', { cancelable: true, bubbles: true }) : new DragEvent('drop', { cancelable: true, bubbles: true, dataTransfer: transfer });
      if (type === 'paste') Object.defineProperty(event, 'clipboardData', { value: transfer });
      document.querySelector('#text').dispatchEvent(event);
    }, { type, png });
    await expect(page.locator('#text')).toHaveValue(new RegExp(`\\(${type}\\.png\\)`));
  }
  await settled(page);
  expect(await page.evaluate(() => sheet.pages.flatMap((page) => page.images).length)).toBe(2);
});

test('表紙、目次、柱、改ページを付け、次に開いたときも残る', async ({ page }, info) => {
  await ready(page);
  await page.click('[data-preset=report]');
  await page.fill('#text', '# 一章\n本文。\n## 節\n本文。');
  await page.click('#add-break');
  await expect(page.locator('#text')).toHaveValue(/\n===$/);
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
  await expect(page.locator('.page')).toHaveCount(4);
  // ひな形を替えても、表紙と目次は外さない。
  await page.click('[data-preset=booklet]');
  await expect(page.locator('[name=direction][value=vertical]')).toBeChecked();
  await expect(page.locator('[name=cover]')).toBeChecked();
});

test('使えない設定は理由を示し、直すと元に戻る', async ({ page }) => {
  await ready(page);
  await page.fill('[name=marginSide]', '100');
  await expect(page.locator('#warning')).toContainText('余白');
  await expect(page.locator('#save')).toBeDisabled();
  await page.fill('[name=marginSide]', '18');
  await expect(page.locator('#save')).toBeEnabled();
  await expect(page.locator('#warning')).toBeHidden();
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
  await page.click('#print');
  const link = page.locator('#status a');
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
  await expect(page.locator('.page').first()).toBeAttached();
});

test('一つの HTML にまとめた版は、ファイルを開くだけで動く', async ({ page }, info) => {
  const problems = await ready(page, pathToFileURL(path.join(root, 'dist/pine-web-demo.html')).href);
  const { file } = await savePdf(page, info);
  expect(fs.readFileSync(file).subarray(0, 5).toString()).toBe('%PDF-');
  expect(problems).toEqual([]);
});

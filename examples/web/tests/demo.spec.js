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

const path = require('path');
const root = path.resolve(__dirname, '../../..');

module.exports = {
  testDir: __dirname,
  outputDir: path.join(root, '.tmp/web-tests'),
  fullyParallel: true,
  timeout: 60_000,
  forbidOnly: Boolean(process.env.CI),
  reporter: 'list',
  use: {
    baseURL: 'http://127.0.0.1:8123',
    locale: 'ja-JP',
    // 日本語のファイル名で保存できる環境にそろえる。
    launchOptions: { env: { ...process.env, LC_ALL: 'C.UTF-8' } },
  },
  webServer: {
    command: `python3 -m http.server 8123 --bind 127.0.0.1 --directory "${path.join(root, 'dist/web')}" 2>/dev/null`,
    url: 'http://127.0.0.1:8123/',
  },
  projects: ['chromium', 'firefox', 'webkit'].map((name) => ({ name, use: { browserName: name } })),
};

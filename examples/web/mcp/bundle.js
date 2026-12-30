// サーバーと依存するライブラリを server.js にまとめ、ライブラリの著作権表示を NOTICE.txt に足す。
import { appendFileSync, readdirSync, readFileSync, writeFileSync } from 'node:fs';
import { dirname, join, resolve } from 'node:path';
import { fileURLToPath } from 'node:url';
import { build } from 'esbuild';

const source = dirname(fileURLToPath(import.meta.url));
const out = resolve(process.argv[2]);

const { metafile } = await build({
  entryPoints: [join(source, 'server.js')],
  outfile: join(out, 'server.js'),
  bundle: true,
  platform: 'node',
  target: 'node20',
  format: 'esm',
  metafile: true,
  absWorkingDir: source,
  // CommonJS のライブラリが使う require を、ESM の中でも使えるようにする。
  banner: { js: "import { createRequire } from 'node:module'; const require = createRequire(import.meta.url);" },
});
writeFileSync(join(out, 'package.json'), '{ "type": "module" }\n');

const packages = new Set(Object.keys(metafile.inputs).flatMap((path) => path.match(/.*node_modules\/(?:@[^/]+\/)?[^/]+/) ?? []));
for (const path of [...packages].sort()) {
  const folder = join(source, path);
  const { name, version, license } = JSON.parse(readFileSync(join(folder, 'package.json')));
  const files = readdirSync(folder).filter((file) => /^(licen[sc]e|notice)/i.test(file));
  if (!files.length && license !== 'Apache-2.0') throw new Error(`${name} のライセンスの全文がない`);
  const texts = files.map((file) => readFileSync(join(folder, file), 'utf8'));
  appendFileSync(join(out, 'NOTICE.txt'), `${'-'.repeat(72)}\n${name} ${version} ${license}\n\n${texts.join('\n') || 'Apache License 2.0 を適用する。全文は、このファイルのほかの項目にある。\n'}`);
}

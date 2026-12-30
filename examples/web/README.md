# Pine 組版デモ

文章を貼り付けると、縦書きや横書きの紙面に組み、PDF の保存と印刷ができるブラウザーのデモ。組版には、iOS と Android の SDK と同じ `crates/pine-core` を使う。文章はブラウザーの中だけで処理し、外部に送らない。

AI エージェントから同じ紙面を作るには、[MCP サーバー](mcp/README.md)を使う。

## 使い方

1. 「縦書きの冊子（A5）」か「横書きの報告書（A4）」を選ぶ。
2. 「文章」に自分の文章を貼り付ける。入力するたびに紙面を組み直す。
3. 必要に応じて、組み方向、用紙、余白、段数、書体、文字の大きさなどを変える。
4. 「PDF を保存」か「印刷」を押す。

文章と設定はブラウザーに保存し、次に開いたときに元に戻す。

文章には次の記法を使える。改行ごとに一つの段落になり、空の行は無視する。

| 書き方 | 結果 |
|---|---|
| `# 見出し`、`## 見出し`、`### 見出し` | 大、中、小の見出し |
| `漢字《かんじ》` | 直前の漢字にルビを付ける |
| `｜ABC《エービーシー》` | `｜` から後ろにルビを付ける |
| `《《強調》》` | 傍点を付ける |
| `- 項目` | 箇条書き |
| `---` | 区切りの線 |

縦書きでは、1〜2桁の半角数字を縦中横にする。

印刷は、ブラウザーの PDF 表示を使って行う。印刷の画面が開かないブラウザーでは、画面上部の「PDF を開く」から印刷する。用紙の大きさを保つには、印刷の設定で倍率を100%にする。

## ビルド

Linux に、rustup で入れた Rust、Python 3、curl を用意する。

```sh
rustup target add wasm32-unknown-unknown
scripts/build-web-demo.sh --single
python3 -m http.server 8000 --bind 127.0.0.1 --directory dist/web
```

`http://127.0.0.1:8000/` で開く。`dist/web` は、そのまま静的なファイルとして配信できる。`--single` を付けると、サーバーがなくても開くだけで使える `dist/pine-web-demo.html`（約34 MB）も作る。

書体は Noto Serif JP と Noto Sans JP を使う。初回のビルドで取得し、内容をハッシュ値で確かめて `.tmp/web-fonts` に保存する。

## 仕組み

```text
文章と設定 → XHTML と CSS → pine-core → 字形と位置 ┬→ Canvas（画面）
                             ↑                      └→ PDF（保存と印刷）
                       HarfRust で文字幅を計測
```

計測、組版、PDF の書き出しを一つの WebAssembly にまとめ、画面とは別のスレッドで動かす。画面と PDF は同じ字形の位置から描くので、改行もページの区切りも一致する。画面では、ブラウザーの文字の描画を使わず、書体の輪郭を Canvas に描く。

| 場所 | 内容 |
|---|---|
| `engine/src/markup.rs` | 記法を XHTML に変える |
| `engine/src/text.rs` | 書体の読み込みと文字の計測 |
| `engine/src/compose.rs` | 用紙、余白、段への配置 |
| `engine/src/pdf.rs` | PDF の書き出し |
| `engine/src/agent.rs` | [MCP サーバー](mcp/README.md)が使う、紙面の検査と画像の書き出し |
| `engine/src/lib.rs` | ブラウザーから呼ぶ関数 |
| `site` | 画面、別スレッドの処理、見本の文章 |

## 検査

ビルドした後に実行する。`npx playwright install` は、検査に使うブラウザーを取得する。

```sh
(cd examples/web/engine && cargo fmt --check && cargo test --release --locked --features agent && cargo clippy --locked --all-targets --features agent -- -D warnings)
cd examples/web/tests
npm ci
npx playwright install --with-deps chromium firefox webkit
npm test
```

エンジンの検査では、文字の欠けや紙面からのはみ出しを調べる。ブラウザーの検査では、画面と PDF の画像の比較、設定の反映と保存、エラーの表示、印刷用の PDF、狭い画面での表示を調べる。印刷の画面そのものは自動では確かめられない。

## 制約

- ページ番号を付けるときは、番号が入るだけの下の余白が要る。
- 扱えるのは文章だけで、画像と表は入れられない。
- 書体にない文字は紙面に出ない。該当する文字は画面に表示する。
- 縦書きの PDF では、文字を選択やコピーしたときの順番が、表示するソフトによって変わる。

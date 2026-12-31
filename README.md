# Kumi

Kumi は、日本語の縦書きと横書きを iOS と Android で表示するための読み取り専用 SDK です。Rust で書かれた共通のエンジンが組版し、各 OS の表示部品が端末のフォントで描画します。ルビ、縦中横、禁則処理、割注、段組、表、注、EPUB 3 に対応します。

## 文書

| 目的 | 文書 |
|---|---|
| アプリに組み込む | [SDK の使い方](sdk/README.md) |
| 動く例を見る | [Kumi文庫](examples/aozora/README.md)、[Kumi Native Demo](examples/native/README.md)、[Kumi 組版デモ](examples/web/README.md) |
| AI エージェントで日本語の PDF を作る | [組版の MCP サーバー](examples/web/mcp/README.md) |
| 開発に参加する | [開発の手引き](docs/development.md) |
| 目指すものと対象範囲を知る | [目標と範囲](docs/project-goal.md) |
| 設計の理由を知る | [設計判断](docs/design-decisions.md) |
| C ABI を使う、変更する | [C ABI](docs/native-ffi-builds.md) |
| 性能を測る | [性能の計測](docs/performance-benchmark.md) |
| 配布物を作る | [SDK とデモの配布](docs/sdk-release.md) |

## フォルダーの構成

| 場所 | 内容 |
|---|---|
| `crates/kumi-core` | 文書の取り込み、改行、ルビ、縦書き、改ページなどの組版エンジン |
| `crates/kumi-ffi` | エンジンを iOS と Android から呼ぶための C ABI |
| `sdk/apple`、`sdk/android` | アプリに組み込む表示部品 |
| `sdk/tests` | SDK を外部のアプリとして使う検査 |
| `examples/aozora` | 青空文庫の作品を読むアプリ「Kumi文庫」 |
| `examples/native` | 描画と組版を確かめるアプリ「Kumi Native Demo」 |
| `examples/web` | 文章を紙面に組み、PDF の保存と印刷をするブラウザーのデモ「Kumi 組版デモ」と、AI エージェント向けの MCP サーバー |
| `scripts` | ビルド、検査、計測のスクリプト |

## はじめに試すこと

Linux と Rust があれば、エンジンのテストを実行できます。

```sh
cargo test --workspace --locked
```

iOS のビルドと検査は GitHub Actions で行います。詳しくは[開発の手引き](docs/development.md)を参照してください。

## ライセンス

Kumi のソースコードは [MIT ライセンス](LICENSE)で公開しています。SDK に含まれる外部ライブラリの条件は、配布物の `NOTICE.txt` に記載します。ブラウザーのデモと MCP サーバーに含まれる外部ライブラリと書体の条件は、`NOTICE.txt` と `OFL.txt` に記載します。青空文庫などから取得する作品や端末のフォントには、それぞれの利用条件が適用されます。

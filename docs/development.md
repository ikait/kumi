# 開発の手引き

Kumi の開発は、手元の Linux と GitHub Actions を組み合わせて進める。エンジンと Android の開発は Linux で行う。iOS のビルドと検査には macOS と Xcode が必要なため、GitHub が用意する macOS ランナーで実行する。

## 変更の流れ

1. [Issue](https://github.com/ikait/kumi/issues) を探し、同じ目的のものがなければ作る。目的、再現する条件、完了の条件を書く。
2. ブランチを作り、実装、テスト、文書を変更する。
3. [手元の検査](#検査)を通し、PR を作る。
4. CI の結果とレビューの指摘を確認し、必要な修正をする。修正を push したら、新しいコミットでも CI とレビューを確認する。
5. CI が通り、対応の必要な指摘が残っていなければマージする。
6. 確認できなかったことがあれば Issue に残す。例えば、実機での操作や読み上げは CI では確かめられない。

## 開発環境

### エンジン

Linux に次のものを用意する。

- [rustup](https://rustup.rs/) で入れた Rust の安定版と、`rustfmt`、`clippy`
- C と C++ のコンパイラ（C ヘッダーの検査に使う）
- Python 3

```sh
rustup component add rustfmt clippy
cargo test --workspace --locked
```

### Android

Android の部品やサンプルアプリを Linux でビルドする場合に用意する。

- JDK 17
- Gradle 8.14.3
- Android SDK Platform 35、Platform-Tools、CMake 3.22.1、NDK 27.0.12077973

Android のコマンドラインツールを入れた後、次のように準備する。`JAVA_HOME`、`ANDROID_HOME`、`GRADLE_BIN` は実際の場所に合わせる。

```sh
export JAVA_HOME=/usr/lib/jvm/java-17-openjdk-amd64
export ANDROID_HOME="$HOME/Android/Sdk"
export ANDROID_NDK_HOME="$ANDROID_HOME/ndk/27.0.12077973"
export GRADLE_BIN="$HOME/gradle-8.14.3/bin/gradle"
export PATH="$JAVA_HOME/bin:$ANDROID_HOME/platform-tools:$PATH"

"$ANDROID_HOME/cmdline-tools/latest/bin/sdkmanager" \
  'platform-tools' 'platforms;android-35' 'cmake;3.22.1' 'ndk;27.0.12077973'
rustup target add \
  aarch64-linux-android armv7-linux-androideabi i686-linux-android x86_64-linux-android
scripts/build-sdk.sh android
```

表示の検査にはエミュレーターも使う。Linux で動かすには KVM が必要になる。手元で用意できない場合は、CI の `sdk-android` に任せる。

`can't find crate for core` というエラーが出るときは、rustup 以外の方法で入れた Rust が先に使われている可能性がある。次のように rustup の Rust を優先する。

```sh
export PATH="$(dirname "$(rustup which cargo)"):$PATH"
rustup target list --installed
```

### ブラウザーのデモ

[Kumi 組版デモ](../examples/web/README.md)のビルドには、WebAssembly 向けの Rust を使う。検査には Node.js 22 以降と Poppler（`pdftoppm`、`pdfinfo`）も必要になる。

```sh
rustup target add wasm32-unknown-unknown
scripts/build-web-demo.sh --single
```

### iOS

手元での準備は要らない。変更を push して PR を作ると、CI がビルドと検査を行う。

## 検査

### 手元の Linux で行う検査

PR を作る前に、少なくとも次の検査を通す。CI の `core` も同じ内容を実行する。

```sh
git diff --check
cargo fmt --check
cargo test --workspace --locked
cargo clippy --workspace --all-targets --locked -- -D warnings
cargo run --release --locked -p kumi-core --example cache_soak
scripts/check-ffi-header.sh
scripts/check-native-samples.sh
```

変更した場所に応じて、次の検査も行う。

| 変更した場所 | 検査 | 必要なもの |
|---|---|---|
| 組版と描画記録の性能 | `scripts/check-visibility-budget.sh`、`scripts/check-native-aggregate-budget.sh`、`scripts/check-native-action-budget.sh` | Rust |
| Android の文字コード変換 | `scripts/check-native-utf8.sh` | C++ のコンパイラ |
| Kumi文庫の目録 | `python3 -m unittest discover -s examples/aozora/tests` | Python 3 |
| Android の SDK | `ANDROID_SERIAL=emulator-5554 scripts/check-sdk-android.sh` | Android の開発環境とエミュレーター |
| Android のデモの描画 | `scripts/check-android-native-goldens.sh` | API 36 のエミュレーター |
| 組版見本 | `ANDROID_SERIAL=emulator-5554 scripts/check-android-gallery.sh` | エミュレーター |
| Kumi文庫の Android アプリ | `"$GRADLE_BIN" -p examples/aozora/android connectedDebugAndroidTest` | エミュレーター |
| ブラウザーのデモ | [ビルドと検査の手順](../examples/web/README.md#検査) | Rust、Node.js、Poppler |
| 組版の MCP サーバー | [ビルドと検査の手順](../examples/web/mcp/README.md#ビルドと検査) | Rust、Node.js、Poppler |

`emulator-5554` は、`adb devices` に表示された名前に置き換える。

### CI が行う検査

PR の作成と更新、`master` への push で [Kumi ワークフロー](../.github/workflows/reader.yml)が動く。

| ジョブ | 環境 | 内容 |
|---|---|---|
| `core` | Linux | Rust の書式、テスト、静的検査、C ヘッダー、キャッシュの反復試験、サンプルとスクリプトの整合 |
| `reading` | macOS | 短編を使った組版の検査と、保存済みの基準画像に含まれるルビと縦中横の検査 |
| `sdk-ios` | macOS | Swift Package のビルドと、独立したアプリからの利用（シミュレーター） |
| `demo-ios` | macOS | デモのビルド、本文の描画と基準画像の比較、組版見本の全画面の検査（シミュレーター） |
| `sdk-android` | Linux | AAR のビルドと、独立したアプリからの利用（エミュレーター） |
| `web` | Linux | ブラウザーのデモのビルドと、Chromium、Firefox、WebKit での検査。MCP サーバーのビルドと、クライアントからの利用。一つの HTML にまとめたデモと Claude Desktop 用のファイルを `web-demo` として14日間保存する |

配布に関わるファイルを変えた PR では、[Release ワークフロー](sdk-release.md#ワークフローの内容)も配布物を作って検査する。

リリースを公開すると、[Pages ワークフロー](sdk-release.md#ブラウザーのデモの公開)がブラウザーのデモを公開する。

SDK の検査では、縦書きと横書きの本文、ラベルの採寸、選択、章の移動、段組、注、EPUB を調べる。

次の確認は CI に含まれていない。

- Android のデモの描画と組版見本、Kumi文庫の Android アプリ。上の表のスクリプトを、エミュレーターで実行する。
- Kumi文庫の iOS アプリのビルドと操作
- ブラウザーのデモの、実際の印刷と macOS・iOS の Safari での操作
- 組版の MCP サーバーの、Claude Desktop への導入と AI による操作
- 両 OS の実機での操作、読み上げ、120 Hz での表示

関係する部分を変えたときは、確認できていないことを PR に書く。

### 組版の回帰検査

`cargo test --workspace --locked` は、[短編「始発の傘」](../examples/native/fixtures/novel.xhtml)を縦書きと横書き、4種類の画面、3種類の文字サイズで組版する。原文との一致、ルビ、縦中横、矩形の重なり、行のはみ出し、禁則を調べる。

[組版見本](../examples/native/README.md#組版見本)のテストは、見出し、割注、段組、表、脚注、リスト、画像について、紙面からのはみ出しと重なりを調べる。書式への対応を増やしたら、見本も加える。

`scripts/check-reading-layout.sh` は、CI の `reading` が使う。画像の検査に macOS の機能を使うので、Linux では実行できない。手元では、上の `cargo test` で組版だけを調べる。

<a id="ios-の画面"></a>

### iOS の画面を確かめる

手元に Mac がなくても、`demo-ios` が保存した画面を Linux で確かめられる。`gh` でダウンロードするか、GitHub の実行結果のページで `demo-ios-screens` を開く。保存期間は14日。

```sh
gh run download 実行の番号 -n demo-ios-screens -D .tmp/ios-screens
```

`native-goldens/ios/captures/` に本文の描画、`gallery/ios/screens/` に組版見本の画面がある。

表示を意図して変えたときは、次の方法で基準画像を更新する。

1. `captures/` の2枚の PNG を目で確かめる。
2. ファイル名の iOS の版に合わせて `examples/native/goldens/ios-版/` を作り、2枚を名前を変えずに置く。古い版のフォルダーは消す。
3. コミットして push し、`demo-ios` と `reading` が通ることを確認する。

CI の iOS と同じ版の基準画像がないときは、保存済みのうち最も新しい版と比べる。

画像の比較は、アプリの言語を日本語にした場合と英語にした場合の両方で行い、どちらも同じ基準画像と比べる。英語のときの画像は `captures/en-US/` にある。

## CI の安全

- 公開リポジトリでは、誰でも PR を通じて CI でコードを実行できる。このリポジトリにセルフホストランナーを登録しない。
- ワークフローの権限は `contents: read` に限り、秘密の情報を渡さない。例外は次の二つで、どちらも PR では動かない。
  - `release` ジョブは、タグを push したときに、リリースを作る権限と [Android の署名の鍵](sdk-release.md#android-の署名の鍵)を使う。
  - Pages ワークフローの `deploy` ジョブは、リリースを公開したときと手動で動かしたときに、GitHub Pages に公開する権限を使う。
- 外部のアクションは、タグではなくコミットを指定して使う。

## コミットしないもの

ビルドの生成物は `dist/` と `target/`、検査の記録と画面写真は `.tmp/` に保存される。どちらも Git の管理対象外にする。画像のうちコミットするのは、アプリの素材と、テストで照合する `examples/native/goldens/` の基準画像だけとする。

端末の識別子、開発チームの ID、個人のフォルダー名は、ファイル、Issue、PR に書かない。

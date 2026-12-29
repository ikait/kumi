# SDK の配布

Pine の SDK は、iOS 向けの Swift Package と Android 向けの Maven リポジトリを ZIP にまとめ、[GitHub Releases](https://github.com/ikait/pine/releases) で配布する。

## 版の付け方

- 版は `sdk/VERSION`、`crates/pine-core/Cargo.toml`、`crates/pine-ffi/Cargo.toml` の三つでそろえる。Git のタグは、版の前に `v` を付ける。
- 公開した版の内容は変更しない。修正するときは新しい版を作る。
- 1.0 より前は、同じマイナー版の間、利用するアプリのソースコードが変更なしでビルドできるようにする。互換性のない変更ではマイナー版を上げ、変更前と変更後の呼び出し方を説明する。
- 互換性の対象は [SDK の使い方](../sdk/README.md)に記載した部品とする。`PineDeveloper` SPI、サンプルアプリの型、Rust の型は対象にしない。
- C ABI の版は SDK の版とは別に管理する。ヘッダーとライブラリは、同じビルドで作られたものを組み合わせる。

## 配布物の作り方

配布物の作成には、macOS、Xcode、[Android の開発環境](development.md#android)が必要になる。iOS のライブラリを Linux で作ることはできないため、GitHub の macOS ランナーで実行する。このリポジトリには、配布物を作るワークフローはまだない。

1. CI がすべて通った `master` のコミットを選ぶ。
2. macOS ランナーで `scripts/package-sdk.sh` を実行する。`dist/sdk/release-<版>` に Swift Package の ZIP、Maven リポジトリの ZIP、`SHA256SUMS` ができる。
3. 二つの ZIP を空のフォルダーに展開する。`PINE_SDK_DIR` にそのフォルダーの絶対パスを指定し、`scripts/check-sdk-ios.sh` と `scripts/check-sdk-android.sh` を実行する。SDK を作り直さず、展開した配布物を使ってアプリをビルドし、表示を検査する。
4. 選んだコミットにタグを付けてリリースを作り、二つの ZIP と `SHA256SUMS` を添付する。
5. 添付したファイルをダウンロードし、`sha256sum -c SHA256SUMS` で内容が一致することを確かめる。

ZIP には Pine の MIT ライセンスと、組み込んだ Rust ライブラリの著作権表示（`NOTICE.txt`）が入る。ビルドスクリプトは、ビルドに使ったフォルダーの名前がライブラリに残らないように置き換える。

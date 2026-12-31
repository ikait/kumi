# Kumi Native Demo

Kumi の組版と描画を確かめるアプリ。縦書きと横書き、書式、長い文章、組版の見本、描画の負荷を、iOS と Android で比べられる。作品を選んで読むアプリは [Kumi文庫](../aozora/README.md)にある。

<a id="配布物を端末に入れる"></a>

## 配布物を端末に入れる

ビルドしなくても、[GitHub Releases](https://github.com/ikait/kumi/releases) にある配布物で試せる。

**Android**：`Kumi-<版>-Demo-Android.apk` を端末で開くか、`adb install` で入れる。Android 7.0 以上に対応する。自分でビルドしたデモが入っている場合は、署名が異なるため、先に消す。

**iOS**：`Kumi-<版>-Demo-iOS-unsigned.ipa` には署名がない。自分の証明書とプロビジョニングプロファイルで署名してから、iOS 15 以上の端末に入れる。アプリの識別子 `dev.kumi.sample.ios` は、自分の開発チームで使えるものに変える。

## Android で動かす

[Android の開発環境](../../docs/development.md#android)を用意し、リポジトリの最上位で実行する。`emulator-5554` は、`adb devices` に表示された名前に置き換える。

```sh
scripts/build-android-ffi.sh
"$GRADLE_BIN" -p examples/native/android \
  :app:assembleStandardDebug \
  -PkumiFfiLibDir="$PWD/dist/android/jniLibs"
adb -s emulator-5554 install -r \
  examples/native/android/app/build/outputs/apk/standard/debug/app-standard-debug.apk
adb -s emulator-5554 shell am start -n dev.kumi.sample/.KumiNativeDemoActivity
```

縦書きで開くには、最後の行に `--ez dev.kumi.sample.VERTICAL_DEMO true` を加える。

Rust のコードを変えたら、`scripts/build-android-ffi.sh` から実行し直す。

iOS のデモは `examples/native/ios/KumiNativeDemo.xcodeproj` にある。ビルドには macOS と Xcode が要る。CI の `demo-ios` がビルドし、描画と組版見本を調べる。画面を見る方法と基準画像の更新は[開発の手引き](../../docs/development.md#ios-の画面)に示す。

## 操作

### 読む

- 「スクロール」は、横書きでは下、縦書きでは左へ進む。
- 「単ページ」と「見開き」は、縦書きでは左から右、横書きでは右から左へスワイプすると次へ進む。少し動かしてゆっくり離すと元のページに戻る。
- 縦書きは右側、横書きは左側をタップすると次へ進む。「設定」の「表示と再生」で、組み方向ごとに変えられる。
- 本文の中央か下の数字をタップすると、移動用のスライダーが開く。
- 本文を長押しして動かすと、行を選べる。「コピー」にはルビの読みを含めない。
- 「再生」は自動で進み、末尾で止まる。もう一度押すと先頭に戻る。

文字の大きさ、行送り、組み方向、表示方法を変えても、画面の先頭にあった文字を含む位置に戻る。文章の量を変えると先頭に戻る。

### 書式を変える

「設定」でプリセットを選び、必要な項目を調整して「適用」を押す。適用した設定は端末に保存される。「キャンセル」と画面を閉じる操作では保存しない。

| プリセット | 書体と組み方向 | 文字の大きさと行送り | 組版 |
|---|---|---|---|
| 小説 | 明朝体、縦書き | 18、1.75倍 | 両端揃え、約物を詰める |
| 文庫本 | 明朝体、縦書き | 15、1.5倍 | 両端揃え、約物を詰める、句読点のぶら下げ |
| Web記事 | ゴシック体、横書き | 17、1.75倍 | 行頭揃え、和欧間に1/8字の空き |
| カスタム | 最後に適用した独自の設定 | 同左 | 同左 |

次の項目を調整できる。

- 書体、太さ、文字の大きさ（12〜32）、字間、行送り
- 文字揃え、段落の間隔、字下げ
- 禁則、句読点のぶら下げ、約物の詰め、和欧間の空き
- ルビの大きさと間隔

端末にない書体や太さは、ほかのもので代用する。ルビが収まらないときは行送りを広げる。

「前回の設定に戻す」は最後に適用した設定を呼び出し、「初期値に戻す」は最初の値に戻す。どちらも「適用」を押すまで保存しない。

[選択肢とプリセットの定義](fixtures/reader-settings.json)は、両 OS と Kumi文庫で共有する。

### 文章を選ぶ

[短編「始発の傘」](fixtures/novel.xhtml)のほかに、[1,000字の章](fixtures/chapter.xhtml)を繰り返した1万、10万、100万字の文章を選べる。

iOS では夏目漱石『坊っちゃん』の第一章も選べ、これが初期値になる。[収録した本文](fixtures/botchan.xhtml)は、[青空文庫の図書カード](https://www.aozora.gr.jp/cards/000148/card752.html)にある [XHTML 版](https://www.aozora.gr.jp/cards/000148/files/752_14964.html)から第一章の本文とルビを取り出し、Kumi 用の XHTML に変換したもの。底本は筑摩書房『ちくま日本文学全集　夏目漱石』、入力は真先芳秋、校正は柳沢成雄による。

### 負荷を見る

「計測」を開くと、更新の頻度、描画時間、メモリーを表示する。iOS では Core Graphics と Metal の描画も比べられる。[値の意味](../../docs/performance-benchmark.md#アプリの中の計測表示)を理解してから使う。

<a id="組版見本"></a>

## 組版見本

「設定」の「組版見本を見る」で、見出し、約物と行の調整、かなの詰め、割注、段組、表、脚注、リスト、画像の見本を開く。それぞれ縦書きと横書きに切り替えられる。見本は SDK の `KumiTextView` で表示するので、アプリに組み込んだときと同じ結果になる。

見本は [`fixtures/gallery`](fixtures/gallery) にある。追加するときは次の二つを行う。アプリのコードは変えなくてよい。

1. `名前.xhtml` を置く。組み方向は画面で選ぶので、ファイルには書かない。画像は同じフォルダーに置き、`img` の `src` にファイル名、`width` と `height` に縦横比の合う寸法を書く。
2. `gallery.json` に `id`（拡張子を除いた名前）、`title`、`expect`（表示されるはずの文字列）を加える。画像では `expect` に `alt` の内容を書く。

追加した後は、はみ出しと重なりを調べる。

```sh
cargo test --locked -p kumi-core --test gallery_tests
```

エミュレーターでは、全見本を縦横で表示し、画面を `.tmp/gallery/` に保存できる。

```sh
ANDROID_SERIAL=emulator-5554 scripts/check-android-gallery.sh
```

iOS では CI の `demo-ios` が同じ検査を行う。

## サンプルとして読む

独自の表示部品を作る場合に、[C ABI](../../docs/native-ffi-builds.md) の使い方を確かめられる。通常のアプリには [SDK](../../sdk/README.md) を使う。

| 役割 | iOS | Android |
|---|---|---|
| C ABI の呼び出しと結果の保持 | `ios/KumiNativeRendererSample.swift` | `KumiNativeRendererSample.kt`、`kumi_native_bridge_sample.cpp` |
| 本文の描画 | `KumiNativeTextView` | `KumiNativeTextView` |
| スクロール | `KumiNativeScrollView` | `KumiNativeScrollView` |
| 画像 | `KumiNativeImageProvider` | `KumiNativeTextView.ImageProvider` |
| 画面の起動 | `KumiNativeDemoViewController` | `KumiNativeDemoActivity` |
| 描画の記録を調べるテスト | `KumiNativeRecordingDrawSink` | `RecordingDrawSink` |

### 描画の流れ

1. `kumi_layout_native_with_shaper` で一度だけ組版する。
2. スクロールしたら `kumi_visible_chunks_write_records` で見える範囲を調べる。
3. 結果の `chunk_index` を使い、描く記録の範囲を取り出す。
4. 本文、ルビ、縦中横、画像を描く。
5. 表示を終えるか、組み直したら、古い結果を `kumi_native_layout_free` で解放する。

描画とスクロールの処理では、組版、文字コードの変換、読み上げ用の情報の作成を行わない。

### リンクと注

各表示部品の `onAction` で、リンク先または注の識別子を受け取る。処理した場合は `true` を返す。サンプルは URL や注の画面を開かない。

本文が差し替わった後に、古いリンクを操作しても呼び出さない。VoiceOver と TalkBack の操作でも、同じ処理を呼ぶ。

### iOS で注意すること

- スクロール用の表示部品は、見える範囲の大きさを本文の表示部品へ別に渡す。本文の表示部品は文書全体の高さを持つので、その寸法を見える範囲として使えない。
- 画面を持つクラスは、`Info.plist` ではなくコードで指定する。
- 最低の OS は iOS 15。

### Android で注意すること

- 幅と高さが決まるまで組版しない。
- `Paint` では端末の密度を掛けて計測し、エンジンに渡すときに密度で割る。Canvas は描くときに一度だけ拡大する。
- `Paint` の公開 API からは字形の番号を取得できない。サンプルでは仮の番号を渡し、送りと文字との対応を使う。
- JNI では、見える範囲を書くバッファーとメソッドの ID を使い回す。

## Android の自動検査

通常のテストは、起動したエミュレーターで実行する。

```sh
ANDROID_SERIAL=emulator-5554 "$GRADLE_BIN" \
  -p examples/native/android \
  :app:connectedStandardDebugAndroidTest \
  -PkumiFfiLibDir="$PWD/dist/android/jniLibs"
```

次の検査では、390 × 844 で本文だけを描き、保存した基準画像と比べる。API 36 のエミュレーターを使う。

```sh
ANDROID_SERIAL=emulator-5554 scripts/check-android-native-goldens.sh
```

表示を意図して変えた場合は、次の方法で基準画像を更新し、変わった画像を目で確かめてからコミットする。

```sh
UPDATE_NATIVE_GOLDENS=1 ANDROID_SERIAL=emulator-5554 \
  scripts/check-android-native-goldens.sh
```

通常の `standard` ビルドと、計測用の `profile` ビルドがある。`profile` の使い方は[性能の計測](../../docs/performance-benchmark.md#android-の詳しい計測)に示す。

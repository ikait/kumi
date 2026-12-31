# 性能の計測

性能の低下に気付くための計測方法と、結果の読み方をまとめる。Rust の計測は手元の Linux で実行できる。Android の計測には、エミュレーターか実機も使う。

計測には三つの段階がある。調べられる範囲が違うので、一つの結果で別の段階の性能を判断しない。

| 段階 | 分かること | 分からないこと |
|---|---|---|
| Rust の計測 | 組版、見える範囲の検索、描画用の記録を作る時間 | 端末での文字の計測と描画 |
| シミュレーターとエミュレーター | 計測の仕組みと操作が正しく動くこと | 実機での速さ、120 Hz の表示 |
| 実機 | 対象の端末での描画の間隔、処理時間、メモリー | ほかの端末での速さ |

120 Hz の表示と、読み上げを有効にした状態の性能は、実機でまだ確認していない。

## Rust の計測

### 上限の検査

```sh
scripts/check-visibility-budget.sh
scripts/check-native-aggregate-budget.sh
scripts/check-native-action-budget.sh
```

| 値 | 上限の初期値 | 内容 |
|---|---:|---|
| `visible_lookup_p95_ms` | 0.25 ms | 見えるチャンクの検索 |
| `native_aggregate_p95_ms` | 16.0 ms | 長い文章の組版と、描画用の記録の作成 |
| `visible_payload_walk_p95_ms` | 0.25 ms | 見える範囲の記録の読み取り |
| `native_action_p95_ms` | 記録済みの基準値 | リンクの多い文章の組版 |

`p95` は、計測値の95%が収まる時間を示す。時間はコンピューターの性能によって変わる。遅い環境では、次のように上限を変えて実行する。

```sh
MAX_VISIBLE_LOOKUP_P95_MS=0.5 scripts/check-visibility-budget.sh
MAX_NATIVE_AGGREGATE_P95_MS=20.0 MAX_VISIBLE_PAYLOAD_WALK_P95_MS=0.5 \
  scripts/check-native-aggregate-budget.sh
```

変更の影響を調べるときは、同じコンピューターで変更前と変更後を測って比べる。

### 条件を変えた計測

```sh
scripts/bench-layout.sh
scripts/bench-visibility.sh
scripts/bench-native-aggregate.sh
scripts/bench-native-actions.sh
```

最初の二つは、環境変数で文章の量や回数を変えられる。

```sh
ITERATIONS=3 PARAGRAPHS=4 REPEAT_PER_PARAGRAPH=2 scripts/bench-layout.sh
```

文字の幅には固定値を使う。端末のフォントを使った計測の時間は含まない。

### リンクの多い文章の基準値

`scripts/check-native-action-budget.sh` は、何行にも折り返す長いリンクと注の参照を含む XHTML を組む。1回目を除く50回について、時間、メモリーを確保した回数、確保した量を調べる。リンクが何行に折り返しても、リンク先の文字列を一度しか保存しないことも確認する。

基準値は [`docs/performance-baselines/native-action.env`](performance-baselines/native-action.env) にある。処理を意図して変えたときは、変更をコミットした後に次の手順で更新する。

```sh
mkdir -p .tmp
scripts/capture-native-action-baseline.sh > .tmp/native-action.env
install -m 0644 .tmp/native-action.env docs/performance-baselines/native-action.env
```

5回計測し、時間とメモリーについて最大値の1.5倍を上限にする。アクションの数と文字列の長さは、完全に一致する値として保存する。

### メモリーとキャッシュ

```sh
cargo run --release --locked -p kumi-core --example cache_soak -- 100000
```

縦書きと横書き、150通りの幅で文書を組み直し、古い結果が捨てられることを調べる。キャッシュが16件を超えるか、常駐メモリーが途中から32 MiB を超えて増えると失敗する。回数を省略すると1万回になり、CI ではこの回数で実行する。

```sh
cargo run --release --locked -p kumi-core --example book_memory -- \
  examples/native/fixtures/botchan.xhtml 110
```

同じ文章を章として並べ、本のページ番号を管理するために残るメモリーを調べる。約31 KB の章を343 × 600の紙面に組むと、次のようになる。

| 組み方向 | 章数 | ページ数 | 組版の結果をすべて残す（`PaginatedBook`） | 原文の範囲だけを残す（`BookIndex`） |
|---|---:|---:|---:|---:|
| 横書き | 1 | 15 | 307,706 B | 280 B |
| 横書き | 12 | 180 | 3,691,192 B | 2,080 B |
| 横書き | 110 | 1,650 | 33,835,180 B | 18,320 B |
| 縦書き | 110 | 1,760 | 30,204,960 B | 19,200 B |

値は64ビット環境の Rust のヒープだけで、文書の文字列、端末のフォント、画面に表示中の章は含まない。SDK の `KumiBook` は、原文の範囲だけを残す方式を使う。

## アプリの中の計測表示

<a id="demo-meter"></a>

### Kumi Native Demo の「計測」

画面下部の「計測」は、約0.5秒ごとに値を更新する。操作しながら変化を見るためのもので、画面に実際に表示されたフレーム数を保証しない。

| 表示 | iOS | Android |
|---|---|---|
| FPS | CADisplayLink が呼ばれた頻度 | Choreographer が呼ばれた頻度 |
| 描画 | 本文ビューの描画にかかった平均時間 | ウィンドウの描画時間の平均（API 23 では取得できない） |
| メモリ | `phys_footprint` | PSS |
| 遅延推定 | 予定時刻からの遅れで求めた、余分にかかった更新の数 | 画面の更新間隔から求めた、余分にかかった更新の数 |

描画がない間と、取得できない値は「—」と表示する。画面の更新間隔が変わる端末では、遅延推定に誤差が出る。

100万字の設定でも、一度に組むのは1,000字の章だけで、その結果を繰り返し使う。文書全体を一度に組む性能は、この表示では分からない。

<a id="ios-metal"></a>

### Kumi Native Demo の描画方式の比較（iOS）

「計測」で、Core Graphics と Metal の描画を比べられる。「自動比較」は、二つの方式で同じ経路を同じ速さで進める。速さは毎秒1、5、15画面から選ぶ。

- 各方式で保存済みの画像を捨て、最初の位置で20回描いてから、2秒間の結果を集計する。
- 位置は経過時間から決めるので、描画が遅くても移動の速さは変わらない。短い文章では端で折り返す。
- 「描画」と「間隔」は95パーセンタイルを示す。Metal の描画時間は GPU に命令を送るまでで、GPU での処理は含まない。
- 起動、組版、最初のシェーダーの準備は含まない。

比較の記録には、先読みの状況も含まれる。

| 項目 | 意味 |
|---|---|
| `hits` | 先読みした行や列を表示した回数 |
| `onDemand` | 先読みが間に合わず、描画中に作った回数 |
| `scheduleMaxMS` | 描画中に先読みを予約する処理の最大時間 |
| `backgroundMS`、`backgroundMaxMS` | 別のスレッドで画像を作った時間の合計と最大値 |
| `drawMaxMS` | 描画時間の最大値 |

先読みは描画と並行して進むため、`backgroundMS` と描画時間を足しても、全体の時間にはならない。

<a id="ios-library-metal"></a>

### Kumi文庫の描画方式の比較（iOS）

[開発者メニュー](../examples/aozora/README.md#ios-の開発者メニュー)の「自動比較を開始」で、開いている作品の現在位置から比較する。速さと集計の方法は Kumi Native Demo と同じ。

処理時間には、新しいページの準備、区間の組版、最初の描画も含む。組み終えた章だけを描く Kumi Native Demo の値とは比べられない。

先に測った方式の後処理が、次の方式の結果に重なることがある。作品、位置、書式、速さをそろえ、順番を入れ替えて複数回測る。

## Android の詳しい計測

### 計測の方法

計測用の `profile` ビルドで決まった操作を行い、結果を JSON に保存する。通常の `standard` ビルドには、計測の処理を含めない。

エミュレーターで短い計測を行い、仕組みが正しく動くことを確かめる。

```sh
ANDROID_SERIAL=emulator-5554 scripts/check-android-native-profile.sh
```

長い計測は次のように実行する。`scroll` はスクロール、`accessibility` は読み上げ用の情報の取得を調べる。

```sh
ANDROID_SERIAL=emulator-5554 \
  scripts/run-android-native-profile.sh --profile scroll --serial emulator-5554
ANDROID_SERIAL=emulator-5554 \
  scripts/run-android-native-profile.sh --profile accessibility --serial emulator-5554
```

実機では、`adb devices` に表示された名前を指定する。省電力を無効にし、画面の更新間隔を固定する。Git に未コミットの変更がない状態で実行する。

保存した結果は、次のスクリプトで検査できる。

```sh
python3 scripts/validate-native-profile.py RESULT.json \
  --profile scroll \
  --fixture-sha-file examples/native/profile/schema/fixture.sha256 \
  --abi 12
```

形式は [`native-profile-v1.schema.json`](../examples/native/profile/schema/native-profile-v1.schema.json) で定める。

### 結果の読み方

- `display.observedEffectiveRefreshRateHz` は、アプリの処理が呼ばれた間隔から求めた値で、画面に表示された回数ではない。
- `baselineEligibility.eligibleFor120HzBaseline` は、120 Hz の基準として使える環境かどうかを示す。実機であること、省電力が無効であること、未コミットの変更がないこと、更新間隔が安定していること、115 Hz 以上を要求していることを確認する。エミュレーターでは必ず `false` になる。計測結果の良し悪しは示さない。
- 更新間隔が途中で変わった場合は、遅れの推定を行わない。
- `footprint` は計測の前後のメモリーの差で、最大値ではない。
- 計測の処理にかかった時間は差し引かない。
- 配列は最大8,192件、計測時間は最大30秒とする。超えた場合は失敗にする。

120 Hz での表示を確認したと言えるのは、対応する実機で `scroll` と `accessibility` の両方を測り、どちらも `eligibleFor120HzBaseline` が `true` になった場合だけである。その場合も、記録された描画時間と更新間隔を確かめる。

### 計測の仕組みを変えるとき

次の検査も実行する。

```sh
python3 -m unittest \
  examples/native/profile/tests/test_validate_native_profile.py \
  examples/native/profile/tests/test_native_profile_collectors.py
scripts/test-native-profile-lock.sh
scripts/check-native-profile-boundaries.sh
```

Python のテストの一部は、Swift と Kotlin の出力を比べるため、両方のコンパイラを使う。ロックのテストは、root ではない利用者で実行する。

`scripts/check-native-profile-boundaries.sh` は、通常のビルドに計測の処理が入っていないことを調べる。描画、スクロール、組版に関わる15個のメソッドについて、命令列の SHA-256 をスクリプト内の値と比べる。これらのメソッドを変えたときは、`javap -c -p -s` で差分を調べ、計測の処理が増えていないことを確認してから値を更新する。

計測の実行中は、端末とアプリごとに排他ロックを取る。同じ端末で二つの計測が重なるのを防ぐためである。ロックを持つプロセスが途中で終了した場合は、計測も失敗にする。アプリを終了させるのは、計測のために起動した場合だけとする。

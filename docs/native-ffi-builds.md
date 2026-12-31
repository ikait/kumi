# C ABI

`crates/kumi-ffi` は、Rust の組版エンジンを iOS と Android から呼ぶための C ABI を提供する。アプリに組み込むときは、通常この ABI ではなく [SDK](../sdk/README.md) を使う。この文書は、SDK やサンプルの開発者と、独自の表示部品を作る人に向けて、ビルドの方法と呼び出しの約束を説明する。

宣言は [`kumi_ffi.h`](../crates/kumi-ffi/include/kumi_ffi.h) にある。現在の ABI の版は 12。

以下では、この ABI を呼び出すアプリ側のコードを「ホスト」と呼ぶ。

## ビルド

### Android

[Android の開発環境](development.md#android)を用意し、次を実行する。Linux でビルドできる。

```sh
scripts/build-android-ffi.sh
```

`dist/android/jniLibs/<ABI>/libkumi_ffi.so` とヘッダーができる。NDK の場所は `ANDROID_NDK_HOME` で指定する。指定がなければ `$ANDROID_HOME/ndk` にある最も新しい版を使う。対象の API レベルは `ANDROID_API_LEVEL` で変えられ、初期値は 24。

SONAME は `libkumi_ffi.so` に固定する。これを使う CMake のプロジェクトに、ビルドした環境の絶対パスが記録されるのを防ぐためである。

### iOS

iOS のライブラリは macOS でしか作れない。CI の `sdk-ios` が `scripts/build-sdk.sh ios` を通して `scripts/build-ios-ffi.sh` を実行する。

`dist/ios/` に、実機の arm64、シミュレーターの arm64 と x86_64 の静的ライブラリができる。シミュレーター用の二つは一つのファイルにまとめる。XCFramework には、同じ種類のシミュレーター向けのライブラリを二つ入れられないためである。`CREATE_XCFRAMEWORK=1` を付けると XCFramework も作る。

### ヘッダーの検査

```sh
scripts/check-ffi-header.sh
```

C と C++ の小さなソースから `kumi_ffi.h` を読み込み、構文を調べる。上の二つのビルドスクリプトも最初に実行する。

## 呼び出しの流れ

1. 起動時に `kumi_ffi_abi_version()` と、ヘッダーの `KUMI_FFI_ABI_VERSION` を比べる。違っていれば使わない。
2. 文字を計測する関数を `KumiHostShaper` に設定する。
3. `kumi_layout_native_with_shaper` で一度だけ組版する。
4. スクロールするたびに `kumi_visible_chunks_write_records` で見える範囲を調べる。
5. 見える範囲の記録だけを描く。
6. 使い終えたら `kumi_native_layout_free` を一度だけ呼ぶ。

座標と寸法は論理単位で表す。iOS では pt、Android では dp に当たる。Android のホストは、端末の密度を掛けた大きさで文字を計測し、結果を密度で割って返す。描くときに Canvas を一度だけ拡大する。

入力形式、組み方向、記録の種類、エラーは、ヘッダーの定数を使って書く。数値を直接書かない。

### 文字の計測

エンジンは `KumiHostShaper` を通して、文字列、書体、太さ、大きさを渡す。ホストは字形の番号、送り、文字との対応を返す。計測と描画には同じ書体を使う。違う書体を使うと、改行や選択の位置がずれる。

計測と描画の両方で、本文の言語に日本語を指定する。指定しないと、日本語を設定していない端末では、漢字やかなが中国語などの字形になる。iOS では `kCTLanguageAttributeName`、Android では `Paint` の `textLocale` を使う。

`KumiShapeRunRequest` の `proportional` が真なら、字ごとに `palt` または `vpal` が前後から除く長さを `trim_start` と `trim_end` に入れる。`advance` は除く前の値のままにする。値は、実際に使われた書体の表と、横書きの字形番号を `kumi_proportional_trims` に渡して求め、文字の大きさを掛ける。縦書きで横倒しに描く字には、横書きの値を使う。書体のファイル全体しか得られない場合は、`kumi_font_tables` で表を探す。情報を得られなければ0にする。

描画では `palt` と `vpal` を有効にしない。エンジンが、詰めた位置に枠を動かして返す。

改行はエンジンに任せ、ホストで段落を組み直さない。

### 組版の結果

`KumiNativeLayout` は、次の記録の配列をまとめて持つ。

- 本文、ルビ、縦中横などの独立した文字、画像、罫線と傍点
- 選択、タップ、読み上げに使う範囲
- 組版を分割した単位（チャンク）と、チャンクごとの記録の範囲

各記録は `section_id` と `chunk_id` を持つ。`chunk_id` は章の中だけで一意なので、必ず二つを組み合わせて使う。文字列は、レイアウトが持つ UTF-8 のバッファーと、記録の中の位置と長さで表す。描画には元の HTML や Markdown ではなく、この文字列を使う。

`KumiNativeLayout` には、文書の版と表示領域の寸法も入る。ホストは、保存した描画用のデータが今の入力に対応するかを確かめるために使う。

### 見える範囲の描画

`kumi_visible_chunks_write_records` は、ホストが用意したバッファーに見えるチャンクを書き込む。描画のたびにメモリーを確保しないで済む。バッファーが小さい場合は `KUMI_FFI_ERROR_BUFFER_TOO_SMALL` を返し、必要な件数を `records_len_out` に書く。

結果の `chunk_index` は、`KumiNativeLayout.chunk_payloads.records` の添字に使える。そこにある開始位置と件数から、対象の記録だけを取り出す。画面外の記録を含む配列全体を調べる必要はない。

先読みする順番は `kumi_schedule_chunks_write_records` で求める。現在のチャンク、前後の範囲、スクロールの向きを渡すと、優先する順に並べて返す。

`kumi_visible_chunks_from_records` と `kumi_schedule_chunks_from_records` は、結果を Rust 側で確保する簡易版である。

## メモリーの所有

- レイアウトが返すポインターは、文字列とアクションのバッファーも含めて Rust が所有する。対応する解放関数を呼ぶまで有効で、ホストは内容を変更したり、個別に解放したりしない。
- レイアウトは、対応する `kumi_*_free` で一度だけ解放する。`kumi_layout_native_with_shaper` の結果には `kumi_native_layout_free` を使う。
- 解放した後も使う値は、解放する前に複製する。
- エラーが返ったレイアウトの内容は使わない。

返される文字列は、すべて正しい UTF-8 である。ホストは位置と長さが範囲内にあることを確かめてから変換する。不正な値があれば、文字を置き換えて続けず、レイアウト全体を使わない。変換は組版した直後に一度だけ行い、描画、スクロール、タップ、読み上げでは変換済みの文字列を使う。

## 縦書きの字形

次の二つの関数で、縦書きの文字の向きと位置を求める。ホストが用意した、互いに重ならないバッファーを使う。戻り値は `KUMI_FFI_*` で、解放は要らない。

1. `kumi_vertical_segments` に UTF-16 の文字列を渡す。文字列の長さと同じ数の `KumiVerticalSegment` を用意しておく。先頭から `count` 件だけが有効で、終わりの位置はその文字を含まない。
2. 文字を計測する。
   - `KUMI_VERTICAL_ROTATED` は横書きの字形を時計回りに90度回す。横書きの送りを使う。
   - `KUMI_VERTICAL_UPRIGHT` は縦書き用の字形を使う。送りは文字の大きさと同じ1em。
   - `KUMI_VERTICAL_CORNER` は、句読点のように右上へ寄せる字形を示す。原点から見た墨の中心（下向きを正とする）と、墨の幅、高さも渡す。iOS では縦書き用の指定を外した CTLine、Android では縦書き用の Paint を使う。
   - 墨の範囲を使わない字形と、範囲を取得できない字形では 0 を渡す。
3. `kumi_vertical_positions` に計測結果、描く範囲の高さ、文字の大きさを渡す。返された値を、各文字の範囲の中心に足して描く。

縦中横は横書きのまま描く。空の入力は成功し、件数は 0 になる。不正な UTF-16 や計測値には `KUMI_FFI_ERROR_INVALID_ARGUMENT` を返す。

## リンクと注

リンクと注の参照を「アクション」と呼ぶ。エンジンは、アクションごとに 0 でない番号を付ける。折り返したリンクは複数の矩形になるが、番号と内容は同じになる。

| 値 | 意味 |
|---|---|
| `KUMI_ACTION_NONE`（0） | アクションなし。番号、種類、位置、長さはすべて 0 |
| `KUMI_ACTION_LINK`（1） | リンク。内容はリンク先 |
| `KUMI_ACTION_NOTE`（2） | 注の参照。内容は注の識別子 |

内容は、`action_ptr` が指す UTF-8 のバッファーの `action_offset` と `action_len` で表す。同じ番号の記録は、種類、章、原文の範囲、内容がすべて一致する。一致しないレイアウトは使わない。

リンクの中の画像は、描画の記録では画像、タップと読み上げの記録ではリンクになる。読み上げには、画像の代替テキスト、リンクの文字、リンク先の順で、最初に見つかった空でないものを使う。

エンジンもサンプルの表示部品も、リンクを開いたり注を表示したりしない。何をするかはアプリが決める。

### 読み上げの記録

`KumiAccessibilityRecord` の項目は、次の順に並ぶ。

```c
uint32_t chunk_id;
uint32_t section_id;
uint32_t range_index;
uint32_t rect_index;
uint32_t role;
uint32_t source_start;
uint32_t source_end;
float x;
float y;
float width;
float height;
size_t label_offset;
size_t label_len;
uint64_t action_id;
uint32_t action_kind;
size_t action_offset;
size_t action_len;
```

Swift、Kotlin、C++ に同じ構造体を書き写さず、ヘッダーを読み込んで使う。

本文とリンクの範囲は重ならない。縦中横は本文、画像は代替テキスト、注は本文中の記号として読み上げる。ホストは、見えるチャンクの `accessibility_offset` と `accessibility_len` が示す範囲だけを使う。

## 本のページ

全章の通しページ番号を管理する関数。時間のかかる組版と、本の更新を分けている。組版の途中でも、更新前のページ番号を参照できる。

1. 章ごとに `kumi_layout_pages_with_shaper` を呼ぶ。表示領域の寸法を1ページの大きさとし、`--kumi-page-extent` の指定は使わない。段組では、一つの紙面を1ページと数える。結果は各ページの原文の範囲と組み方向で、描画の記録は含まない。
2. 結果を `kumi_book_set_chapter` に渡す。今の章数と同じ添字を指定すると末尾に追加し、それより小さい添字なら置き換える。内容は複製されるので、成功しても失敗しても `kumi_page_layout_free` で結果を解放する。

`kumi_book_page`、`kumi_book_page_at`、`kumi_book_spread` は、ページ番号、原文の位置、見開きの左右を相互に変換する。番号はすべて 0 から始まる。該当するページがなければ `KUMI_FFI_ERROR_INVALID_ARGUMENT` を返し、出力先を変更しない。本文のない章はページを持たない。複数のページが同じ原文の範囲を持つときは、最初のページを返す。

本文の描画枠（`KumiTextRunRecord` の `x`、`y`、`width`、`height`）は、字形の幅のままの大きさになる。括弧や句読点の空きを詰めた箇所では、枠どうしが重なることや、行の端から空きの分だけ外に出ることがある。文字は枠の先頭から描き、枠で切り取らない。

章の n ページ目を描くには、同じ入力と寸法で `kumi_layout_native_with_shaper` を呼ぶ。このとき `--kumi-page-extent` に、横書きではページの高さ、縦書きでは幅を指定する。ページの先頭は、その値の n 倍の位置にある。縦書きでは右端から測る。

- **所有**：`kumi_book_new` が返すポインターは、`kumi_book_free` で一度だけ解放する。null を渡した場合は何もしない。
- **スレッド**：文字の計測関数は、組版の関数を呼んだスレッドだけで呼ばれ、戻った後は使われない。`user_data` を分ければ、複数の章を同時に組版できる。参照どうしは同時に実行できる。同じ本の `kumi_book_set_chapter` や `kumi_book_free` とは同時に実行しない。
- **失敗**：エラーのある組版結果は受け付けない。どのエラーでも本の内容は変わらない。Rust のパニックは `KUMI_FFI_ERROR_PANIC` として返る。計測関数から、C の境界を越えて例外を投げない。

## EPUB

暗号化されていない EPUB 3 を、ディスクに展開せずに読む。

1. `kumi_epub_open_path` でファイルを開く。メモリー上のデータには `kumi_epub_open_bytes` を使う。データは複製される。
2. `kumi_epub_package` で本の情報を JSON で受け取る。

   | 項目 | 内容 |
   |---|---|
   | `metadata` | `title`、`creators`、`language`、`publisher`、`identifier`、`modified` |
   | `spine` | 読む順の章。`path` と `linear` |
   | `page_progression` | `default`、`ltr`、`rtl` |
   | `toc` | 目次。`title`、`level`、`chapter`、`fragment` |
   | `cover` | 表紙の経路 |

   値がない項目は null になる。
3. `kumi_epub_chapter` で章を JSON で受け取る。`xhtml` は `KUMI_SOURCE_FORMAT_XHTML` として組版の関数に渡す。`images` は画像番号に対応する経路の配列で、読めない画像は null。`anchors` は識別子の位置を示す。位置は、元のファイルではなく `xhtml` の文字列を基準にする。
4. `kumi_epub_resource` で画像などのファイルを受け取る。
5. バッファーは `kumi_ffi_buffer_free`、本は `kumi_epub_free` で解放する。

経路は本の先頭からの UTF-8 の相対パスで、大文字と小文字を区別する。`xhtml` の中のリンク先は、同じ経路をパーセント符号化し、必要なら `#` と識別子を続けたものになる。

同じ本を複数のスレッドから同時に読める。本を解放する前に、すべての読み取りを終える。失敗したときは出力先を変更せず、次のいずれかを返す。

| 定数 | 意味 |
|---|---|
| `KUMI_FFI_ERROR_EPUB_IO` | ファイルを読めない |
| `KUMI_FFI_ERROR_EPUB_INVALID` | ZIP、XML、参照先が壊れている、または安全に扱えない |
| `KUMI_FFI_ERROR_EPUB_UNSUPPORTED` | EPUB 2、固定レイアウト、対応していない文字コード |
| `KUMI_FFI_ERROR_EPUB_ENCRYPTED` | 本または指定したファイルが暗号化されている |
| `KUMI_FFI_ERROR_EPUB_TOO_LARGE` | [上限](design-decisions.md#epub-の上限)を超えている |
| `KUMI_FFI_ERROR_EPUB_NOT_FOUND` | 章やファイルが本の中にない |

## SDK が使う内部の指定

SDK は、入力の先頭に `<kumi-source ... />` という要素を付けて設定を渡す。最初の `/>` までだけを XML として読み、残りは元の入力として扱う。返す位置も元の入力を基準にする。アプリからは使わず、[SDK の公開 API](../sdk/README.md) を使う。

| 属性 | 働き |
|---|---|
| 入力形式、書式 | テキスト、Markdown、XHTML の区別と、文書全体の書式を指定する |
| `probe="writing-mode"` | 組み方向だけを調べる。本文は組まない |
| `note="id"` | 指定した注だけを組む。章の書式、画像番号、原文の位置を引き継ぐ |
| `note-type="required"` | 注と明記された要素だけを受け付ける |
| `probe="noteref" at="offset"` | 指定した位置のリンクが注の参照かどうかを調べる |
| `probe="backlink" note="id"` | 指定した識別子が参照側を指すかどうかを調べる |

条件に合わない場合は、取り込みのエラーを返す。

## 版を上げる条件

公開している構造体の並びや関数を変えたら、`KUMI_FFI_ABI_VERSION` を上げる。両 OS のライブラリとホストのコードも、同じヘッダーから作り直す。ABI の版が異なるヘッダーとライブラリを組み合わせると、メモリーを壊すおそれがある。

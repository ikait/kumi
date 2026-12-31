# Kumi SDK の使い方

Kumi SDK は、アプリが渡した日本語の文章を、縦書きまたは横書きで表示する。短い文字列には `KumiLabel`、長い本文には `KumiTextView` を使う。どちらも読み取り専用で、文字の入力と編集には対応しない。

| 環境 | 対応する版 |
|---|---|
| iOS、iPadOS | 15 以上。UIKit と SwiftUI |
| Android | 7.0（API 24）以上。View と Jetpack Compose |

読み進める画面、書棚、ページをめくる操作は SDK に含まれない。実際の読書アプリの例は [Kumi文庫](../examples/aozora/README.md)にある。

## 目次

- [アプリに追加する](#アプリに追加する)
- [文章を表示する](#文章を表示する)
- [書式を変える](#書式を変える)
- [XHTML で書く](#xhtml-で書く)
- [章と読書位置](#章と読書位置)
- [ページ番号と見開き](#ページ番号と見開き)
- [EPUB を開く](#epub-を開く)
- [注を小さな画面で読む](#注を小さな画面で読む)
- [本文の選択とコピー](#本文の選択とコピー)
- [独自の読書画面を作る](#独自の読書画面を作る)
- [Rust から使う](#rust-から使う)

## アプリに追加する

### 配布物を使う

[GitHub Releases](https://github.com/ikait/kumi/releases) に配布物がある場合は、使う版の `Kumi-<版>-Swift.zip` または `Kumi-<版>-Maven.zip` と `SHA256SUMS` をダウンロードする。内容を確かめてから、アプリのプロジェクトの `vendor` フォルダーに展開する。配布物がない場合は、次の節の方法でソースから作る。

**iOS**：Xcode のパッケージの追加で「Add Local」を選び、`vendor/Kumi` を指定する。`Package.swift` では `.package(path: "vendor/Kumi")` を依存に加える。Git の URL を直接指定することはできない。

**Android**：`settings.gradle.kts` のリポジトリに追加する。`google()` と `mavenCentral()` も必要になる。

```kotlin
maven {
    url = uri("vendor/maven")
    content { includeGroup("dev.kumi") }
}
```

アプリの `build.gradle.kts` に依存を加える。`<版>` は、ダウンロードした版に置き換える。

```kotlin
dependencies {
    implementation("dev.kumi:kumi:<版>")
    // Compose を使う場合
    implementation("dev.kumi:kumi-compose:<版>")
}
```

### ソースから作る

**Android**：Linux に[開発環境](../docs/development.md#android)を用意し、リポジトリの最上位で実行する。

```sh
scripts/build-sdk.sh android
```

`dist/sdk/Kumi.aar` ができる。アプリの `libs` に置き、依存を加える。

```kotlin
// app/build.gradle.kts
dependencies {
    implementation(files("libs/Kumi.aar"))
}
```

arm64-v8a、armeabi-v7a、x86、x86_64 のライブラリを含む。

**iOS**：macOS と Xcode がある環境で `scripts/build-sdk.sh ios` を実行すると、`dist/sdk/Kumi` に Swift Package ができる。実機用の arm64 と、シミュレーター用の arm64、x86_64 のライブラリを含む。

## 文章を表示する

### iOS

```swift
import Kumi
import UIKit

let title = KumiLabel()
title.text = "第一章　始発の傘"
let height = try title.height(forWidth: 320)

let body = KumiTextView(frame: CGRect(x: 0, y: 0, width: 320, height: 520))
try body.setXhtml("""
<html><body style="writing-mode: vertical-rl">
<p>始発の汽笛が聞こえるころ、<ruby>澪<rt>みお</rt></ruby>は駅に着いた。</p>
</body></html>
""")
```

### Android

```kotlin
import dev.kumi.KumiTextView

val body = KumiTextView(context)
body.text = "第一章　始発の傘"
body.setXhtml("<html><body><p>駅の<ruby>灯<rt>あか</rt></ruby>り。</p></body></html>")
```

どちらの OS でも、表示する領域の幅と高さを決める。`KumiTextView` はスクロールの機能を持つ。縦書きは右端から始まる。

| 入力 | iOS | Android |
|---|---|---|
| プレーンテキスト | `text` | `text` |
| Markdown | `setSource(text, format: .markdown)` | `setMarkdown(text)` |
| XHTML | `setXhtml(source)` | `setXhtml(source)` |

リンクや注が操作されると、`renderer.onAction` が呼ばれる。リンクを開くかどうかはアプリが決め、処理した場合は `true` を返す。

Android では、`onAction` に渡される `NativeAction` と、画像を返す `KumiNativeTextView.ImageProvider` を `dev.kumi` から import する。

### ラベル

`KumiLabel` は文字列に合わせて大きさを求める。横書きでは幅から高さ、縦書きでは高さから幅を決める。

- 幅や高さが決まる前に採寸する場合は、`preferredMaxLayoutWidth` または `preferredMaxLayoutHeight` を指定する。
- 行数の上限は、iOS では `numberOfLines`、Android では `maxLines` で指定する。縦書きでは列数になる。0 は制限しない。
- 収まらない場合は末尾に「…」を付ける。`truncatesTail = false` で付けないようにできる。
- 表では、同じ行のセルのうち最も行数が多いものを数える。画像と区切り線は行数に含めない。
- 行数の上限がある場合は、ページの寸法と段組より優先する。段組でページの寸法を指定していなければ、行の長さと同じ寸法を使って採寸する。

UITableView では、セルを作るときに一度だけラベルを作り、再利用するときに文字列を替える。高さを固定する必要はない。[実装例](tests/ios/Table.swift)も参照。

### SwiftUI と Compose

SwiftUI では次の部品を使う。

```swift
KumiLabelView("始発の傘", style: style, lines: 2)
KumiReaderView(text, style: style)
```

iOS 15 では、ラベルの大きさを `frame` で指定する。iOS 16 以上では、横書きは与えられた幅、縦書きは高さから自動で大きさを決める。

Compose では `dev.kumi.compose` の部品を使う。

```kotlin
KumiLabelView(text, modifier, style, lines = 2)
KumiReaderView(text, modifier, style)
```

### 属性付き文字列

`setAttributedText` に、iOS では `NSAttributedString`、Android では `Spanned` を渡せる。リンクと傍点を表示に反映する。文字ごとのフォントと色は反映しない。

- リンクには、iOS では `.link`、Android では `URLSpan` を使う。
- 傍点には、iOS では `KumiAttributedText.emphasis`、Android では `KumiAttributedText.Emphasis` を使う。

`KumiAttributedText(value)` は元の属性をすべて保持し、`attributedString` または `spanned` で取り出せる。本文の位置は、変換後の XHTML を基準にする。

## 書式を変える

`KumiTextStyle` を作り、`style` に設定する。テキスト、Markdown、XHTML のどれにも使える。複数の項目を変えるときは、スタイルを作り終えてから一度に設定する。

```swift
var style = KumiTextStyle()
style.writingMode = .verticalRL
style.fontSize = 18
style.lineHeight = 1.75
style.alignment = .justify
style.paragraphIndent = 1
style.paragraphOpeningBracket = .halfWidth
style.lineOpeningBracket = .flush
style.punctuationSpacing = .compressAdjacent
style.lineBreak = .strict
style.ruby.fontScale = 0.45
style.ruby.gap = 0.04
body.style = style
body.text = "「始発には、まだ間に合うよ」"
```

```kotlin
import dev.kumi.KumiTextStyle

body.style = KumiTextStyle(
    writingMode = KumiTextStyle.Direction.VERTICAL_RL,
    fontSize = 18f, lineHeight = 1.75f,
    alignment = KumiTextStyle.Alignment.JUSTIFY,
    paragraphIndent = 1f,
    paragraphOpeningBracket = KumiTextStyle.Opening.HALF_WIDTH,
    lineOpeningBracket = KumiTextStyle.Opening.FLUSH,
    punctuationSpacing = KumiTextStyle.Punctuation.COMPRESS_ADJACENT,
    lineBreak = KumiTextStyle.LineBreak.STRICT,
    ruby = KumiTextStyle.Ruby(fontScale = 0.45f, gap = 0.04f),
)
body.text = "「始発には、まだ間に合うよ」"
```

### 指定できる値

指定しない項目には、文書の書式を使う。範囲外の数値は無視する。1em は本文の文字の大きさに当たる。書体の名前と代わりに使われる書体は、端末によって違う。

漢字やかなは、端末の言語設定に日本語がなくても日本語の字形で表示する。`fontFamily` で指定した書体に文字があれば、その書体を使う。中国語や韓国語の本文も日本語の字形になる。

| スタイルの項目 | CSS | 指定できる値 |
|---|---|---|
| `writingMode` | `writing-mode` | `horizontal-tb`（横書き）、`vertical-rl`（縦書き） |
| `fontFamily`、`fontWeight` | `font-family`、`font-weight` | 端末にあるフォントの名前。太さは100〜900、`normal`、`bold` |
| `fontSize` | `font-size` | 12〜32。iOS は pt、Android は dp |
| `colorRGBA` | `color` | `#RRGGBB`、`#RRGGBBAA` |
| `lineHeight` | `line-height` | 文字の大きさの1.5〜2.5倍。初期値は、大きさ16に対して24 |
| `alignment` | `text-align` | `start`（行頭）、`center`（中央）、`end`（行末）、`justify`（両端）。段落の最後の行は引き伸ばさない。`justify` では[段落全体を見て改行する](#両端揃えの行の調整) |
| `letterSpacing` | `letter-spacing` | 字間。−0.1〜1em |
| `mixedSpacing` | `--kumi-mixed-spacing` | 和文と半角英数字の間。0〜1em。CSS の `text-autospace: normal` は0.125em |
| `paragraphIndent` | `text-indent` | 字下げ。0〜8em。原文の全角空白に加える |
| `paragraphSpacing` | `--kumi-paragraph-spacing` | 段落と見出しの前に加える空き。0〜5em |
| `paragraphOpeningBracket`、`lineOpeningBracket` | `--kumi-first-bracket`、`--kumi-wrap-bracket` | 段落の先頭と、折り返した行の先頭にある開き括弧。`full-width` はフォントの幅のまま、`flush` は前の空きを詰める、`half-width` は字下げの代わりに半字分を空ける |
| `punctuationSpacing` | `--kumi-punctuation` | 初期値の `compress-adjacent` は、続いた括弧、句読点、中黒の間を合わせて半字分にし、行末の括弧と句読点の後ろの空きは、行に収まらないときだけ除く。`full-width` はすべて全角のままにする |
| `lineBreak` | `line-break` | 禁則。`loose` は小さい仮名と長音符を行頭に置ける、`normal` は通常、`strict` は一部の記号、単位、通貨にも適用する |
| `hangingPunctuation` | `hanging-punctuation` | `none`、`allow-end`。`allow-end` は、行の長さが3文字分以上のとき、必要に応じて「、。，．」を行末の外側に置く |
| `ruby.fontScale` | `--kumi-ruby-scale` | ルビの大きさ。文字の0.25〜0.75倍。長い読みは縮める |
| `ruby.gap` | `--kumi-ruby-gap` | 親文字とルビの間。0〜0.5em。必要なら章全体の行送りを広げる |
| `pageExtent` | `--kumi-page-extent` | 横書きではページの高さ、縦書きでは幅。1〜65,536。指定しなければ区切らない |
| `widows`、`orphans` | `widows`、`orphans` | 段落がページをまたぐときに、次のページと前のページに残す最小の行数。1〜8、初期値は2 |

`pageExtent` は、ページの大きさに合わせて本文を区切るときに使う。各ページの足りない部分を空白で埋める。ページをめくる操作は含まない。

両端揃えと字間の調整では、ルビの親文字、縦中横、結合文字、欧文の語の内側を広げない。

<a id="両端揃えの行の調整"></a>

### 両端揃えの行の調整

`alignment` が `justify` のときは、段落のすべての行を合わせて改行の位置を選ぶ。

- 読点と括弧の空きは四分の一字まで、中黒の前後は八分の一字まで詰めて、次の行の文字を収めることがある。句点の後ろは詰めない。
- 余った長さは、先に和文と英数字の間（空きを指定した場合。四分の一字まで）、次に文字の間へ配る。括弧や句読点は、付いている文字から離さない。
- 段落の最後の行が1字だけになることを、できるだけ避ける。

ほかの揃え方では、行ごとに入るだけの文字を入れる。

### 端末の文字サイズに合わせる

`followsSystemTextSize` を `true` にすると、iOS の Dynamic Type、Android のフォント倍率に合わせる。初期値は `false`。

```swift
style.followsSystemTextSize = true
```

```kotlin
body.style = KumiTextStyle(followsSystemTextSize = true)
```

- 本文の大きさから倍率を一つ決め、見出し、ルビ、行送り、字下げにも使う。大きさの範囲は倍率を掛ける前の値に適用するので、拡大した文字は32を超える。`pageExtent` は変えない。
- 表示中に端末の設定が変わると、読んでいた位置を保って組み直す。Android で Activity が作り直される場合は、[読書位置](#章と読書位置)を保存して復元する。
- 拡大した文字が表やページに収まらない場合は、収まるまで倍率を下げる。元の大きさより小さくはしない。
- 表示する前に `measureXhtml` で採寸する場合と、`KumiBook` を作る場合は、先に倍率を決める。iOS では `style.resolvingSystemTextSize(for: traitCollection)`、Android では `style.resolvingSystemTextSize(resources.displayMetrics)` を使い、同じスタイルを表示にも使う。このスタイルは、後から端末の設定が変わっても更新されない。
- 倍率だけが必要な場合は `KumiTextStyle.systemTextScale` を使う。

## XHTML で書く

XML として正しい形式で書く。閉じタグを省いた HTML は、先に直しておく。

```html
<html>
  <head><style>body { font-size: 18px; text-align: justify; line-height: 1.75 }</style></head>
  <body style="writing-mode: vertical-rl; text-spacing-trim: space-first">
    <p>「始発には、まだ間に合うよ」</p>
  </body>
</html>
```

### 使える要素

| 種類 | 要素 |
|---|---|
| 文章 | `p`、`h1`〜`h6`、`ul`、`ol`、`hr` |
| まとまり | `section`、`article`、`div`、`figure`、`figcaption` |
| 文中 | `ruby`、`rt`、`a`、強調、画像、注の参照 |
| 表 | `table`、`caption`、`tr`、`td`、`th`、`thead`、`tbody`、`tfoot` |

対応していないブロック要素の内容は、表示されないことがある。一つの要素の直下に、文字とブロック要素を混ぜない。画像はアプリが用意する。

### 日本語の組版

| 表したいもの | 書き方 |
|---|---|
| ルビ | `<ruby>山<rt>やま</rt>駅<rt>えき</rt></ruby>` |
| 縦中横 | `<span data-kumi-tcy="true">12</span>` |
| 文中の太さと色 | `<span data-kumi-style="font-weight:bold;color:#c00000">重要</span>` |
| 文中の大きさと書体 | `<span data-kumi-style="font-size:150%;font-family:sans-serif">重要</span>` |
| 割注 | `<span data-kumi-warichu="true">明治初期</span>` |
| 段組 | CSS で `body { column-count: 2; column-gap: 1em }` |

- ルビは、親文字と読みの組ごとに改行できる。長い親文字が行に収まらない場合は途中で分ける。`--kumi-ruby-overhang` で、読みが両側へはみ出す量を0〜1em に制限できる。初期値は0.5em で、隣の読みとの中間は越えない。
- `data-kumi-style` には `font-weight`、`color`、`font-size`、`font-family` だけを使える。色は `#rrggbb` か `#rrggbbaa` で書く。大きさは、外側の文字に対する割合を `150%` か `1.5em` のように書く。使えるのは 25〜400% で、入れ子にしたときも、段落の文字の 25〜400% に収める。大きな文字のある行は、前後の行との空きを保って広げる。横書きでは文字の下の線を、縦書きでは文字の中央をそろえる。入れ子にすると、内側の指定が優先される。`b` 要素や、`span` のクラスと `style` 属性による指定では変わらない。
- 割注は、短い文字列を半分の大きさにして二行に組む。収まらない場合は縮める。
- 段組は1〜8段、間隔は0〜8em。横書きは左から右、縦書きは上から下に並べる。最後のページの段の高さはそろえない。
- 英単語と数字の途中で改行しないようにするには `word-break: keep-all` を使う。一行に収まらない単語は分ける。`text-spacing` のような複合語は、ハイフンの後ろで改行できる。

### 使える CSS

段落と見出しに、要素、クラス、ID、子孫、カンマ区切りのセレクターを使える。`!important`、インラインの指定、ID、クラス、要素、書いた順番で優先を決める。親の文字の設定を引き継ぐ。

文書全体の書式は、次の順に上書きする。後のものが優先される。

1. 文書の `style` 要素
2. `html` と `body` のインラインの指定
3. SDK の `styleSheet` に渡した CSS
4. `KumiTextStyle` の個別の項目

`data-kumi-writing-mode`、`data-kumi-font-size`、`data-kumi-line-spacing` は、同じ要素のインラインの指定より優先する。

`margin-inline-start` は、段落と見出しの行の始まりを、文字の大きさを基準に0〜8em 下げる。横書きでは左、縦書きでは上の空きになる。

見出しでは次の指定も使える。指定がなければ本文と同じ書式になる。

- `font-size` には、本文に対する倍率（0.5〜3em）も使える。結果は12〜32に収める。
- `margin-block-start` と `margin-block-end` は、見出しの文字の大きさを基準に0〜8em。ページの先頭の空きは取り除く。
- `break-before: page` は、ページに区切って表示するときに、見出しの前で改ページする。

`font-feature-settings` は `"palt"` と `"vpal"` に対応し、ほかの機能は無視する。`palt` は横書き、`vpal` は縦書きのかなの間を、書体が持つ情報で詰める。両方を書いておくと、どちらの組み方向でも効く。見出しだけに指定することもできる。約物の空きは `text-spacing-trim` で決まり、この指定では変わらない。情報を持たない書体と、Android 11 以前の端末では詰めない。

`text-spacing-trim` は `normal`、`space-all`、`space-first`、`trim-start`、`trim-both` に対応する。`font-family` には候補をカンマで並べられる。

メディアクエリ、外部の CSS の自動取得、JavaScript には対応しない。外部の CSS はアプリが読み込み、内容を `styleSheet` に渡す。

### 表

横書きでは行を上から下、縦書きでは右から左に並べる。列の幅はすべて同じになる。読み上げと選択は、原文の順に進む。

- `colspan` は1,000、`rowspan` は65,534 まで。正しくない値は1として扱う。`rowspan="0"` は、`thead`、`tbody`、`tfoot` のうち、そのセルがある組の最後の行まで続く。
- `rowspan` でつながる行は、ページの途中で分けない。表を複数のページに分ける場合は、大きな `rowspan` を避ける。
- 行やセルがページに収まらない場合はエラーになる。`body` などに `--kumi-oversized-table: stack` を指定すると、セルを段落として並べる。
- 列が足りない行の残りは空ける。セルが始まらない列は取り除く。
- 表の中の表は8段まで組む。それより深い表は枠を作らず、文章として表示する。要素の深さが128段を超える XHTML はエラーになる。
- 一文字が入らないほど列が狭い表はエラーになる。端末の文字サイズに合わせて拡大した場合は、倍率を下げる。

`tfoot` は原文の位置に置く。罫線、列ごとの幅、見出し行の繰り返し、見出しのセルとの関係の読み上げには対応しない。`caption` は段落として表示し、`caption-side` は使わない。

### 改ページ

`pageExtent` を指定した章は、行の境目で区切る。画像は縦横の比率を保ってページに収める。リストは行の間、表は行の境目で区切る。一行もページに入らない寸法ではエラーになる。

脚注をページの下に置くには、注を付けた本文の直後に `<aside role="doc-footnote">注の本文</aside>` を書く。章の終わりや別の章にある注は、[小さな画面](#注を小さな画面で読む)で表示できる。

## 章と読書位置

複数の章がある文章には `KumiDocument` を使う。章の ID の一覧と、ID から文字列を返す関数を渡す。ID は重複させない。必要な章だけを読み込む。

```swift
let document = try KumiDocument(chapters: ["a", "b"]) { id in
    try String(contentsOf: directory.appendingPathComponent(id + ".xhtml"), encoding: .utf8)
}
let saved = KumiPosition.load(forKey: "book-v1")
try body.show(document, at: saved ?? KumiPosition(chapter: "a", offset: 0))
try body.position?.save(forKey: "book-v1")
```

```kotlin
val document = KumiDocument(listOf("a", "b")) { id ->
    context.assets.open("$id.xhtml").bufferedReader().use { it.readText() }
}
val saved = KumiPosition.load(preferences, "book-v1")
body.show(document, saved ?: KumiPosition("a"))
body.position?.save(preferences, "book-v1")
```

`KumiPosition` は、章の ID と `offset` を持つ。`offset` は、渡した文字列の先頭から Unicode の文字単位で数える。文字の大きさ、組み方向、画面の寸法を変えても、同じ箇所に戻れる。

- 保存するキーには、本の識別子と版を含める。原文が変わると、同じ位置が別の箇所を指すことがある。
- 位置はアプリが保存する。画面を離れるときなどに `save` を呼ぶ。
- 表示領域の大きさが決まってから `show` を呼ぶ。
- 文書の読み込みは同期処理である。時間がかかる場合は別のスレッドで先に読み込み、文字列を受け取る `show` を UI スレッドで呼ぶ。
- 文字参照などのために、複数行の文字が同じ原文の範囲に対応することがある。その場合は、範囲の先頭の近くに戻る。

### 文字の位置を調べる

検索の結果に色を付けるときなどは、原文の範囲から画面上の矩形を求める。iOS では `textRects(in: start..<end)`、Android では `textRects(start, end)` を使う。`end` の文字は含まない。

```swift
for rect in body.textRects(in: start..<end) {
    let mark = UIView(frame: rect)
    mark.backgroundColor = .systemYellow
    body.scrollView.insertSubview(mark, at: 0)
}
```

- 座標は、本文全体の左上から測る。iOS では pt、Android では px。スクロールしても変わらない。
- 矩形は行または列ごとに分かれ、読む順に並ぶ。
- ルビの読みやタグだけの範囲では空になる。
- 複数の文字をまとめて描く部分では、幅を等分して求める。
- 表示領域の大きさが決まった後に、UI スレッドで呼ぶ。スクロールのたびに呼ばず、結果を保存して使う。

## ページ番号と見開き

`KumiBook` は、`KumiDocument` のすべての章を組み、通しのページ番号と見開きを管理する。番号は0から始まる。

```swift
let book = try KumiBook(document, style: style, size: view.bounds.size) // 背景のスレッドで作成できる
try view.show(book, page: 0)
let number = book.pageNumber(at: KumiPosition(chapter: "b", offset: 120))
let position = book.page(3)?.position       // 保存や目次に使う原文位置
let spread = book.spread(containing: 3)     // 画面の left と right。空きは nil
try book.replaceChapter("b", with: newXhtml)
```

```kotlin
val book = KumiBook(document, style, view.width, view.height, resources.displayMetrics.density)
view.show(book, page = 0)
val number = book.pageNumber(at = KumiPosition("b", 120))
val position = book.page(3)?.position
val spread = book.spread(containing = 3)
book.replaceChapter("b", newXhtml)
book.close()
```

- 寸法には、一ページを表示する部品と同じ大きさを渡す。iOS では pt、Android では px。大きさが違う部品に表示するとエラーになる。
- 画面の大きさ、書式、端末の文字サイズが変わったら、今のページの `position` を控えて本を作り直す。`pageNumber(at:)` で同じ箇所のページを求める。
- 作成と `replaceChapter` は、別のスレッドで実行できる。Swift では Task の取り消し、Kotlin ではスレッドの割り込みによって、章の区切りで中止できる。
- 見開きは0と1、2と3の順に組む。空いている側は nil または null になる。`rightBound` を省くと、最初のページが縦書きの場合に右綴じにする。
- 本文がない章はページを持たない。
- `show` は、表示部品の書式を本の書式に替える。ページをめくる操作はアプリで実装し、本文側のスクロールを止める。
- 読書位置を保存するときは、表示部品の `position` ではなく、`page(n)` の `position` を使う。
- `replaceChapter` は一章だけを組み直す。失敗した場合は、番号と本文を変えない。前の章のページ数が変わると、後の番号も変わる。
- 組めない章が一つでもあると、作成に失敗する。[EPUB](#epub-を開く) では、その章を案内のページに置き換える。
- Kotlin では、使い終わったら `close()` を呼ぶ。その後に使うと `IllegalStateException` になる。

本が保持するのは、ページごとの原文の範囲と、差し替えた章の原文だけである。表示する章は、表示部品が組み直す。

## EPUB を開く

暗号化されていない EPUB 3 を開き、本の情報、読む順番、目次、CSS、画像を使う。

```swift
let epub = try KumiEpub(contentsOf: url)        // または KumiEpub(data:)
title = epub.metadata.title                     // creators, language, identifier など
let document = try epub.document
try body.show(document, at: KumiPosition(chapter: epub.chapters[0].path, offset: 0))

// 目次と本文のリンク
if let position = epub.position(of: epub.toc[2]) { try body.show(document, at: position) }
if let position = epub.position(ofLink: target) { try body.show(document, at: position) }

let cover = try epub.cover.flatMap { try epub.image(at: $0, maxPixelSize: 600) }
```

```kotlin
val epub = KumiEpub(File(path))                 // または KumiEpub(byteArray)
title = epub.metadata.title
body.show(epub.document, KumiPosition(epub.chapters[0].path))
epub.positionOf(epub.toc[2])?.let { body.show(epub.document, it) }
epub.positionOfLink(target)?.let { body.show(epub.document, it) }
val cover = epub.cover?.let { epub.image(it, 600) }
```

- 章の ID は、`OEBPS/text/one.xhtml` のような、本の中のファイルの経路になる。
- `epub.document` は、通常の `KumiDocument` と同じように `KumiTextView` と `KumiBook` に渡せる。画像も自動で表示する。
- 読み込み済みの章を `show(source, format:, at:)` に渡す場合は、最後の引数に `document` を渡すと画像を表示する。
- `toc` は、入れ子の目次を一列に並べ、深さを `level` に入れる。リンクがない見出しには移動先がない。
- 位置は、元のファイルではなく `document` が返す本文を基準にする。CSS や画像の寸法を書き足すため、元のファイルの位置とは違う。保存した位置は、同じ本と同じ版の SDK で使う。
- ファイルを開く処理と章の読み込みは同期処理である。大きな本では別のスレッドで行う。複数のスレッドから同時に読める。
- 開いている間は、元のファイルを書き換えない。Kotlin では使い終わったら `close()` を呼ぶ。
- 画像は長辺2,048 px 以下に縮める。保持する画素の合計は64 MiB までとし、Android ではヒープの上限の8分の1と比べて小さい方にする。PNG、JPEG、GIF、WebP に対応する。
- ページに収まらない表は、セルを段落として並べる。
- `KumiBook` は、読めない章や組めない章を「この章を表示できません。」という一ページに置き換える。対象の章と理由は `failedChapters` に入る。すべての章を表示できない場合はエラーになる。`KumiTextView` に直接渡した場合は、置き換えずにエラーを返す。

開けなかった理由は、Swift では `KumiEpubError`、Kotlin では `KumiEpubException.reason` で分かる。

| 理由 | 例 |
|---|---|
| `unreadable` | ファイルがない、読み取れない |
| `invalid` | ZIP や XML が壊れている、名前が重複している、本の外を指している |
| `unsupported` | EPUB 2、固定レイアウト、対応していない圧縮方式や文字コード |
| `encrypted` | DRM などで暗号化されている |
| `tooLarge` | ファイルの数や大きさが[上限](../docs/design-decisions.md#epub-の上限)を超えている |
| `notFound` | 指定した章やファイルが本の中にない |

次のものには対応しない。

- DRM で保護された本、固定レイアウト、スクリプト、音声、動画、メディアオーバーレイ、MathML
- EPUB 2 と NCX の目次
- 埋め込みフォント。端末のフォントで表示する
- 通信が必要な画像と CSS、SVG の画像
- [指定できる値](#指定できる値)と[使える CSS](#使える-css) にない CSS

文中の画像は一行の高さに縮める。画像だけの段落は、図として大きく表示する。

## 注を小さな画面で読む

`presentsNotes` を有効にすると、注の参照を押したときに、画面の下に注を表示する。初期値は無効。書式、ルビ、リンク、組み方向は本文から引き継ぐ。

```swift
body.presentsNotes = true
try body.show(document, at: KumiPosition(chapter: "text/a.xhtml", offset: 0))
```

```kotlin
body.presentsNotes = true
body.show(document, KumiPosition("text/a.xhtml"))
```

- `renderer.onAction` が先に呼ばれる。`true` を返すと、注の画面は開かない。
- 「注へ移動」で注のある章を開く。「元の位置へ戻る」で参照元に戻る。コードでは `canReturnFromNote` と `returnFromNote()` を使う。
- 参照には `data-kumi-noteref="n1"`、EPUB の `epub:type="noteref"`、`role="doc-noteref"` のいずれかを付ける。付いていないリンクは、行き先に `epub:type="footnote"` などの注の種類が書かれている場合だけ注として開く。
- 有効にしている間は、リンクや注から16 pt（Android では dp）以内のタップも受け付ける。
- `notes.xhtml#n1` のような参照では、章の ID をファイルの経路とみなして行き先を求める。
- 識別子だけの参照では、見つかるまで章を順に読む。章が多い本では、ファイル名も書くと早く見つかる。
- 注が見つからない場合は何も開かない。アプリで知らせるには、`onAction` の中で `document.note` を使って調べる。
- iOS では ViewController、Android では Activity の中で使う。`KumiLabel` では使えない。

読み込み済みの文字列を表示している場合は、`noteDocument` に文書を設定すると、別の章の注も探せる。同じ本を読む間は、同じ `KumiDocument` を使う。

別の章の注に画像がある場合は、`noteImageProvider` で章の ID に対応する画像を返す。設定しない場合は枠だけを表示する。`KumiEpub` では、設定しなくても表示できる。

ページをめくる画面では、`onNoteMove` を設定する。移動先と戻る位置を受け取り、アプリが移動したら `true` を返す。画像を用意する処理も、アプリが移動先の章に替える。設定しない場合、`KumiBook` の表示中は注があるページへ、それ以外は `show` と同じように移動する。

独自の画面を作る場合は、注を取り出して別の `KumiTextView` に表示する。

```swift
if let note = document.note(for: "notes.xhtml#n1", from: "text/a.xhtml") {
    try preview.show(note)
}
```

```kotlin
document.note("notes.xhtml#n1", from = "text/a.xhtml")?.let { preview.show(it) }
```

## 本文の選択とコピー

`KumiTextView` を長押しすると、OS の選択メニューが開く。両端のハンドルで範囲を変え、コピーできる。タグ、ルビの読み、画面での折り返し、箇条書きの記号は含めない。メニューの項目は、OS と端末の設定によって違う。

- 選択できないようにするには、`isSelectable` を `false` にする。
- 選択中の文字列は `selectedText` で取り出し、`clearSelection()` で選択を解除する。
- コードから選ぶには、iOS では `selectText(from:to:)` に `CGPoint`（pt）、Android では `selectText(from, to)` に `PointF`（px）を渡す。成功すると `true` を返す。メニューは開かない。
- コードからコピーするには、iOS では `copy(nil)`、Android では `copySelection()` を使う。
- ハンドルを画面の端に置くと、自動で先へ進む。`pageExtent` を指定した場合はページごとに進む。
- 本文を替えたとき、組み直したとき、スクロールしたとき、コピーしたときは、選択を解除する。
- 「すべてを選択」では、今の選択範囲に、表示中の本文を加える。

複数の文字をまとめて描く部分では、選択の境目が少しずれることがある。`KumiLabel` には選択の機能がない。

## 独自の読書画面を作る

複数の章や区間を並べる画面では、次の API を使う。[Kumi文庫の iOS 版](../examples/aozora/ios/Sources/BookViewport.swift)と [Android 版](../examples/aozora/android/src/main/java/dev/kumi/aozora/BookViewport.kt)に実装例がある。

### 採寸と位置

- 表示部品を作る前に、iOS では `style.measureXhtml(source, viewport: size)`、Android では `style.measureXhtml(source, widthDp, heightDp, density)` で本文の大きさを測れる。iOS では pt、Android では dp で返す。複数の章は別のスレッドで測る。
- 表示位置は、iOS では `scrollView.contentOffset`、Android の縦書きでは `horizontalScrollView.scrollX`、横書きでは `scrollView.scrollY` で変える。縦書きの先頭は右端になる。
- 表示部品の一部だけが見える場合は、iOS では `position(in:)`、Android では `positionIn` に見える矩形を渡し、先頭の位置を求める。
- 原文の位置に対応する行は、`readingPoint` で求める。本文全体の左上を基準にする。

### 複数の部品をまたぐ選択

画面にある部品を入れ替えても選択を続けられるように、親の画面に `KumiSelectionView` を重ねる。子の `KumiTextView` では `isSelectable` を `false` にする。

- `paged` には、ページ表示かどうかを設定する。
- `surfaces` では、区間の番号と、表示中の部品の組を、読む順に返す。同じ区間の部品には同じ番号を付ける。区間は段落の境目で分け、次の区間では番号を一つ増やす。
- `move` では表示を動かす。正の値は先、負の値は前を示す。ページ表示では画面の数、連続スクロールでは iOS が pt、Android が px で渡される。動かせた場合は `true` を返す。
- `selectedRanges` は、選択した範囲を区間ごとに読む順で返す。位置の数え方は `textRects` と同じである。
- `actions` で、選択メニューの先頭に操作を加える。iOS 15 では先頭の4つまで表示する。
- 通常の移動や組み直しでは、親の画面が `clearSelection()` を呼ぶ。

```swift
overlay.actions = [KumiSelectionAction(title: "マーカー") { [weak overlay] in
    guard let overlay else { return }
    save(overlay.selectedRanges)
    overlay.clearSelection()
}]
```

## Rust から使う

通しのページ番号だけが必要な場合は、`layout_chapter_pages` と `BookIndex` を使う。すべての章の組版結果も必要な場合は、次の API を使う。

- `pagination::PaginatedBook::layout(&engine, &chapters, viewport)` は、章ごとの `Publication` を順に受け取る。
- `page_count()` はページ数、`address(number)` は章の番号と章の中のページ、`page_at(chapter, offset)` は原文の位置があるページを返す。番号は0から始まる。
- `spread(number, true)` は、右綴じの見開きを左、右の順に返す。
- `replace_chapter(&engine, index, &chapter)` は、一章だけを組み直し、後のページ番号を更新する。紙面の大きさが変わる場合は、全体を作り直す。

図や囲みを本文から離して置くときは、`layout_chapter_around(&chapter, viewport, &obstacles, &mut known)` を使う。`obstacles` は、ページごとに、ページの左上から測った長方形を並べたもの。本文はその場所をよけて流れる。`known` には空の `Vec` を渡す。続きだけを組み直す使い方は、関数の説明に書いてある。表の行はよけない。iOS と Android の表示部品からは使えない。

`XhtmlAdapter.import_with_stylesheets(source, |href| styles.get(href).cloned())` では、`link rel="stylesheet"` が指す CSS をアプリから渡せる。見つからない CSS は無視する。

## SDK を検査する

SDK を変更したときは、独立したアプリに組み込んで調べる。Android では、エミュレーターを起動して次を実行する。iOS では CI の `sdk-ios` が同じ内容を調べる。

```sh
ANDROID_SERIAL=emulator-5554 scripts/check-sdk-android.sh
```

画面は `.tmp/sdk-consumer/` に保存する。

長い作品も調べる場合は、[青空文庫の『こころ』](https://www.aozora.gr.jp/cards/000148/card773.html)の XHTML 版を `.tmp/773_14560.html` に保存する。次の例では全110章を組み、本文とルビが失われないことと、ページの境目を調べる。`KUMI_CHAPTER_DIR` を設定したまま Android の検査を実行すると、最初、中ほど、最後の章も表示する。

```sh
export KUMI_CHAPTER_DIR="$PWD/.tmp/kokoro"
python3 scripts/prepare-aozora-test.py .tmp/773_14560.html "$KUMI_CHAPTER_DIR"
cargo run --locked -p kumi-core --example check_chapters -- "$KUMI_CHAPTER_DIR"
```

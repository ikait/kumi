## 変更点

- ブラウザーの[組版デモ](https://ikait.github.io/kumi/)の画面を、紙面を中心に作り直しました。選んだ物に使う道具だけを出し、スマートフォンでも紙面を先に見せます。
- 組版デモで、表の列の幅を変え、セルを結合できるようにしました。文字の一部の大きさと書体、リンク、引用も指定できます。表で `<` か `^` だけを書いたセルは、隣のセルとの結合になります。文字として出すには `\<`、`\^` と書きます。
- SDK の `data-kumi-style` で、文中の文字の大きさ（`font-size`）と書体（`font-family`）を指定できるようにしました。今までの呼び出し方は変わりません。

## 配布物

| ファイル | 内容 |
|---|---|
| `Kumi-<版>-Swift.zip` | iOS 用の SDK（Swift Package） |
| `Kumi-<版>-Maven.zip` | Android 用の SDK（Maven リポジトリ） |
| `Kumi-<版>-Demo-iOS-unsigned.ipa` | iOS のデモ「Kumi Native Demo」。署名がないので、そのままでは端末に入らない |
| `Kumi-<版>-Demo-Android.apk` | Android のデモ「Kumi Native Demo」 |
| `SHA256SUMS` | 上のファイルの内容を確かめるための値 |

SDK の組み込み方は [SDK の使い方](https://github.com/ikait/kumi/blob/master/sdk/README.md#アプリに追加する)、デモの入れ方は [Kumi Native Demo](https://github.com/ikait/kumi/blob/master/examples/native/README.md#配布物を端末に入れる) に示す。

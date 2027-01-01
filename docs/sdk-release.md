# SDK とデモの配布

次のファイルを [GitHub Releases](https://github.com/ikait/kumi/releases) で配布する。

| ファイル | 内容 |
|---|---|
| `Kumi-<版>-Swift.zip` | iOS 用の SDK（Swift Package） |
| `Kumi-<版>-Maven.zip` | Android 用の SDK（Maven リポジトリ） |
| `Kumi-<版>-Demo-iOS-unsigned.ipa` | 署名していない iOS のデモ |
| `Kumi-<版>-Demo-Android.apk` | 署名した Android のデモ |
| `SHA256SUMS` | 上のファイルの SHA-256 |

## 版の付け方

- 版は `sdk/VERSION`、`crates/kumi-core/Cargo.toml`、`crates/kumi-ffi/Cargo.toml` の三つでそろえる。Git のタグは、版の前に `v` を付ける。
- 公開した版の内容は変更しない。修正するときは新しい版を作る。
- 1.0 より前は、同じマイナー版の間、利用するアプリのソースコードが変更なしでビルドできるようにする。互換性のない変更ではマイナー版を上げ、変更前と変更後の呼び出し方を説明する。
- 互換性の対象は [SDK の使い方](../sdk/README.md)に記載した部品とする。`KumiDeveloper` SPI、サンプルアプリの型、Rust の型は対象にしない。
- C ABI の版は SDK の版とは別に管理する。ヘッダーとライブラリは、同じビルドで作られたものを組み合わせる。

## リリースの手順

配布物は [Release ワークフロー](../.github/workflows/release.yml)が作る。

1. 版の三つのファイルを新しい版に変え、`Cargo.lock` と `examples/web/engine/Cargo.lock` も更新する。[リリースの説明](release-notes.md)の「変更点」を、この版の内容に書き換える。PR を作り、`master` にマージする。説明の `<版>` は、リリースを作るときに版の番号に置き換わる。
2. CI がすべて通った `master` のコミットに、`v<版>` のタグを付けて push する。

   ```sh
   git tag v<版> コミット
   git push origin v<版>
   ```

3. ワークフローが終わると、配布物を付けたリリースの下書きができる。
4. 添付されたファイルをダウンロードし、`sha256sum -c SHA256SUMS` で内容が一致することを確かめる。デモを端末で試す場合も、このときに行う。
5. 下書きを公開する。[ブラウザーのデモ](#ブラウザーのデモの公開)も、公開した版に自動で入れ替わる。

タグと `sdk/VERSION` が違う場合と、タグのコミットが `master` にない場合は、配布物を作る前に失敗する。公開済みの版には上書きしない。

## ワークフローの内容

| ジョブ | 環境 | 内容 |
|---|---|---|
| `package` | macOS | SDK の ZIP と署名のない ipa を作る。Swift Package は、ZIP から展開したものをシミュレーターで検査する |
| `android` | Linux | デモの APK を作る。SDK は、ZIP から展開したものをエミュレーターで検査する。APK も入れて起動する |
| `release` | Linux | APK に配布用の鍵で署名し、`SHA256SUMS` とリリースの下書きを作る。タグを push したときだけ動く |

配布に関わるファイルを変えた PR では、`package` と `android` が動く。できたファイルは、実行結果のページから14日の間ダウンロードできる。このときの APK には署名がない。

ZIP とデモのアプリには、Kumi の MIT ライセンスと、組み込んだライブラリの著作権表示（`NOTICE.txt`）が入る。ビルドスクリプトは、ビルドに使ったフォルダーの名前が Rust のライブラリに残らないように置き換える。

<a id="ブラウザーのデモの公開"></a>

## ブラウザーのデモの公開

リリースを公開すると、[Pages ワークフロー](../.github/workflows/pages.yml)がタグのコミットから[ブラウザーのデモ](../examples/web/README.md)をビルドし、<https://ikait.github.io/kumi/> に置く。

- 下書きと試験版（pre-release）では動かない。最新ではないリリースを公開したときは、公開済みのデモを変えずに失敗する。
- 前の版に戻すときや、もう一度公開するときは、GitHub の Actions で「Pages」を開き、「Run workflow」で版のタグを選ぶ。このワークフローを含むタグだけを選べる。
- ワークフローかビルドのスクリプトを変えた PR では、公開するファイルを作れることだけを確かめる。

最初に一度だけ、リポジトリの管理者が次の設定をする。

1. [Pages の設定](https://github.com/ikait/kumi/settings/pages)で、「Source」を「GitHub Actions」にする。
2. [環境の設定](https://github.com/ikait/kumi/settings/environments)で `github-pages` を開き、「Deployment branches and tags」にタグの規則 `v*` を加える。初めは既定のブランチからしか公開できず、タグからの公開は拒否される。初めからある既定のブランチの規則は使わないので、消してよい。

<a id="android-の署名の鍵"></a>

## Android の署名の鍵

Android は、入っているアプリと同じ鍵で署名した APK でなければ上書きで更新しない。そのため、すべての版で同じ鍵を使う。鍵は GitHub の環境 `release` のシークレットに置き、リポジトリには入れない。この環境は `v` で始まるタグからだけ使えるようにする。

最初に一度だけ、`openssl` と `gh` がある環境で、リポジトリの管理者が実行する。

```sh
mkdir -p ~/kumi-signing && cd ~/kumi-signing && umask 077
openssl rand -hex 24 > password.txt
openssl req -x509 -newkey rsa:4096 -sha256 -days 10950 -nodes \
  -subj '/CN=Kumi Native Demo' -keyout key.pem -out cert.pem
openssl pkcs12 -export -name demo -inkey key.pem -in cert.pem \
  -out demo.p12 -passout file:password.txt
rm key.pem cert.pem

gh api -X PUT repos/ikait/kumi/environments/release \
  -F 'deployment_branch_policy[protected_branches]=false' \
  -F 'deployment_branch_policy[custom_branch_policies]=true'
gh api -X POST repos/ikait/kumi/environments/release/deployment-branch-policies \
  -f name='v*' -f type=tag
base64 < demo.p12 | gh secret set KUMI_DEMO_KEYSTORE_BASE64 -R ikait/kumi --env release
gh secret set KUMI_DEMO_KEYSTORE_PASSWORD -R ikait/kumi --env release < password.txt
```

`demo.p12` と `password.txt` は、パスワード管理ツールなどの安全な場所に保管する。GitHub に登録した値は後から取り出せない。登録も控えも失うと、同じ鍵で署名した更新を配布できなくなる。

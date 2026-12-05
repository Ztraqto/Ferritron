# Ferritron 2.0 から 2.1 へ

2.1 には、プラグインのコード、C ABI（版 3）、パラメータの ID、保存データを壊す変更はありません。
2.0 で作ったプラグインは、そのままビルドできます。版の指定 `version = "2.0.0"` は 2.1.0 も受け入れます。

**必要な Rust は 1.99 以降になりました**（2.0 は 1.89）。`rustup update stable` で更新してください。

## 1 つだけ要る作業: `cargo ferritron sync`

2.1 では、コアの次の部分が Cargo の feature になりました。どれも既定で有効です。

| feature | 中身 | 要るとき |
|---|---|---|
| `mcp` | AI Access のエージェントとハブとの認証 | プロジェクトファイルに `[mcp]` がある |
| `isolation` | プロセスの隔離、エディタの別プロセス | `[isolation] mode = "process"`、`[view] process = true`、`FERRITRON_ISOLATION=process` |
| `directlink` | `ferritron::directlink` | ソースで使っている |
| `megalink` | `ferritron::megalink`（2.1 で追加） | ソースで使っている |
| `share` | `ferritron::share` | ソースで使っている |
| `hot-reload` | `bundle --dev` のホットリロード | `bundle --dev` が自動で有効にする |

**作業が要るのは、次の両方に当てはまるプラグインだけです。**

1. 2.0 の `cargo ferritron sync` が Cargo.toml を書き換えている（`ferritron = { ..., default-features = false, ... }`）。
2. `[mcp]`、`[isolation] mode = "process"`、`[view] process = true` のどれかを使っている。

このときビルドは次のようなメッセージで止まります。

```text
error: the project file has [mcp], which needs the `mcp` feature of ferritron: run `cargo ferritron sync`, ...
```

`cargo ferritron sync <パッケージ>` を 1 回実行してください。sync はプロジェクトファイルとソースを見て、要る feature を Cargo.toml に足します。

```bash
cargo ferritron sync my-plugin
```

`default-features = false` を書いていないプラグイン（`cargo ferritron new` で作り、sync を使っていないもの）は、何もしなくてかまいません。

## 小さくしたいとき

使わない部分を外すと、プラグインが小さくなります。CLAP だけのゲインでは、リリースビルドが 868 KB から 536 KB になりました（Windows）。

```toml
ferritron = { path = "...", version = "2.1.0", default-features = false, features = ["dsp", "clap"] }
```

外した部分をプロジェクトファイルが必要とすると、ビルドがそう伝えます。外した後でも `cargo ferritron sync` は、プロジェクトに要るものだけを足します。

## 動作が変わったところ

- **ワーカーのスレッドはベンダーごとに共有します。** 2.0 では、同じプロセスのすべての Ferritron プラグインが 1 つのプールを共有していました。2.1 では `[plugin] vendor` が同じプラグインだけが共有します。2.0 と 2.1 のプラグインも別々のプールを使います。
- **`bundle --dev` のプラグインが、ホストの機能をすべて受け取ります。** 2.0 の開発用バンドルでは、スリープ、トラック情報、ホストへの編集の通知、スピーカー配置などが届きませんでした。
- **Web（WAM）版が再び読み込めます。** 2.0 の Web 版は読み込みで失敗していました。
- **AAX の MIDI 入力**: キーとベロシティを 7 ビットとして読みます（ほかの形式と同じ）。

## C ABI を変える人へ（Ferritron 本体の開発）

ABI の構造体を変えたら、次で生成ファイルを書き直します。

```bash
FERRITRON_UPDATE_ABI=1 cargo test -p ferritron-core --lib abi_layout
```

`ferritron_abi_layout.h`、`bindings/csharp/FerritronAbi.g.cs`、`crates/ferritron-wam/web/abi.js` が更新されます。書き直さないと `cargo test` が失敗します。
新しい拡張を足したら `abi::EXTENSIONS` に加え、ホットリロード、プロセスの隔離、WebAssembly の隔離の一覧で、それぞれの扱いを決めてください（`abi::Coverage`）。決めていないとテストが失敗します。

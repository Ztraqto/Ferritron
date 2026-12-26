# ZKR でエディタを作る（2.5）

ZKR（Ztraqto Kanvas Renderer）は FNG の後継の描画ライブラリです。画面を `.zkr` ファイルに書き、
Rust は少しだけ書きます。新しいプラグインのエディタは ZKR で作ることを勧めます。FNG のエディタは
今までどおり動き、変わりません。

ZKR は Ferritron とは別のリポジトリです。ZKR が Ferritron に依存し、Ferritron は ZKR に依存しません。
Ferritron のエディタにつなぐのは ZKR の `crates/zkr-ferritron` です。

## 使うもの

- Ferritron 3.0.0（このリポジトリ。ZKR のエディタは 2.5.0 から使えます）
- ZKR のリポジトリ。`zkr-ferritron` は Ferritron を `../ProjectRvst`（ZKR の隣）から読みます。

**プラグインと `zkr-ferritron` は、同じ Ferritron の checkout を使ってください。** 別の場所の Ferritron を
指すと `ferritron-core` が 2 つでき、型が合わずにビルドできません。

## プロジェクトの設定

`Cargo.toml`:

```toml
[dependencies]
ferritron = { path = "../ProjectRvst/crates/ferritron", version = "3.0.0", default-features = false, features = [
  "dsp", "gpu-view", "vst3", "clap"] }
zkr-ferritron = { path = "../ZKR/crates/zkr-ferritron" }
zkr-ui = { path = "../ZKR/crates/zkr-ui" }
zkr-text = { path = "../ZKR/crates/zkr-text" }
```

FNG を使わないなら、`ferritron` の feature に `fng` は要りません。

プロジェクトファイル（`.ferritroject`）:

```toml
[view]
backend = "gpu"
editor  = "ZkrAdapter<Editor>"
size    = [434, 202]
```

## エディタ

```rust
use ferritron::gpu_view::Ui;
use zkr_ferritron::{Setup, ZkrAdapter, ZkrEditor};
use zkr_ui::Theme;

const SOURCE: &str = include_str!("../ui/main.zkr");

pub struct Editor;

impl ZkrEditor for Editor {
    fn new(_ui: &Ui) -> Self {
        Editor
    }

    fn setup(&mut self, _ui: &Ui) -> Setup {
        // フォントを指定しないテーマは、システムの sans-serif を使う（Setup の既定の Fonts）
        Setup::new(SOURCE, Theme::dark(zkr_text::FontChain::default()))
    }
}
```

`ZkrAdapter<Editor>` が `GpuEditor` になります。パラメータの範囲・既定値・単位・カーブはプロジェクト
ファイルのものが画面に渡り、画面での操作は `begin` / `set` / `end` のジェスチャー（オートメーション）
としてホストに戻ります。ボタンのコマンドは `ZkrEditor::command`、メーターなど毎フレームの値は
`ZkrEditor::frame` で渡します。GPU が使えないときは CPU（zkr-cpu）で同じ絵を描きます。

フォントやテーマの作り方、`.zkr` の書き方は ZKR の README と `docs/` にあります。

<a id="companion"></a>
## Blood などのコンパニオンライブラリ（3.0、実験的）

C ABI を実装するライブラリに、ホストのプロセス内で動く画面を付けられます。
シェルの形式別アダプタと `[companion]` はそのままに、依存に `zkr-ferritron` と
`ferritron-macros` を加え、エントリのマクロを次に替えます。

```rust
zkr_ferritron::companion_zkr!("Gain.dll", "ui/main.zkr", &[("gain", Float), ("invert", Bool)]);
```

```toml
[view]
backend = "gpu"
editor = "ZkrAdapter<CompanionEditor>"
size = [380, 208]
resizable = true
min_size = [380, 208]
max_size = [760, 416]
keep_aspect = true
```

画面はシェルのフォルダからの相対パスで指定します。バイパス以外のキーを一度ずつ、
`Float`、`Int`（刻み幅 1）、`Bool`、`Enum`（0 始まり）のいずれかと組にして並べます。
バイパスには `bind=ferritron.bypass` を使います。表示文字列と値の変換はライブラリが決めます。
最初に画面を開くときに ID とステップ数を照合します。不一致や画面の読み込みエラーは
`%TEMP%/ferritron-companion.log` で確認できます。

キットを組み込む場合は画面のパスの代わりに `editor = Editor` を渡し、`Editor` に
`ZkrEditor` を実装します。ZKR の `examples/blood-gain` がこの例です。
音声処理は Blood のままです。Rust のインスタンス、メッセージ、ストリーム、ライブラリへの
ボタンコマンドは使えません。Blood 0.0.23、Windows x64 で確認しました。

## 使える機能

| 機能 | 説明 | ZKR の文書 |
|---|---|---|
| External Floating Canvas | エディタの外に別のウィンドウ（枠あり・枠なし、吸着）。Ferritron の `Ui::open_window` を使う | `docs/external-floating-canvas.md` |
| 外部 3D | プラグインの 3D を `backdrop` / `canvas-3d` に描く | `docs/external-3d.md` |
| Development Mode | プラグインを動かしたまま `.zkr` の変更を反映する（`ZKR_DEV=1`） | `docs/development-mode.md` |
| FNG からの移行 | FNG のエディタを ZKR に書き直す手順 | `docs/migration-from-fng.md` |

動くものの例は ZKR の `crates/zkr-ferritron/examples/showcase.rs`（`cargo run --example showcase`）と、
製品の Metis Clipper を ZKR に移した `ports/metis-clipper` です。

## まだできないこと

- Ferritron がウィンドウのサーフェスを作るので、HDR や Display P3 には描けません。
- アクセシビリティ（AccessKit）はウィンドウにつながっていません。
- 外部ウィンドウの macOS 版は型の確認だけで、実機ではまだ動かしていません（`docs/external-windows.md`）。
- Web（WebGL2）はまだです。Windows と macOS が対象です。

<p align="center"><img src="docs/images/ferritron-icon.png" width="128" alt="Ferritron"></p>

# Ferritron

[English](README.en.md) | **日本語**

Rust で書かれた、シンプルで速く、拡張しやすいオーディオプラグインフレームワークです。

> **状況: 開発初期。** Ferritron では現在、**Windows 向けの VST3 / CLAP** として
> ステレオの**エフェクトとインストゥルメント**をビルドできます（macOS 版は
> 2.0.0 Alpha 4 で Intel Mac 上の AU / VST3 / CLAP の動作を確認しました。Apple シリコンではまだです）。サンプル単位の
> オートメーション、状態の保存、組み込みのバイパス、多言語対応、**HTML/JS と GPU の
> エディタ**、**ホットリロード**（DAW を動かしたまま再ビルド）に対応しています。
> サンプルは Steinberg 公式の VST3 バリデータ（詳細テスト 537/537）と
> clap-validator（失敗 0）に合格しています。設計とロードマップは
> [docs/architecture.md](docs/architecture.md) を参照してください。

## 3.0.0 Experimental 1 の新機能

`experimental` ブランチで公開している、試用のためのリリースです。安定した版が必要なら
[`main` ブランチの 2.5.0 Alpha 8](https://github.com/Ztraqto/Ferritron/tree/main) を使ってください。
プラグインのコードを壊す変更はありませんが、版の指定が `"2.x"` のプラグインは `"3.0.0"` に書き換える必要があります
（[docs/migration-3.0.md](docs/migration-3.0.md)）。

| 機能 | 内容 | 使い方・詳細 | 状況 |
|---|---|---|---|
| Blood でプラグインを書く | Rust、C++、C# に続いて、[Blood](https://blood-lang.org) でも音声処理を書けます。C ABI は Blood 側が実装し、VST3 と CLAP になります | [Blood でプラグインを書く](#blood-でプラグインを書く実験的)、`examples/blood-gain`、`examples/blood-synth` | 実験的。Blood 0.0.23 と Windows x64 で確認。DAW では未確認 |
| コンパニオンライブラリの HTML エディタ | Blood など、C ABI を実装したライブラリのプラグインに HTML のエディタを埋め込めます | `ferritron_macros::companion_web!`、`examples/blood-gain` | 実験的 |

## 2.5.0 Alpha 8 の新機能

2.1.0 Alpha 6 からの新機能です（2.2.0 Alpha 7 は単独では公開していないため、ここに含めています）。破壊的変更はありません。
詳しくは [CHANGELOG.md](CHANGELOG.md) の「2.5.0 Alpha 8」と「2.2.0 Alpha 7」を参照してください。

| 機能 | 内容 | 使い方・詳細 | 状況 |
|---|---|---|---|
| ZKR のエディタ | FNG の後継の描画ライブラリ ZKR で、画面を `.zkr` ファイルに書いてエディタを作れます。パラメータ、オートメーション、DPI、GPU / CPU の描画、外部 3D、`.zkr` をその場で反映する Development Mode | `[view] editor = "ZkrAdapter<Editor>"`、[docs/zkr.md](docs/zkr.md) | 2.5.0 Alpha 8 |
| 外部ウィンドウ | エディタとは別のウィンドウをいくつでも開けます。枠あり・枠なし、最小・最大の大きさ、常に手前、吸着（ウィンドウ同士、エディタ、画面の端）、モニタごとの DPI | `Ui::open_window`、[docs/external-windows.md](docs/external-windows.md)、`examples/gpu-windows` | 2.5.0 Alpha 8。Windows はテスト済み、macOS は型確認のみ |
| 入力デバイスを自分で開くプラグイン | スタンドアロンが既定の入力を開かなくなります | `Process::OWNS_INPUT` | 2.5.0 Alpha 8 |
| FNG のメモリ削減 | 1800×1050 のエディタで CPU 描画 105 → 約 16 MB、GPU 描画 397 → 約 146 MB | 変更不要 | 2.2.0 Alpha 7 |
| ベイク | 動かない部分を 1 回だけ描いて残し、毎フレームは動く部分だけを描きます | `FngEditor::draw_still` | 2.2.0 Alpha 7 |
| エディタ以外のメモリ削減 | Web エディタの先行起動は 5 分使われなければ終了。ARA、AI Access、データストリームなども使わないメモリを解放 | 変更不要（`[view] preload = false` で先行起動なし） | 2.2.0 Alpha 7 |
| ファイルの出し入れ | エディタに落としたファイルを受け取り、エディタからファイルをドラッグして出せます | `Input::FilesDropped`、`Ui::drag_files` | 2.2.0 Alpha 7（Windows） |
| ほかのプラグインを読み込むプラグイン向け | インストゥルメントのサイドチェーン入力、インスタンスごとのパラメーター名 | `[audio] sidechain`、`InstanceHandle::set_param_label` | 2.2.0 Alpha 7 |
| Ear Safety | 出力が短期ラウドネスで 0 LUFS を超えたとき、または数値でないサンプルのとき、5 ms で無音にします | `set_ear_safety(true)`（既定はオフ） | 2.2.0 Alpha 7 |

## Ferritron で作られたプラグイン

Ferritron は、[Ztraqto Audio](https://audio.ztraqto.com/) の製品で実際に使われています。

| プラグイン | 内容 | 形式 | OS | 使っている Ferritron の機能 | 状況 |
|---|---|---|---|---|---|
| [Wipper](https://audio.ztraqto.com/p/wipper) | DAW に挿すだけで、DAW の画面とマスターの音を合わせて録画するプラグイン兼アプリ。録った動画は Discord などに送れる大きさに圧縮できます | VST3 / CLAP / AU / LV2 / スタンドアロン | Windows / macOS | GPU エディタ（FNG）、MegaLink、DirectLink、スタンドアロン | 1.0.0（無料） |
| [PlugVM](https://audio.ztraqto.com/p/plugvm) | プラグインを 1 つずつ隔離して動かし、「権限タグ」で許したことしかできないようにする、プラグインのためのプラグイン。読み込んだプラグインが落ちても DAW は落ちません | VST3 / CLAP / LV2 | Windows | GPU エディタ（FNG）、ほかのプラグインを読み込むプラグイン向けの機能 | 0.1.0 Alpha（無料） |
| [Athena-QX](https://audio.ztraqto.com/p/athena-qx) | バンドごとにダイナミクスとレゾナンス抑制を持つ、64 バンドのイコライザー | VST3 | Windows / macOS | GPU エディタ（FNG）、DSP 部品 | 近日公開 |

## 対応表

| | Windows（x64） | macOS | Linux（x64） | iPhone / iPad | Android | Web |
|---|---|---|---|---|---|---|
| VST3 | ✅ | ✅（Intel） | ✅ | — | — | — |
| CLAP | ✅ | ✅（Intel） | ✅ | — | — | — |
| LV2 | ✅ | 🚧 | ⚠️ | — | — | — |
| Audio Unit（AU v2） | — | ✅（Intel） | — | — | — | — |
| AUv3（アプリ拡張） | — | 🚧 | — | 🚧 | — | — |
| AAX（Pro Tools） | 🧪 | 🧪 | — | — | — | — |
| WAM 2.0（Web Audio Modules） | — | — | — | — | — | ✅ |
| スタンドアロンアプリ | ✅ | 🚧 | ⚠️（エディタなし） | 🚧 | ✅（APK） | — |
| ARA 2（VST3 / CLAP の拡張） | ✅ | 🚧 | ⚠️ | — | — | — |
| エディタ（HTML/JS・GPU） | ✅ | 🚧 | —（未対応） | —（未対応） | ✅（HTML/JS） | ✅（HTML/JS） |
| ホットリロード | ✅ | 🚧 | ⚠️ | — | — | — |
| プロセス分離 | ✅ | 🚧 | ⚠️ | — | — | — |
| Ferritron Editor | ✅ | — | ⚠️（ビルドとコマンドラインのみ確認） | — | — | — |

- ✅ 確認済み（VST3 は Steinberg 公式の validator、CLAP は clap-validator、ARA は ARA SDK の
  `ARATestHost` に合格。Linux は Docker 上の Debian で確認。LV2 は生成した Turtle を RDF
  パーサで読み、バイナリを読み込む検査用ホストで音・MIDI・状態を確認（DAW での確認はまだ）。
  WAM はブラウザで音・オートメーション・MIDI・状態・エディタを確認。Android アプリは
  エミュレータ（x86_64、API 34）で音・エディタ・保存を確認し、実機ではまだ）
- ✅（Intel）: 2.0.0 Alpha 4 で Intel Mac 上の動作を確認しました（VST3・CLAP・AU）。Apple シリコンではまだです
- 🚧 実装済み・型検査済みですが、Mac の実機ではまだ確認していません
  （[macOS 開発者募集](#macos-開発者募集)）。iPhone / iPad 向けも同じです
- 🧪 Avid の AAX SDK（2.10.0）に対してビルドとリンクまで確認しました。Pro Tools がないため、
  実行はしていません（Pro Tools を持つ開発者の確認を募集しています）
- ⚠️ コードはありますが、確認していません
- — 対応していません


**2.0.0 で確かめた範囲**: 2.0.0 の変更（C ABI v2、制御周期のオートメーション、組み込みバイパス、
出力イベントなど）は Windows で、`Harness` のテスト、VST3 の検査用ホスト（`ferritron-testhost`）、
LV2 とスタンドアロンの経路で確かめました。2.0.0 で、全例が Steinberg の VST3 validator に合格し
（24 例すべて 537 件）、clap-validator 0.4.1 では 23 例中 21 例が失敗 0 でした（残る 2 例は、自分で
パラメータを動かす例と、起動時の値を既定値と変える例で、意図どおりの挙動です）。DAW では、FL Studio 2026 の
プラグインの走査で VST2 が読み込まれて「ok」になりました。VST3 と CLAP を DAW に挿して音を通す確認は
2.0.0 ではまだしていません。AAX は AAX SDK に対してビルドのみ（Pro Tools がないため
未実行）、AU・VST3・CLAP は Alpha 4 で Intel Mac 上の動作を確認し、AUv3・iOS は型確認のみです。AVX-512 と NEON の SIMD は実行していません。詳しくは
[CHANGELOG.md](CHANGELOG.md) を参照してください。

## macOS 開発者募集

macOS 版（VST3 / CLAP / Audio Unit、エディタ、ARA、プロセス分離、ホットリロード）は
コードを書き終え、型検査も通っています。VST3・CLAP・AU は Intel Mac 上で動作を確認しました（2.0.0 Alpha 4）が、
Apple シリコンとそれ以外の部分は、Mac の実機での確認がまだです。**Mac を
お持ちで、ビルドと動作確認、不具合の修正に協力してくださる開発者を募集しています。**

- Mac 上で `cargo ferritron bundle` を実行し、`.vst3` / `.clap` / `.component` を作る
- VST3 の validator、clap-validator、`auval` で検証する（CI の
  `.github/workflows/macos.yml` が同じ手順です）
- Logic Pro、Ableton Live、REAPER などの DAW で読み込み、エディタや ARA を試す

参加方法は次の「[開発への参加](#開発への参加)」を参照してください。

## 開発への参加

Ferritron の開発に参加するには、**Discord サーバー（<https://discord.gg/PvuHyEyyMx>）への参加が必須です。**
サーバーに参加したら `verify_developers` チャンネルで認証してください。認証が完了すると「Ferritron Project」のカテゴリーが表示され、開発に参加できるようになります。
不具合の報告、機能の提案、プルリクエストの前に、Discord で参加の旨をお知らせください。
macOS 版の開発への協力もこちらで受け付けています。

## プラグインの全体

プロジェクトファイル `gain.ferritroject`（中身は TOML。パッケージごとに1つ、`Cargo.toml` の隣に置きます）:

```toml
[plugin]
id     = "dev.ferritron.examples.gain"
name   = "Ferritron Gain"
vendor = "Ztraqto"

[params]
gain = { type = "float", range = [-60, 12], default = 0, unit = "dB" }
```

`src/lib.rs`:

```rust
use ferritron::prelude::*;

#[derive(Default)]
struct Gain;

#[ferritron::plugin]
impl Process for Gain {
    fn process(&mut self, ctx: &mut Context) {
        let gain = db_to_gain(ctx.params().gain.value());
        ctx.io().for_each_sample(|s| *s *= gain);
    }
}
```

`Cargo.toml` の `[lib]` に `crate-type = ["cdylib"]` が必要です。パラメータは
プロジェクトファイルで一度だけ宣言します。`#[ferritron::plugin]` がそこから、型付きの
`ctx.params()` 構造体、変わらないパラメータ ID、各形式のエントリポイントを生成します。
[examples/gain](examples/gain) を参照してください。

### エディタ（HTML / JS）

Web の UI をフォルダに置いて宣言します。UI はプラグインに埋め込まれ、システムの
WebView（Windows では WebView2）で表示されます。ローカルサーバーは不要で、VST3 と
CLAP のどちらでも動きます。エディタは自分のページの中にとどまり、他のサイトへのリンクはエディタの中で開きません。

```toml
# gain.ferritroject
[view]
backend   = "web"
entry     = "ui"          # must contain index.html
size      = [480, 240]    # logical pixels at 100% scale
resizable = true          # optional; then min_size / max_size (defaults: half size / 4096)
```

```toml
# Cargo.toml
ferritron = { ..., features = ["web"] }
```

```js
// ui/app.js: the page talks to the plugin through window.ferritron
const p = ferritron.params.gain;      // { name, unit, min, max, value, text, ... } (localized)
slider.addEventListener("pointerdown", () => ferritron.begin("gain"));
slider.addEventListener("input", () => ferritron.set("gain", slider.value));   // plain value (dB)
slider.addEventListener("pointerup", () => ferritron.end("gain"));
ferritron.onChange((key, param) => show(param));   // automation, host or UI changes
title.textContent = ferritron.t("ui-title");       // from locales/<lang>/*.ftl
```

エディタの文言は、パラメータと同じ翻訳ファイルを使います。`ferritron.t(key, args)`
は任意のメッセージをユーザーの言語で返し、`{ $name }` の変数は `args` から埋められます。
`cargo ferritron i18n check` は、英語にはあるのに他の言語にないエディタの文言も報告します。

編集はジェスチャーとしてホストに伝わるので、DAW はオートメーションとして記録します。
[examples/gain/ui](examples/gain/ui) を参照してください。

- **すぐ開く**: Windows では、エディタの裏で動くブラウザ（WebView2）を、最初のプラグイン
  インスタンスが作られた少し後に、ホストを止めずに起動し、インスタンスがある間は動かし
  続けます。そのためエディタは 300 ms 以上ではなく約 60〜80 ms で開きます
  （`ferritron-testhost` で計測）。プロセス内のすべてのエディタがこれを共有します。
  `[view]` に `preload = false` と書くと、エディタを開いたときに初めて起動し、最後の
  エディタとともに終了します。
- **白いちらつきなし**: `[view]` に `background = "#16181d"` と書くと、ページが描画
  されるまで最初のフレームからこの色で塗ります。ページの背景色を指定してください。
- **右クリック**: ブラウザのメニュー（再読み込み、検証など）は出ません。ページには
  `contextmenu` イベントが届くので、エディタ独自のメニューを出せます。
  `ferritron.nativeContextMenu = true` でブラウザのメニューに戻せます（開発中など）。
  ブラウザのキー（F5、Ctrl+P、Ctrl+F）も無効です。
- **組み込みスイッチ**: `ferritron.builtins` には `"ferritron.bypass"` と、`[quality]`
  がある場合は `"ferritron.quality"` が、`ferritron.params` と同じ形で入っています。
  `ferritron.set` / `edit` / `onChange` はこれらのキーでも動きます。
  完全バイパスを解いた後は、プラグインを `reset` してから再び動かします。バイパスの間に
  止まらなかったノートや、古いディレイ・残響の中身は出てきません。

- **HiDPI**: サイズは論理ピクセルで、エディタはホストの拡大率（VST3
  `IPlugViewContentScaleSupport`、CLAP `set_scale`）、なければウィンドウの DPI に合わせて
  拡大されます。ページは論理サイズでレイアウトされ、くっきり描画されます。
- **サイズ変更**: `resizable = true` にすると、ホストは制限の範囲でエディタのサイズを
  変えられます。ページは相対的な CSS 単位でレイアウトしてください。ユーザーが選んだ
  サイズはプロジェクトに保存され（拡張 `ferritron.editor-size.v1`）、プロジェクトを
  開き直した後も、エディタはそのサイズで開きます。

DAW なしでエディタを確認するには
`ferritron-testhost <bundle> --gui <screenshot dir> [--click X Y] [--scale 1.5] [--resize W H]`
を使います。`timing:` の行（読み込み、インスタンス、エディタの表示）を出力します。
`FERRITRON_TESTHOST_OPEN_AFTER=S` でインスタンス作成の S 秒後に（ユーザーと同じように）
エディタを開き、`FERRITRON_TESTHOST_REOPEN=N` で N 回閉じて開き直します。
`FERRITRON_TRACE=1` を設定すると、プラグインが時間の内訳を出力します。クリックは実際の
マウスを動かします。`FERRITRON_TESTHOST_POST_CLICK=1` にすると、その位置のウィンドウに
メッセージとして送ります（Web エディタは入力が WebView2 を通るので対象外です）。
`--resize` の後は、2つ目のインスタンスが保存された状態を読み込み、エディタが開き直す
サイズを報告します。

### 別プロセスのエディタ

どのエディタ（Web でも GPU でも）も、専用のプロセスで動かしたまま、通常どおりホストの
ウィンドウに埋め込めます:

```toml
[view]
process = true
```

パラメータの値とエディタでの編集は共有メモリでやり取りし、編集は引き続きジェスチャー
としてホストに届きます。エディタのプロセスがクラッシュしても、ホストと音には影響せず、
1秒ほどで新しいエディタのプロセスが代わりに立ち上がります。独自のイベントループを
必要とする UI フレームワークにも向いています。エディタのプロセスは、`rundll32` で
起動したプラグインのライブラリそのものです（追加で配布するものはありません）。
`[isolation] mode = "process"` のプラグインは、常にこの方法でエディタを開きます。
Windows のみです。macOS では他のプロセスのウィンドウを埋め込めないため、エディタは
ホストのプロセスで開きます（分離したプラグインも同様で、そのエディタは同じミラーを
通じて分離されたインスタンスとやり取りします）。

### GPU で描くエディタ（wgpu）

すべてを自分で描くエディタ（独自のノブ、スペクトラム表示、3D など）には、
`backend = "gpu"` で、Web ページの代わりにホストのウィンドウ内の wgpu サーフェスを
プラグインに渡します。描画する型はプロジェクトファイルで指定します:

```toml
[view]
backend = "gpu"
editor  = "Editor"        # a type implementing ferritron::gpu_view::GpuEditor
size    = [480, 240]
resizable = true
```

```rust
use ferritron::gpu_view::{Frame, Gpu, GpuEditor, Input, Ui};

impl GpuEditor for Editor {
    fn new(gpu: &Gpu, ui: &Ui) -> Self { /* pipelines for gpu.format */ }
    fn render(&mut self, gpu: &Gpu, frame: &Frame, ui: &Ui) {
        let gain = ui.normalized("gain");   // also ui.value / ui.text (localized) / ui.t
        /* draw into frame.target, submit to gpu.queue */
    }
    fn input(&mut self, event: &Input, ui: &Ui) -> bool {
        if let Input::Press { x, .. } = *event { ui.edit_normalized("gain", x / ui.width()); }
        true   // redraw
    }
}
```

`ferritron = { ..., features = ["gpu-view"] }` で使えます。エディタは、パラメータが
変わったとき（オートメーション、ホスト、エディタ）、再描画を求める入力の後、サイズ変更時、
そして `animating()` が true を返す間は毎ティック（毎秒約60回）再描画されます。編集は
ジェスチャーとしてホストに届きます。入力は論理ピクセルで届き、`frame` は物理サイズと
拡大率を持ちます。プロセス内のすべてのエディタが1つの GPU デバイスを共有し、表示は
垂直同期を待たないので、ホストの UI スレッドを止めません。文字の描画はプラグインに
任せています（wgpu 上のグリフライブラリなど）。

キーボード: クリックするとエディタにキーボードフォーカスが移ります。
`wants_key(key, modifiers)` でエディタが使うキーを指定すると、そのキーは `Input::Key`
（押下、離す、リピート）として、入力された文字は `Input::Char`（キーボード配列と IME の
処理後）として届き、`Input::Focus` も届きます。それ以外のキーはホストのウィンドウに
渡るので、エディタにフォーカスがあっても DAW のショートカット（スペースで再生など）は
そのまま使えます。別プロセスのエディタ（`[view] process = true`）でも同じです。
[examples/gpu-view](examples/gpu-view)（1つのシェーダーで描くレベルバー）を参照してください。

文字を入力するエディタは、`Ui::set_text_input` で入力欄の位置（論理ピクセル）を知らせます。Windows では、
日本語などの入力の変換窓がその位置に出ます（実際の IME では確かめていません）。

`FngAdapter` で作ったエディタ（Ferritron Native Graphics）は、GPU のデバイスが使えないとき、または
失われたまま 3 回続けて作り直せないとき、ウィンドウの中で CPU が描きます（Windows のみ）。GPU の作り直しは
5 秒ごとに試します。`FERRITRON_GPU_VIEW=cpu` を設定すると、最初から CPU で描きます。GPU が必要なエディタは、
GPU がないと開きません。

FNG で描くエディタに便利なもの:

- **記録の使い回し**: `fng::Picture::record(|s| ..)` で一度記録した絵を、`scene.draw_picture(&picture)` で何度でも
  置けます（今の変換・クリップ・不透明度が掛かります）。描き直さない部分を毎フレーム組み直すときは
  `scene.draw_scene(&kept)` で、手元に残した `Scene` をそのまま置けます。
- **内側の影**: `scene.inner_shadow(rect, radius, ShadowStyle { .. })`（へこんだ面。CSS の `inset` と同じ向き）。
- **背景のぼかし**: `scene.backdrop_blur(rect, radius, blur)` で、それまでに描いたものを角丸矩形の中だけぼかします
  （モーダルのパネルやメニューの後ろのすりガラス。CSS の `backdrop-filter: blur()` に当たります）。
- **文字**: `scene.text_line(&layout, Point::new(x, baseline), Align::End, color)` でベースラインと左右の揃えを
  指定して置けます。`fonts.fit(text, &style, width)` は幅に入るよう「…」で切り、
  `TextStyle::with_letter_spacing(px)` は字間を空けます。
- **独自の GPU 描画を挟む**: `FngEditor::render_gpu` に自分の wgpu の描画（`LoadOp::Load` で重ねる）を書くと、
  `draw` の絵の上、`draw_over` の絵の下に入ります。CPU で描くときは代わりに `draw_without_gpu` が呼ばれます。

### 無音時の停止と書き出し時の音質

**待機中のプラグインは負荷ゼロ。** プラグインの入力が無音（-120 dBFS 未満）のまま、
出力が続きうる時間が過ぎると、Ferritron は `process` の呼び出しをやめて無音を出力します。
入力、ノート、パラメータの変化があれば同じブロックで再開します。ホストにも伝えるので
（VST3 の無音フラグとテール長、CLAP の `CLAP_PROCESS_SLEEP` と `tail` 拡張）、ホスト側も
処理を省けます。出力が続く時間は `Process::tail` で指定します:

```rust
fn tail(&self) -> Tail {
    Tail::Samples((self.decay_seconds * self.rate) as u32)   // a reverb
}
```

- `Tail::Auto`（既定）: 入力と出力がどちらも無音で、ノートも押されていない状態が2秒
  続いたら停止します。ほとんどのエフェクトとインストゥルメントはこれで十分です。
- `Tail::Samples(n)`: 入力が止まってから `n` サンプルで出力が消えます（レイテンシは
  加算されます）。エコーの間隔が2秒を超えうるディレイなどに使います。まだ鳴っている
  音を切ることはありません。
- `Tail::Infinite`: 停止しません（ジェネレーター、テストトーンなど）。

**書き出し時は自動で最高音質。** `ctx.quality()` は、ホストがオフラインでレンダリング
している間（書き出し、バウンス、フリーズ）は `Quality::Best`、ユーザーが再生や編集を
している間は `Quality::Normal` です。ホストが指示したブロックからすぐ切り替わります。
各レベルで何をするかはプラグインが決めます:

```rust
let taps = if ctx.quality().is_best() { 512 } else { 64 };   // oversampling, filter length, ...
```

プロジェクトファイルに `[quality]` を書くと、ユーザーが手動で選べる「音質」スイッチ
（自動 / 標準 / 最高）も付きます。「自動」は上記のルールです。プロジェクトに保存され、
オートメーションはできません。`Setup::quality` で `activate` 時の値がわかるので、
レベルごとに必要なバッファが違う場合は、そこで `Quality::Best` 用に確保してください。

```toml
[quality]
```

テストでは、`Harness::set_offline(true)` で書き出しを開始し、`Harness::sleeping()` で
直前のブロックが停止していたかを確認できます。

### 複数コアの利用

`ctx.parallel_for` は、ボイスなどの独立した処理を複数のコアに分散します:

```rust
ctx.parallel_for(&mut self.voices, |voice| voice.render(frames));   // then mix serially
```

形式がスレッドプールを提供していれば（CLAP の `thread-pool`）ホストのものを使います。
なければ、`[plugin]` に `parallel = true` がある場合に限り、MMCSS の「Pro Audio」優先度に
上げた Ferritron のワーカーを使います。どちらもなければ呼び出したスレッドで実行します。
どの場合も出力は同じです。メモリ確保やブロックは一切せず、別のインスタンスがワーカーを
使っていれば、待たずに呼び出したスレッドで実行します。`parallel = true` がなければ
スレッドは起動しません。

プロセス内のすべての Ferritron プラグインは、DLL や開発元が違っても、**1組**の
ワーカーを共有します。プラグインがそれぞれスレッドを持ち込んで同じコアを奪い合うことを
避けるためです。`ferritron-testhost --shared-runtime A.dll B.dll` で確認できます。

`cargo run --release -p ferritron-bench` で計測できます。16スレッドの PC で、重い32
ボイスが 256 サンプルのブロックあたり 3106 µs から 449 µs（6.9倍）になり、出力は直列
実行と完全に一致しました。

### GPU 処理

`ferritron-gpu` は重い DSP を GPU（wgpu: Vulkan / DX12 / Metal）で動かします。最初の
部品は、レイテンシで分割する長い畳み込み `Convolver` です。最初のタップ（2〜3ブロック分）
は CPU で畳み込むので、レイテンシはありません。長いテールは GPU で、少なくとも1ブロック
先行して分割 FFT 畳み込みで処理するので、IR が長くなってもコストはゆっくりしか増えません。
ホストは毎ブロックでブロックサイズを変えてもかまいません。オーディオスレッドは GPU API を
呼ばず、1つの GPU デバイスをプロセス全体で共有します。

```rust
// in activate():
self.reverb = ferritron_gpu::Convolver::new(&impulse_response, setup.max_block_size)?;
// in process():
self.reverb.process(ctx.io().channel_mut(0));
```

2秒の畳み込みリバーブ [examples/gpu-reverb](examples/gpu-reverb) を参照してください。
RTX 3070、256 サンプルのブロックでの結果（`cargo run --release -p ferritron-bench`）:

| インパルス応答 | CPU で直接畳み込み（1コア） | Ferritron のオーディオスレッド | GPU（並行） | 期限超過 |
|---|---|---|---|---|
| 2 秒（96,000 タップ） | 21.1 ms（予算の 396%） | 115 µs（2.2%） | 256 µs | 400 中 0 |
| 10 秒（480,000 タップ） | 108.7 ms（2037%） | 115 µs（2.2%） | 313 µs | 400 中 0 |

CPU の比較対象は直接畳み込みで、FFT を使う CPU 実装ではありません。GPU の時間の大半は、
ブロックごとに1回の送信と読み戻しにかかる固定コストです。GPU があるブロックに間に
合わなければ、そのブロックは先頭部分だけになり、`missed_blocks()` が数えます。

#### IIR フィルタバンク

IIR フィルタは直列に見えますが、状態は線形漸化式に従うので、`IirBank` はブロックを
並列スキャンで計算します。多数のフィルタチェーン（バイクアッドのレーン）を同時に動かし、
出力先が同じレーンは GPU 上で合算します。モーダル合成、フィルタバンク、多チャンネルの
EQ に使えます。各セクションは数値的に安定な形で実現しているので、結果は CPU 上の
素朴な f32 バイクアッドと同等以上の精度です。係数の変更は転置直接形 II とまったく同じ
ように振る舞います。

```rust
use ferritron_gpu::{Biquad, Lane, RealtimeIirBank};
let lanes: Vec<Lane> = modes.iter()
    .map(|&f| Lane { input: 0, output: 0, sections: vec![Biquad::bandpass(f, 300.0, rate)] })
    .collect();
let mut bank = RealtimeIirBank::new(&lanes, max_block)?; // in activate()
bank.process(&[input], &mut [output]);                   // in process(): never waits
```

IIR は畳み込みのようにレイテンシで分割できません。そこで `RealtimeIirBank` は出力を
`latency()` フレーム（2 × `max_block`）遅らせ、GPU の処理を専用のスレッドで動かします。
それでも GPU が遅れた場合は、CPU 上のバンクのコピーが、GPU が最後のフレームとともに
返した状態から欠けたフレームを計算するので、出力は変わりません。GPU が完全に失敗しても
CPU が処理を続けます。`IirNode` は、CPU が1ブロックを処理できる（予算の半分以内）ときに
これを有効にします。

プロセス内のすべてのリアルタイムバンクは1つの GPU スレッドを共有し、全インスタンスの
待ちブロックを1回の送信にまとめます（オフライン用には `IirBank::process_many` が同じ
ことをします）。同じプラグインを32トラックで、各256フィルタ: インスタンスごとに送信すると
ブロックあたり 5,151 µs（予算の 97%）、まとめると 1,695 µs。リアルタイムでは32個すべてで
ブロックあたり GPU 時間 484 µs、期限超過なしでした。`IirBank` は GPU を待つので、
オフラインレンダリングに向いています。2,000 個のレゾネーターを合算した場合
（`ferritron-bench`）:

| | CPU（1コア） | Ferritron |
|---|---|---|
| リアルタイム、256 サンプルのブロック | ブロックあたり 1,795 µs（予算の 34%） | オーディオスレッドで 6.6 µs、GPU は並行して 270 µs、400 中 0 超過 |
| 10 秒のオフラインレンダリング | 3.36 秒 | 0.061 秒（55倍速） |

モーダルシンセサイザー [examples/gpu-modal](examples/gpu-modal) を参照してください。
16ボイス、各128レゾネーター（合計 2,048）を、ノイズのマレットで励起します。ノートを
離すと、係数の変更をまたいで状態が保たれるので、クリックなしで減衰が短くなります。
GPU がなければ同じフィルタが CPU で動きます。

#### レイテンシの報告

出力を遅らせるプラグインはそれを報告し、ホストが補正します:

```rust
impl Process for MySynth {
    fn latency(&self) -> u32 {
        self.bank.latency() as u32 // read after every activate()
    }
    // ...
}
```

VST3（`getLatencySamples`）と CLAP（`latency` 拡張）がホストに伝えます。

#### オフラインレンダリング

ホストがバウンスや書き出しをするとき、`process` は返った直後にまた呼ばれます。すると
リアルタイム用の GPU 部品は、待てない処理を捨ててしまいます。そこで `Setup::offline` が
VST3 の `processMode` や CLAP の `render` 拡張からそれをプラグインに伝え、GPU 部品は
代わりに待つことができます:

```rust
fn activate(&mut self, setup: &Setup) {
    let mode = ferritron_gpu::Mode::from_offline(setup.offline);
    self.reverb = ferritron_gpu::Convolver::with_mode(&ir, setup.max_block_size, mode).ok();
    // IIR banks: IirBank (waits, no latency) offline, RealtimeIirBank otherwise.
}
```

2秒のリバーブを通した60秒のバウンス（`ferritron-bench`）: リアルタイムモードは 1.25 秒で
終わりますが、11,250 ブロック中 44 でテールが欠けます。オフラインモードは 2.09 秒
（実時間の29倍速）で、何も欠けません。どちらのサンプルもこの方法でモードを切り替えます。
テストでは `Harness::offline` でレンダリングします。

#### ノードグラフと自動配置

`ferritron-graph`（`ferritron_gpu::graph` として再エクスポート）は、ノードをチャンネル
単位でつなぎ、毎ブロック順に実行します。同じ入力に入る信号は合算されます。ノードが
レイテンシ（GPU パイプライン、先読み）を加えると、グラフは他の経路を遅らせて揃え、
合計を `graph.latency()` として報告します。

```rust
use ferritron_gpu::graph::{Gain, Graph, NodeSetup, Policy};
let mut graph = Graph::new(1, 1);
let conv = graph.add(ferritron_gpu::ConvolverNode::new(&ir, &setup)?);
let wet = graph.add(Gain::new(1, 0.3));
graph.connect(Graph::INPUT, 0, conv, 0)?;
graph.connect(conv, 0, wet, 0)?;
graph.connect(wet, 0, Graph::OUTPUT, 0)?;
graph.connect(Graph::INPUT, 0, Graph::OUTPUT, 0)?; // dry, summed
graph.prepare(max_block)?;
graph.process(&[input], &mut [output]);            // audio thread
graph.node_mut::<Gain>(wet).unwrap().set(0.5);     // change a node
```

ノードの配置は計測で決まります。`IirNode` は CPU バンクと GPU バンクを作って両方を
動かし、GPU ポリシーが許す範囲で速いほうを残します:

| ポリシー（`FERRITRON_GPU_POLICY` でプラグインの指定を上書き） | 許可 |
|---|---|
| `off` | CPU のみ |
| `balanced`（既定） | レイテンシが増えない場合のみ GPU |
| `max` | CPU がブロックの 1/8 を超える場合、レイテンシが増えても GPU |

256 サンプルのブロック（`ferritron-bench`）では、リアルタイムの `max` は 256 フィルタ
までを CPU に残し、1,024 以上を GPU に移します。オフラインでは 256 フィルタから GPU が
勝ちます。`examples/gpu-reverb` はグラフとして作られ、`examples/gpu-modal` は `IirNode`
を使っています。

`Graph::placement(id)` は、ノードがどこで動いているか（CPU か GPU か）を返します。`Graph::set_placement(id, device)` で
配置を固定できます。固定すると、ノードは作り直され、グラフは準備し直されます（レイテンシが変わることがあるので、
プラグインは `request_latency` を呼びます）。GPU のノードは、設定ごとに選んだ配置を覚えます。どちらもオーディオスレッドの
外で呼んでください。

GPU が失われると、`IirNode`、`KernelNode`、`MatrixMixerNode` は、次の制御周期（`Graph::process` の呼び出しの始め）から
それぞれの CPU の候補へ切り替わります。状態は引き継がれず、フィルタや遅延の中身は空から始まるので、音に短い切れ目が出ます。
切り替えでレイテンシが変わると `Graph::take_latency_changed()` が一度だけ真になるので、プラグインは `request_latency` を
呼んでください（補償は次の `prepare` まで古いままです）。

`ConvolverNode` には CPU の候補が無いので切り替えません。畳み込みは自分の GPU スレッドで作り直し、失敗したら
5 秒ごとに再試行します。

グラフを `prepare` するとき（プラグインの `activate` で呼ぶ場合）、各ノードの `revive` が呼ばれます。
`ferritron-vulkan` の `PersistentModalBank::revive` と `TensorMixer::revive` は、失われたデバイスの後でバンクや
ミキサーを作り直し、作れれば GPU へ戻します（作れなければ CPU の候補のまま）。これらに 5 秒ごとの再試行はありません。

どれも確かめたのは、手で立てた「失われた」印だけです。実際のデバイス喪失は起こしていないので、実機では確かめていません。

#### GPU ステージの融合

GPU 部品はどれもブロックごとに固定コスト（アップロード、送信、待機、読み戻し）を払います。
直列のバンクは代わりに1つのチェーン `IirBank::chain(&[&a, &b, &c], max_block)` に
できます（`RealtimeIirBank::chain`、`CpuIirBank::chain`、`IirNode::chain` も）。ステージ
`k` はステージ `k - 1` の出力を読み、信号は GPU 上に留まり、チェーン全体で往復は1回です:

| 1,024 レゾネーター → 16 チャンネル EQ → ステレオ、256 サンプルのブロック | 別々のバンク | 融合したチェーン |
|---|---|---|
| ブロックあたりの GPU 時間（オフライン） | 559 µs（往復3回） | 224 µs（往復1回） |
| リアルタイムのレイテンシ | 1,536 サンプル | 512 サンプル |

グラフはこれを自動で行います。あるノードがチャンネルごとに次のノードだけに出力している
場合、`prepare()` が2つに融合を求めます（`Node::fuse`）。直列の IIR ノードは1つのチェーンに
なり（全体として配置し直されます）、直列のゲインは1回の乗算になります。融合されたノードの
ID はそのまま使えます: `graph.node_mut::<IirNode>(eq).set_lane(2, ...)` は、そのノードの
レーン 2 に届きます。`graph.set_fusion(false)` で無効にできます。重い IIR ノード（各 1,024
フィルタ）を3つ直列にすると、融合なしはブロックあたり 725 µs・レイテンシ 1,536 サンプル、
融合ありは 315 µs・512 サンプルでした。

#### Slang カーネル: 一度書けば CPU でも GPU でも動く

カーネルは1つの Slang 関数で、各チャンネルの各サンプルに対して呼ばれます:

```slang
// kernels/drive.slang
float process(float x, KernelArgs args)
{
    float drive = max(args.values[0], 1e-6);
    return tanh(x * drive) / tanh(drive) * args.values[1];
}
```

`ferritron-slang` はこれをビルドスクリプトで、GPU 用に WGSL へ、CPU 用に C++ へ
コンパイルします（C++ はコンパイルしてプラグインにリンクされます）:

```rust
// build.rs
fn main() {
    ferritron_slang::compile("drive", "kernels/drive.slang").unwrap_or_else(|e| panic!("{e}"));
}
// lib.rs
let node = ferritron_gpu::KernelNode::new(ferritron_gpu::slang_kernel!(drive), 2, &setup);
```

`KernelNode` は両方を計測して速いほうを動かします（GPU はオフラインレンダリングで提案
されます）。プラグインの SDK と同様、Slang は同梱していません。
https://github.com/shader-slang/slang/releases からリリースをダウンロードし、
`SLANG_DIR` を設定してください。[examples/slang-drive](examples/slang-drive) を参照して
ください。

#### Ferritron Chain: 1つのグラフにモジュールを並べる

DAW 内のプラグインは CPU 上で音声を受け渡すので、GPU プラグインはそれぞれ往復のコストを
払います。1つのプラグインに組み込んだモジュールは、代わりに1つのグラフを共有します。
`Module` がノードを追加し、`Graph::chain` がモジュールを直列につなぎ、融合は境界を越えて
働きます。[examples/gpu-chain](examples/gpu-chain)（共鳴ボディ 1,024 フィルタ、トーン EQ、
レベル）を参照してください。ボディとトーンは1つの GPU チェーンとして動きます。

#### オフラインのバッチ、状態を持つカーネル、多数のインスタンス

- `ferritron_graph::Batched::new(node, 8192)` は、ホストのブロックサイズに関係なく
  8192 フレームのバッチでノードを動かし、バッチをレイテンシとして報告します。オフライン
  レンダリングではバッチごとに GPU 往復1回です（4000 レゾネーターで、256 のホスト
  ブロックより 4.8 倍速）。
- Slang カーネルは、ブロックをまたいでチャンネルごとの状態を持てます:
  `float process(float x, KernelArgs args, inout KernelState state)` を
  `slang_kernel!(name, stateful)` で結び付けます。直列のカーネルノードは1つのチェーンに
  融合されます（ブロックあたり往復1回）。
- プロセス内のすべての畳み込みは1つの GPU スレッドを共有し、全インスタンスの期限の来た
  処理をまとめて送信します。

#### パーシステントカーネル、Tensor コア、RT コア

`ferritron-vulkan` クレートは、wgpu ではできないことを、wgpu と同じ Vulkan デバイス上で
追加します（2つ目のキューを使うので、両方が並行して動きます）。シェーダーは Slang で
書かれていますが、SPIR-V をリポジトリに置いてあるので、ビルドに Slang は不要です。

```rust
// A persistent kernel: the GPU in real time at 64-sample blocks, no latency.
let modes = IirNode::new_low_latency(&lanes, &setup);       // opt-in, see below
// Tensor cores: hundreds of channels mixed to hundreds of channels.
let mut mixer = MatrixMixerNode::new(256, 256, &setup);      // CPU or Tensor cores, measured
mixer.set_gain(out, input, 0.5);
// RT cores: a room's impulse response from its geometry.
let mut room = ferritron_gpu::room::Room::shoebox([10.0, 8.0, 4.0], 0.15);
room.add_box([2.0, 2.0, 0.0], [3.0, 3.0, 1.0], 0.3);
let (energy, tracer) = ferritron_gpu::room::energy_response(&room, &trace);
let ir = ferritron_gpu::room::impulse_response(&energy, 64, 1);
```

- **パーシステントカーネル**（`IirNode::new_low_latency`）: カーネルが GPU 上に常駐し、
  各ブロックをメモリ経由で受け取ります。RTX 3070 で 64 サンプル × 2048 レゾネーターが
  46 µs（中央値、99パーセンタイルで 49 µs）。音声の動作中は GPU の一部を待機に使い続け、
  コンピューター上の他の GPU 処理を遅くするので、明示的に有効にする必要があり、
  コンピューターごとに1つです。
- **Tensor コア**（`MatrixMixerNode`、`TensorMixer`）: 協調行列を使い、積は f16、和は
  f32（有効数字約3桁）です。256×256 チャンネル × 512 フレームで、GPU は 0.35 ms、CPU は
  4 ms。
- **RT コア**（`room`）: 部屋の加速構造に対するレイクエリ、または CPU 上の同じアルゴリズム。
  家具のある 1,116 三角形の部屋で、GPU は 2 ms、CPU は 5.8 秒。残響時間はセイビンの式と
  一致します。

### C++ でプラグインを書く

`ferritron.hpp`（C++20、ヘッダのみ、`ferritron_abi.h` の隣）は、クラスを Ferritron
プラグインにします。各形式のアダプタは他のプラグインと同じように扱います:

```cpp
#include "ferritron.hpp"

struct Gain {
    static constexpr ferritron::Info info{"com.example.gain", "Gain", "Example", "1.0.0"};
    // key, name, unit, min, max, default, steps (0 = continuous)
    static constexpr ferritron::Param params[]{{"gain", "Gain", "dB", -60.0, 12.0, 0.0}};

    void process(ferritron::Block& block) {
        float g = ferritron::db_to_gain(block.param(0));
        for (auto channel : block.channels())
            for (float& s : channel) s *= g;
    }
};
FERRITRON_PLUGIN(Gain)
```

Rust のプラグインと同様に、パラメータの変更は正確なサンプルで反映され、バイパス
パラメータが追加され、状態が保存され、デノーマルは切り捨てられ、例外が ABI を越える
ことはありません。パラメータ ID とクラス ID は Rust と同じ方法で計算されます。小さな
Cargo クレートが C++ をコンパイルし、形式のアダプタをリンクします:
[examples/cpp-gain](examples/cpp-gain) を参照してください。（MSVC 14.50 はパラメータ表の
指示付き初期化子でクラッシュするので、位置による初期化を使ってください。）

### C# でプラグインを書く

`bindings/csharp/Ferritron.cs` は、C# のクラスを Ferritron プラグインにします。NativeAOT で
ネイティブライブラリとしてビルドされます（ユーザーに .NET のインストールは不要です）:

```csharp
public sealed class Gain : Plugin
{
    static readonly PluginInfo Info = new("com.example.gain", "Gain", "Example");
    static readonly Param[] Params = { new("gain", "Gain", "dB", -60, 12, 0) };

    public override void Process(in Block block)
    {
        float g = Dsp.DbToGain(block.Param(0));
        for (int c = 0; c < block.Channels; c++)
            foreach (ref float s in block.Channel(c)) s *= g;
    }

    [ModuleInitializer]
    internal static void Register() => Host.Register<Gain>(Info, Params);
}
```

このライブラリは*コンパニオン*です。プラグイン本体は、形式のアダプタと
`ferritron_core::companion_plugin!("Gain.dll")` を持つ小さな Rust クレートで、プラグインの
フォルダからライブラリを読み込みます。`cargo ferritron bundle` がそこへコピーします
（プロジェクトファイルの `[companion] files`）。`Process` ではメモリを確保しないでください
（オーディオスレッドでガベージコレクタを動かさないため）。
[examples/csharp-gain](examples/csharp-gain) を参照してください。.NET SDK（8 以降）と、
Windows で NativeAOT を使うには Visual Studio の C++ ツールが必要です。

独自のランタイムを持つ他の言語（Python など）も、`ferritron_plugin_entry` をエクスポート
するコンパニオンライブラリとして同じ方法で組み込めます。

### Blood でプラグインを書く（実験的）

`bindings/blood/ferritron.blood` は、[Blood](https://blood-lang.org) のパッケージを Ferritron プラグインに
します。C++ や C# と同じく、C ABI は Blood 側が実装します:

```text
// blood/plugin.blood
namespace plugin

pub const INFO: ferritron.PluginInfo =
    ferritron.PluginInfo { id: "com.example.gain", name: "Gain", vendor: "Example" }
pub const PARAMS: [ferritron.Param; 1] = [
    ferritron.Param { key: "gain", name: "Gain", unit: "dB", min: -60.0, max: 12.0 },
]

pub struct Plugin {}

pub fn Plugin.new(_setup: ferritron.Setup) -> Plugin { Plugin {} }

impl ferritron.Process for Plugin {
    fn process(mut _p: Self, block: ferritron.Block, mut audio: ferritron.Audio) {
        let gain = ferritron.db_to_gain(block.params[0])
        for c in 0..audio.channels() {
            let samples = audio.channel(c)
            for s in mut samples { s *= gain }
        }
    }
}
```

パラメータの変更は正確なサンプルで反映され、バイパスパラメータが追加され、状態が保存されます。
`audio` はホストのバッファそのもので、コピーはしません。ノートは `block.notes`、サイドチェインは
`block.sidechain(c)`、テンポや再生位置は `block.transport` にあります。`reset` と `latency` は必要なときだけ
書きます。添字の範囲外などで Blood がトラップすると、そのインスタンスは次にホストがアクティブにするまで
無音になります。`process` ではメモリを確保しないでください。

`Param` に `smooth_ms: 10.0` を書くと値が直線的に滑らかに変わり、`block.param_at(index, sample)` で
サンプルごとに読めます。`log: true` は対数スケール、`choices: "Off|Low|High"`（`steps: 2`）は選択肢の名前です。
CC やピッチベンドなどの MIDI は `block.midi` に届きます。エフェクトで受け取るには `PluginInfo` に
`midi_input: true` を書きます。`tail` で余韻の長さをサンプル数で返せます。書かなければ「不明」としてホストに伝わります。

バイパスは即座に切り替わり（クロスフェードとレイテンシーの補正はありません）、解除するとプラグインの `reset` を
呼んでから処理を再開します。

C# と同じく、ライブラリは*コンパニオン*です。プラグイン本体は、形式のアダプタと
`ferritron_core::companion_plugin!("Gain.dll")` を持つ小さな Rust クレートで、`build.rs` の
`ferritron_blood::build("blood", "Gain")` がライブラリをビルドします。
[examples/blood-gain](examples/blood-gain) と [examples/blood-synth](examples/blood-synth) を参照してください。
シンセは Blood 0.0.23 の `pkg/audio` からスカラー版の `fast_sin01` と `wrap01` を同梱します
（MIT、`blood/LICENSE.audio`）。公式の `.Blood` 依存ではパッケージの取得と、依存先への許可と
プラグイン自身の両方に `.Fs` が必要なためです。同梱版はオフラインでビルドでき、権限は空のままです。

HTML エディタを埋め込む場合はシェルに `ferritron-web` と `ferritron-macros` を追加し、
blood-gain と同様に `[view]` を設定します。エントリのマクロを
`ferritron_macros::companion_web!("Gain.dll", &[("gain", Float), ("invert", Bool)]);`
に替え、バイパス以外の各キーを一度ずつ指定します。開くときに ID とステップ数を照合します。
範囲、名前、単位、値変換、表示文字列はライブラリから取得します。刻み幅 1 の整数は `Int`、
0 始まりで各項目の表示名を返す列挙型は `Enum` です。バイパスは `ferritron.builtins["ferritron.bypass"]` で参照できます。
ホストのプロセス内で動作し、`preload` 設定に従います。Rust インスタンスがないため `instance` は null、
`send` は何もせず、メッセージとストリームの通知は届きません。`t` はキーを返すため翻訳は UI 側で用意します。
同じ仕組みを他言語の Ferritron ABI コンパニオンにも使えます。

ZKR の画面を使う場合は、シェルに `zkr-ferritron` と `ferritron-macros` を追加し、
`zkr_ferritron::companion_zkr!("Gain.dll", "ui/main.zkr", &[("gain", Float), ("invert", Bool)]);`
と書きます。音声処理は Blood のままです。[設定と制限](docs/zkr.md#companion)、
ZKR リポジトリの `examples/blood-gain` を参照してください。HTML と ZKR のどちらも、
ライブラリとキーや種類が合わないときは `%TEMP%/ferritron-companion.log` に理由を記録します。

コンパイラは同梱していません。[Blood を入れて](https://github.com/anomalyco/blood) PATH に置くか、環境変数
`BLOOD` に `blood` の場所を設定してください。見つからなければ警告を出してビルドを続け、プラグインは空に
なります。Windows では LLVM（Clang、lld-link）と Visual Studio の C++ ツールも必要です。古い CPU でも動くように
x86-64 の基本命令だけでビルドします。`BLOOD_CPU=x86-64-v3` にすると AVX2 を使い、速くなることがあります。

Blood は 1.0 より前で互換性の約束がなく、公式に製品での使用を勧めていません。Blood 0.0.23 と Windows x64 だけで
確認しました。macOS と Linux は未確認です。モノラルとステレオに対応します。MIDI 出力、
ノートエクスプレッション、WebAssembly、iOS、Android にはまだ対応していません。

### ARA 2（Audio Random Access）

ARA ホスト（Studio One、Cubase、Logic、REAPER など）は、オーディオファイル全体を
プラグインに渡し、そのリージョンがどこで再生されるかを伝えます。そのためプラグインは
ファイルのどの部分にもいつでもアクセスできます。ピッチ・タイム編集、修復、解析の
ツールに必要な機能です。

```toml
[plugin]
url = "https://example.com/my-plugin"   # required by ARA

[ara]
```

```rust
use ferritron::ara::{AraRender, Source};

impl AraRender for MyPlugin {
    // Called for each part of a playback region inside the block.
    fn render_region(&mut self, params: &Params, source: &Source, start: i64, out: &mut [&mut [f32]]) {
        source.copy_to(start, out);   // or anything: source.channel(c) is the whole file
    }
}
```

`ferritron = { ..., features = ["ara"] }` と、`ARA_SDK_DIR` に置いたご自身の ARA SDK
（`git clone --recursive https://github.com/Celemony/ARA_SDK`、Apache 2.0。Ferritron には
同梱していません）で使えます。これにより、VST3 アダプタは「ARA Main Factory Class」と
`IPlugInEntryPoint2` を、CLAP アダプタは ARA のファクトリとプラグイン拡張を提供します。
Ferritron はホストが有効にした各オーディオソースをメモリに保持し、リージョンの音声は
通常の入力と同じようにプラグインの `process` を通ります。`[ara]` がなければ ARA 関連は
何もリンクされません。どちらのアダプタもモノラルのバスを受け付けます（ARA ホストは
モノラルのファイルをそのようにレンダリングします）。
[examples/ara-reverse](examples/ara-reverse) はファイルを逆再生します。

**タイムストレッチと解析。** ホストはリージョンを時間方向に伸縮できます（ピッチは
変わりません）。`render_stretched` には既定の実装があり、グレイン同士を揃える（波形の
類似度による）グラニュラーストレッチです。伸縮したタイムラインに追従できない
プラグイン（逆再生のサンプルなど）は `const TIME_STRETCH: bool = false` で無効にできます。
`const ANALYZES_NOTES: bool = true` を設定したプラグインは、各オーディオファイルのノート
（ピッチ、レベル、開始と長さ。ピッチエディタが表示するもの）をホストに渡します。
`analyze_notes(source)` にはモノフォニックのソース向けの既定の実装
（`ferritron::ara::detect_notes`、YIN）があり、バックグラウンドのスレッドで動きます。
伸縮はリージョン全体で線形です。テンポに追従する伸縮
（`kARAPlaybackTransformationTimestretchReflectingTempo`）には対応していません。
[examples/ara-stretch](examples/ara-stretch) は両方の既定の実装を使っています。
どちらのサンプルも、ARA SDK の `ARATestHost` のすべてのケースに VST3 と CLAP で合格します。

#### 制限

- **サンプルレート。** ブリッジは、音声ファイルのサンプルレートがホストのサンプルレートと同じ区間だけを描きます。違うファイル（例: 48 kHz のプロジェクトに置いた 44.1 kHz のファイル）は無音になります。Ferritron は再標本化をしません。
- **メモリ。** 音声ファイルは全体をメモリに読みます。大きさは「チャンネル数 × サンプル数 × 4 バイト」です（1 時間のステレオ、48 kHz で約 1.4 GB）。読めなかったファイルの区間は無音になります。
- **最大のブロック。** ホストが告げた最大のブロック長より長い区間は描かれず、無音になります（それより長いブロックで起きます）。

### クラッシュの隔離

既定では、プラグインのコードで起きたパニックは捕捉され、プラグインは無音を出力します。
本当のクラッシュ（アクセス違反、ネイティブライブラリ）から守るには、プラグインを専用の
プロセスで動かします:

```toml
[isolation]
mode = "process"      # default: "guarded" (in-process)
share = "plugin"      # default: instances of the plugin share one process; "instance": one each
pipeline = false      # true: blocks run one block late, in parallel with the host
```

プラグインのプロセスが落ちても、ホストは動き続け、プラグインは無音を出力します。新しい
プロセスが自動で起動し、同じパラメータで処理が再開します（通常は 0.5 秒以内）。子
プロセスは Windows の `rundll32` で起動した同じプラグインのライブラリなので、追加で
配布するものはありません。`FERRITRON_ISOLATION=process|guarded` で設定を上書きできます。
分離したプラグインのエディタは専用のプロセスで開く（「別プロセスのエディタ」を参照）
ので、エディタがクラッシュしても音は途切れません。

- **共有**: 既定では、1つのホスト内のプラグインのインスタンスはすべて1つのプロセスで
  動き（インスタンスごとに1スレッド）、メモリを節約します。その場合、クラッシュすると
  プロセスが再起動するまで全インスタンスが無音になります。`share = "instance"` で
  インスタンスごとに専用のプロセスになります。
- **パイプライン**: 既定では、ホストはブロックごとに処理を待ちます（レイテンシは増え
  ませんが、ブロックごとにプロセス間の往復が1回あります）。`pipeline = true` にすると、
  ホストが先に進む間に子プロセスがブロックを処理します。出力は1ブロック（ホストの最大
  ブロックサイズ）遅れ、レイテンシとしてホストに報告されます。
- 子プロセス内のプラグインが報告する**レイテンシ**はホストに届きます（パイプラインの
  ブロック分が加算されます）。
- **ホットリロード**は分離したプロセス内でも動きます。開発用バンドルは、再ビルドした
  コードをそこで読み込み直します。
- `FERRITRON_ISOLATION_SHARE=plugin|instance` と `FERRITRON_ISOLATION_PIPELINE=0|1` で
  プロジェクトファイルの設定を上書きできます。
- **待ち時間の上限**: ホストが 1 ブロックを待つのは、通常 250 ms までです。オフライン描画
  （書き出しなど）の間は 30 秒まで、`activate` の後の最初のブロックは 5 秒まで待ちます。

Windows と macOS に対応しています。Windows では子プロセスは `rundll32` で動くプラグインの
ライブラリで、macOS では小さなヘルパー `ferritron-host` です。`cargo ferritron bundle` が
これを各バンドルの `Contents/Helpers` にコンパイルします（そこではシグナルは名前付き
FIFO を通ります）。サンドボックス化されたホストはこれを起動できないので、分離した
Audio Unit はサンドボックス非対応と申告します。
[tools/crash-fixture](tools/crash-fixture) は実際にクラッシュするプラグインで、試すのに
使えます:

```bash
ferritron-testhost "target/bundled/Ferritron Crash Fixture.vst3" --seconds 3 --pulse-param-at 1
```

#### WebAssembly サンドボックス（分離レベル 2）

`wasm32-wasip1` 向けにビルドしたプラグインは、ホスト内の wasmtime サンドボックスで
動かせます。`ferritron-wasm` がゲストのモジュールの上に C ABI を実装します。ゲストは
ファイル、環境変数、ネットワークにアクセスできず、内部でのクラッシュや 500 ms を超える
呼び出しは、そのプラグインを無音にするだけです。プラグイン本体はモジュールを埋め込む
小さなクレートです:

```rust
ferritron_wasm::wasm_plugin!(include_bytes!(concat!(env!("OUT_DIR"), "/guest.wasm")));
```

[examples/wasm-sandbox](examples/wasm-sandbox) を参照してください。
[examples/wasm-crusher](examples/wasm-crusher)（試すための `crash` と `hang` スイッチ付きの
ビットクラッシャー）を動かします。`rustup target add wasm32-wasip1` が必要です。

### MCP による AI からの操作

プラグインは、Model Context Protocol を通じて AI クライアント
から操作できます。MCP を知らない DAW の中でも使えます。1つのハブがコンピューター全体を
担当するので、AI クライアントに stdio の MCP サーバーとして次のコマンドを一度登録すれば、

```bash
ferritron-mcp
```

どの DAW の中でも、許可したすべての Ferritron プラグインに届きます。プラグインは
プロジェクトファイルの `[mcp]` で参加し、**AI アクセス**スイッチを持ちます。新しい
インスタンスではすべてオフです。ユーザーがスイッチをオンにしたインスタンスだけがハブに
接続します（どの DAW のプロセス、どのトラックにいるかも報告します）。AI クライアントは
それらの一覧を取得し、パラメータを読み書きし（エディタでの編集と同じように DAW に
伝わります）、プラグインの前後の音声をレベル付きの WAV ファイルとして取得できます。
ハブは 127.0.0.1 だけで待ち受け、ユーザーの Ferritron フォルダにあるトークンを持っていることを
証明したプロセスだけを受け入れます。トークンそのものは送りません。ハブ、プラグイン、ブリッジは
HMAC-SHA256 のチャレンジと応答で互いにトークンを持っていることを確かめるので、ポートで待つ
別のプログラムはトークンを得られません。Unix ではトークンのファイルは所有者だけが読めます。別の AI クライアントが2つ目の `ferritron-mcp` を起動すると
最初のハブに中継するので、ハブは常に1つです。

ツール: `list_plugins`、`get_parameters`、`set_parameter`、`capture_audio`。

### リソースの共有

多くのトラックに挿した同じプラグインや、同じ開発元の複数のプラグインは、同じ
インパルス応答、ウェーブテーブル、サンプルを読み込むことがよくあります。
`ferritron::share` はそれらを一度だけ作ります:

- `share::cached(key, build)`: このプラグインライブラリのインスタンス間で、どれかが
  保持している間共有される値（`Arc`）。
- `share::bytes(name, build)`: 名前付き共有メモリ上の読み取り専用のバイト列で、
  セッション全体で一度だけ作られます。他のプラグインライブラリや他のプロセス（2つ目の
  DAW、DAW のプラグインサンドボックス）も同じ物理メモリを参照します。最後の利用者が
  いなくなると OS が解放します。

GPU 上では、同じインパルス応答を使う畳み込みはそのスペクトルを自動で共有します。

### DirectLink: プラグイン同士の通信

Ferritron のプラグインは **DirectLink** チャンネルで値をやり取りできます。たとえば、
エフェクトの後ろのプラグインが前のレベルを必要とするゲインマッチのペアです:

```rust
let link = ferritron::directlink::DirectLink::open("com.example.gainmatch", "group 1")?; // in activate
let level = link.port("level").unwrap();
level.publish(&[ms]);                       // audio thread: never blocks
if let Some(r) = level.read(&mut v) { /* r.age tells how fresh */ }
```

チャンネルは名前付き共有メモリの小さな領域です。プラグインライブラリやプロセスをまたいで
動き、最後の利用者がいなくなると OS が解放します（クラッシュ後も何も漏れず、宙に浮く
こともありません）。書き込みと読み取りはロックもメモリ確保もせず、複数の書き手がいても
値が壊れることはありません。チャンネル名をパラメータか状態に保存しておけば、
プロジェクトを開き直したときに相手と自動でつながります。
[examples/gain-match](examples/gain-match) を参照してください。

### MegaLink: プラグインとプロセスをまたぐデータの流れ

DirectLink は 1 つのポートに float 64 個までの小さな値を運びます。音声のブロックや解析データの
ような**流れ**を運ぶには **MegaLink** を使います。録画アプリにマスターの音を渡す、別プロセスの
解析器にサンプルを送る、といった用途です:

```rust
use ferritron::megalink::{MegaLink, as_bytes};

// activate: 1 MiB は 48 kHz ステレオ f32 で約 2.7 秒分
let link = MegaLink::open("com.example.recorder", "take 1", 1 << 20)?;
let writer = link.writer().expect("another writer holds the channel");
// オーディオスレッド: ブロックの 2 チャンネルを 1 つのレコードとして（つなげ直さずに）書く
writer.write(TAG_AUDIO, &[as_bytes(left), as_bytes(right)]);

// 別プロセス（録画アプリなど）
let mut reader = MegaLink::join("com.example.recorder", "take 1")?.reader();
let mut buf = vec![0u8; reader.max_record()];
while let Ok(Some(rec)) = reader.read(&mut buf) { /* rec.tag, rec.time_ns, rec.seq, &buf[..rec.len] */ }
```

- チャンネルは DirectLink と同じく名前空間とチャンネル名で決まり、名前付き共有メモリの
  リングを 1 つ持ちます（4 KiB〜1 GiB、2 の累乗。最初の利用者が決め、後から来た側は
  `join` でその大きさを使います）。最後の利用者がいなくなると OS が解放します。
- 書き手は 1 つです。書き込みは待たず、ロックもメモリ確保もしないので、オーディオスレッドで
  使えます。1 つのレコードはタグ、時刻、通し番号と、リングの半分までのバイト列です。
- 読み手はいくつでも、それぞれの速さで読めます。書き手は読み手を待ちません。リング 1 周分
  より遅れた読み手は最新の位置へ飛び、失ったレコード数（`lost_records`）を知ります。
  書き換えの途中のレコードを返すことはありません。
- 時刻 `now_ns()` はマシン全体で共通の単調な時計です（Windows は `QueryPerformanceCounter`、
  Unix は `CLOCK_MONOTONIC`）。別プロセスの映像フレームなどと時刻を合わせられます。
- `writer.has_reader(d)` で読み手がいるかを、`link.has_writer(d)` で書き手がいるかを確かめ
  られます。書き手のプロセスが手放さずに終わった（クラッシュした）ときは、次の `writer()`
  がそれを置き換えます。
- `megalink` は既定で有効な feature です（`default-features = false` のときは
  `cargo ferritron sync` がソースを見て足します）。

### インストゥルメント

`[plugin]` に `kind = "instrument"` を設定します。プラグインは音声入力の代わりにノートを
受け取ります。`ctx.notes()` には、そのブロックのノートオン／オフがサンプル位置付きで
入っています。16ボイスのサインシンセ [examples/sine-synth](examples/sine-synth) を参照して
ください。

```rust
for note in ctx.notes() {
    match note.kind {
        NoteKind::On => { /* start a voice at note.offset: note.key, note.velocity */ }
        NoteKind::Off => { /* release it */ }
    }
}
```

声の終わり: CLAP のホストには、各声の終わり（`NOTE_END`）をノートオフが届いた時点で Ferritron が
返します。ホストはそれで、その声の変調を解放できます。リリースの尾があるプラグインは
`Process::REPORTS_VOICE_END = true` にし、尾が終わったときに `ctx.voice_ended(offset, voice, note_id)`
を自分で呼びます。ホストの `NOTE_CHOKE` はノートオフとして届きます。同じキーで重なったノートの声は
名乗りません。`VoiceMods` は、離した声の変調を `end(id)` を呼ぶまで保つので、リリースの間も変調が
効きます。新しいノートは空いている声を使い、空きが無いときは離した声を使います。

### スタンドアロンアプリ・スマートフォン・Web・LV2・AAX

1つのプラグインが、DAW 向けの形式に加えて、それだけで動くアプリ、iPhone / iPad の
AUv3、Android アプリ、ブラウザの WAM にもなります。どれも同じパラメータのキー・状態・
翻訳・エディタ（HTML/JS）を使います。

| 出力 | コマンド | 結果 |
|---|---|---|
| スタンドアロン（Windows） | `cargo ferritron bundle gain` | `target/bundled/<名前>/<名前>.exe` |
| スタンドアロン + AUv3（macOS） | `cargo ferritron bundle gain`（Mac）または `--target aarch64-apple-darwin` | `<名前>.app`（中に `<名前> AUv3.appex`） |
| iPhone / iPad（アプリ + AUv3） | `cargo ferritron bundle gain --target ios`（Mac と Xcode が必要） | `<名前>.app` |
| Android | `cargo ferritron bundle gain --target android`（エミュレータは `x86_64-linux-android`） | `<名前>.apk` |
| Web（WAM 2.0） | `cargo ferritron bundle gain --target web` | `<名前>.wam/` |
| LV2 | `cargo ferritron bundle gain` | `<名前>.lv2/` |
| AAX | `features = ["aax"]` と `AAX_SDK_DIR` を設定して `cargo ferritron bundle gain` | `<名前>.aaxplugin` |

- **スタンドアロン**（機能 `standalone`、既定で有効）: 既定のオーディオ出力（エフェクトは
  入力も）とすべての MIDI 入力で動き、プラグインのエディタをウィンドウに出します。状態は
  Ferritron のデータフォルダの `standalone/<プラグイン ID>.state` に保存され、次回の起動で
  戻ります。`ctx.midi_out` の MIDI は、Windows と Linux では `standalone/midi-out.txt` の 1 行目に書いた名前の MIDI 出力へ送ります（環境変数 `FERRITRON_MIDI_OUT` でも指定できます）。見つかった MIDI 出力の名前は `standalone/midi-out-ports.txt` に書かれるので、そこから選んでコピーできます。何も指定しなければ送りません。アプリの実行ファイルは `cargo ferritron` がコンパイルする小さなランチャーです
  （Windows では Visual Studio Build Tools の C コンパイラを使います）。
  制限: ノートオン・オフ以外の MIDI（コントローラ、ピッチベンド、プレッシャー）、トランスポート、
  サイドチェーン入力はプラグインに渡しません。入出力は 2 チャンネル固定です。
- **Android**: AAudio で低遅延に動くアプリです（Android 9 以上）。エディタは WebView の中で
  動き、ページからは DAW の中と同じ `window.ferritron` が使えます。HTML/JS のエディタが
  ないプラグインには、パラメータから作った画面（インストゥルメントは鍵盤つき）が出ます。
  MIDI 機器も使えます。必要なもの: Android NDK（`ANDROID_NDK_HOME`、または
  `C:\Ferritron\SDK\ndk\<版>`）、Android SDK（`ANDROID_HOME`）、JDK 17〜21（d8 が動く版を
  `FERRITRON_ANDROID_JDK`・`JAVA_HOME`・Android Studio の JDK・`PATH` から選びます）。
  `rustup target add aarch64-linux-android`。APK はデバッグ鍵で署名されます。公開用には
  `FERRITRON_ANDROID_KEYSTORE` と `FERRITRON_ANDROID_KEYSTORE_PASS`、`FERRITRON_ANDROID_KEY_ALIAS`
  を設定します。Gradle は使いません。
- **iPhone / iPad**: AUv3（GarageBand、AUM、Cubasis、Logic Pro for iPad などが読み込む唯一の
  形式）と、それを入れるアプリです。AUv3 は AU v2 と同じコード（`ferritron-au`）をアプリ拡張の
  中に登録し、`AUAudioUnitV2Bridge` で渡します。Apple の iOS SDK は Mac でしか使えない規約の
  ため、ビルドには Mac と Xcode が必要です。実機に入れるには署名用の ID
  （`FERRITRON_CODESIGN_IDENTITY`）とプロビジョニングプロファイルが必要です。
- **Web（WAM 2.0）**: プラグインを WebAssembly（`wasm32-wasip1`。
  `rustup target add wasm32-wasip1`）にして、AudioWorklet で動かす Web Audio Module です。
  `<名前>.wam/` を Web サーバーに置くと、WAM 2.0 のホストが `index.js` を `import()` して使えます。
  同じフォルダの `index.html` はブラウザで試せるページです（テスト音・マイク・ファイル、
  インストゥルメントは鍵盤）。オートメーションと MIDI はサンプル単位で届きます。ページは
  `file://` では動かないので、`python -m http.server` などで開いてください。
- **LV2**（機能 `lv2`、既定で有効。SDK 不要）: パラメータごとのコントロールポート、MIDI、
  状態、レイテンシ、書き出し（freewheel）に対応します。Turtle（`manifest.ttl`、`plugin.ttl`）は
  プロジェクトファイルから生成されます。エディタは Windows と macOS で出ます。
  プラグインは MIDI 出力のポート（`midi_out`）を持ち、`ctx.midi_out` の内容を送ります。
  LV2 ではコントロールポートの値はホストのものです。プラグインが自分で変えたパラメータ
  （`InstanceHandle`、MCP）は、ホストへは通知されません。プラグインの中から選んだプリセット
  （`load_values`、`presets::load`）は、プロジェクトの保存と読み込みの後も残ります。
  ホストの画面のつまみは、利用者が動かすまで古い値を表示することがあります。
- **AAX**（機能 `aax`、既定では無効）: Avid の AAX SDK は登録した開発者だけが入手できるため、
  ご自身で入手して `AAX_SDK_DIR` に置いてください（見つからないときは警告を出し、AAX なしで
  ビルドします）。Pro Tools は PACE の wraptool で署名したプラグインだけを読み込みます
  （Pro Tools Developer は未署名でも読み込みます）。AAX DSP、AudioSuite、サイドチェーン、
  ステレオより多いバスは対象外です。

### DAW なしでのテスト

`ferritron::testing::Harness` は、ホストと同じ経路（サンプル単位のオートメーション、
バイパス、ノート、状態）でプラグインを動かします:

```rust
let mut h = ferritron::testing::Harness::<Gain>::new(48_000.0, 512);
h.set_param("gain", -6.0);
h.automate(32, "gain", 0.0);     // change at sample 32
let (mut l, mut r) = ([1.0; 64], [1.0; 64]);
assert!(h.process(&mut [&mut l, &mut r]));
```

### インスタンス・トラック・ストア

各インスタンスは `InstanceHandle` を持ちます。プラグインは `Process::init`（と
`ctx.instance()`）で、GPU エディタは `ui.instance()` で、Web エディタは
`ferritron.instance` で受け取ります。`ferritron::instances::<P>()` で、同じプロセス内の
そのプラグインのインスタンスを列挙できます。

- `id()`: プロジェクトに保存される ID。トラックを複製すると新しい ID になります。
- `track()`: ホストが伝えるトラックの名前・色・位置。
- `begin` / `set` / `end` / `edit`: オーディオスレッド以外のどのスレッドからでも
  パラメータを変え、ホストにオートメーションとして記録させます。インスタンスも起こします
  （`wake()` 単体でも可）。
- `store()`: プロジェクトに保存されるキーバリュー（文字列・バイト列）。
- `on_message` / `post`: Web エディタの `ferritron.send` / `ferritron.onMessage` と JSON をやり取り。

[examples/instances](examples/instances) を参照してください。プラグインとエディタが
ホストのプロセス内にあるときだけ使えます（`[isolation]` やエディタの別プロセス化では不可）。

`[vst3] controller_id` を指定すると、VST3 のコントローラのインスタンスは `instances::<P>()` の一覧と
MCP に出ません。ホストが同じプロセスでプロセッサとコントローラをつなげば、エディタはプロセッサ側の
インスタンスにつながり、`[streams]`、`store`、`on_message` もプロセッサ側に届きます（編集画面の経路は
未確認です）。コントローラの状態は保存されません。
`controller_id` は既存のプラグインを移行するためだけに使ってください。

### パラメータの型

| `type`  | キー                                   | 読み取り       |
|---------|----------------------------------------|----------------|
| `float` | `range = [min, max]`, `default`, `unit` | `.value() -> f32` |
| `int`   | `range = [min, max]`, `default`, `unit` | `.value() -> i32` |
| `bool`  | `default = true/false`                 | `.value() -> bool` |
| `enum`  | `choices = ["A", "B"]`, `default = "A"` | `.index() -> usize` |

どのパラメータにも、表示名の `name` を任意で指定できます（省略するとキーを先頭大文字に
したもの）。`automatable = false` でオートメーションの対象から外し、`hidden = true` で
ホストのパラメータ一覧から隠せます（内部状態用）。キーは保存されたプロジェクトとオートメーションでのパラメータの識別子なので、
リリース後に名前を変えないでください。

### 多言語対応

[Fluent](https://projectfluent.org/) のファイルを `locales/<言語>/` に置きます:

```ftl
# locales/ja/main.ftl
param-gain = ゲイン
```

- `param-<key>` はパラメータ名を、`param-<key>-<index>` は `enum` パラメータの選択肢を
  翻訳します。翻訳のない文字列は `ja-JP` → `ja` → `en` → プロジェクトファイルの名前の
  順に代替されます。
- ファイルはコンパイル時に検査されます。Fluent の構文エラーや、どのパラメータにも
  一致しないキーは、ファイル名と行番号付きのビルドエラーになります。
- 表示言語は次の最初に見つかったものです: 環境変数 `FERRITRON_LANGUAGE`、
  `%APPDATA%\Ferritron\settings.toml` の設定、OS の言語。1つの設定ですべての
  Ferritron プラグインに適用されます:

  ```toml
  language = "ja"
  [plugins."dev.ferritron.examples.gain"]   # optional per-plugin override
  language = "en"
  ```

- `%APPDATA%\Ferritron\locales\<plugin id>\<language>.ftl` を置けば、誰でも再ビルドなしで
  言語を追加・上書きできます。
- `cargo ferritron i18n check <package>` は言語ごとに足りない文字列を一覧表示し、足りない
  ものがあれば 0 以外で終了するので、CI で使えます。
- `cargo ferritron bundle` は新しく追加した `.ftl` ファイルを検知します。通常の
  `cargo build` では、新しいファイルを追加した後に、追跡されているいずれかのファイルを
  編集してください（または `cargo clean -p <package>` を実行）。

## 2.0 で増えたもの

2.0.0 の新しい機能の要点です。移行の手順は [docs/migration-2.0.md](docs/migration-2.0.md)にあります。

### パラメータの流れ

```toml
[process]
automation    = "control"   # 既定。"sample"（1.x と同じ）、"events"（ctx.param_events() で自分で読む）、"ramp"（分けずに ctx.param_ramps()）
control_block = 32          # 制御周期（サンプル）

[params]
cutoff = { type = "float", range = [20, 20000], default = 1000, scale = "log", smooth = "20ms" }

[params.band]               # 繰り返しパラメータ: ctx.params().band[i].freq
repeat = 8
[params.band.fields]
freq = { type = "float", range = [20, 20000], default = 1000 }
```

- オートメーションは制御周期の先頭で反映され、変化のない周期は 1 回の `process` にまとまります
  （密なオートメーションで `process` の呼び出しが 512 → 16 回/ブロック）。
- `smooth` を付けた浮動小数点パラメータは `value()` が平滑化後の値、`target()` がホストの値です。
  `ctx.ramp(&p, &mut buf)` でサンプルごとの値が得られます。
- `ctx.changed(&p)` / `any_changed()` / `changed_indices()` で前回から変わったものが分かります。
- `ctx.set_param` と `ctx.midi_out` はオーディオスレッドからホストへ値と MIDI を送ります（割り当てなし）。

### スレッドとメモリ

- `Process::scratch` と `ctx.scratch::<f32>(n)`: `activate` で確保した作業領域を、割り当てなしで借ります。
- ワーカー（`#[ferritron::plugin(worker = ...)]`）と `[streams]`: 重い解析をオーディオスレッドの外で行い、
  結果をエディタへ流します（`examples/analyzer`）。
- データストリームとタップへの書き込みは、オーディオスレッドからだけ行います。2 つのスレッドが
  同時に書くと、後の書き込みは捨てられ、バッファは壊れません。
- `[isolation] mode = "process"` の共有メモリは、実際のチャンネル数と最大ブロック長で確保します
  （ステレオ 512 サンプルで 1 インスタンス約 41 KB。1.4.0 は約 2.1 MB）。

### DSP 部品（`ferritron::dsp`、feature `dsp`、既定でオン）

SIMD（`F32x4`、`F32x8`、実行時の ISA 選択、`FERRITRON_ISA=scalar`）、`Biquad` / `BiquadX4` / `BiquadX8`、
`DelayLine`、`Smoother`、`Fft`、`PartitionedConvolver`、`Oversampler`、`Dither` など。コアには依存しません。

### 設定（プロジェクトをまたぐ値）

```rust
let settings = ferritron::settings::<MyPlugin>();
settings.set("theme", "dark");
let zoom = settings.get_or("zoom", 1.0);
let _watch = settings.on_change(|key, value| { /* ほかのインスタンスやプロセスの変更も届く */ });
```

プラグイン ID ごとの JSON ファイル（Windows は `%APPDATA%\Ferritron\settings`）に保存され、
複数のプロセスが同時に書いても消えません。Web エディタの `ferritron.settings` も同じファイルを使います。

### メインスレッドへの通知・プリセット・ノートごとの変調・インスタンスの監視

```rust
// オーディオスレッドから（割り当てなし）。ハンドラはホストのメインスレッドで動きます。
ctx.notify(PROGRAM_CHANGED);
instance.on_notify(|code, handle| { /* ファイルを読む、エディタに知らせる */ });

// ほかのインスタンスとエディタの変化（Ferritron の 1 本のスレッドが全体に配ります）
let _watch = ferritron::instances_watch(|event| { /* Added / Removed / Changed / Params / Editor* */ });
let owner = ferritron::SingletonView::owner_of(MY_PLUGIN_ID); // 共有の表示を担当するエディタ
```

- `[presets]` はホストのプリセット一覧になります（VST3 のプログラムリスト、CLAP の `preset-load` と
  プリセット探索、VST2 のプログラム）。ユーザープリセットは `presets::save_user` / `load_user`。
- `poly = true` の浮動小数点パラメータは、CLAP でノートごとに変調できます。`Process::VOICES` を言う楽器には
  CLAP のノートエクスプレッションと VST3 Note Expression が届きます（`ctx.voice_events()`）。
- `TrackInfo` にトラックの種類・挿した位置・チャンネル数が加わりました。ミュート・ソロ・フェーダーは
  どの形式にも伝える仕組みがありません（[docs/host-mixer-info.md](docs/host-mixer-info.md)）。
- 確かめた範囲: Harness のテスト、VST3 validator、clap-validator。DAW の中ではまだ試していません。

### テスト

`ferritron::testing::Harness` に、index / ID でのパラメータ操作、ホストに見える `flags`、
`host_latency()`、`load_values`、`set_automation_mode`、任意のイベント列（`process_events`）、
`memory_report()`、`assert_no_alloc()`（feature `alloc-check`）が加わりました。
`testing::check_fixture` は、以前のバージョンが保存した状態とパラメータ ID の一覧
（`tests/fixtures/1.4.0/`）を読み、ID・クラス ID・保存値が変わっていないことを確かめます。

## ビルド

### 1. 公式 SDK をご自身で入手する

**Ferritron はプラグイン形式の SDK を一切同梱していません。** 提供するのは、ご自身で
用意した SDK に対してビルドされるアダプタのコードだけです。形式は `ferritron` の依存の
機能で選びます（`features = ["vst3", "clap"]`。既定ではどの形式も入りません）。プロジェクト
ファイルの `[build] formats` に書き、`cargo ferritron sync` で Cargo.toml に反映することもできます。

いちばん簡単なのは、Ferritron に取得させる方法です。SDK ごとにライセンスを表示し、
同意したときだけ配布元から取得します（Ferritron Editor の設定画面からも同じことが
できます）:

```bash
cargo ferritron sdk available        # Ferritron が確認済みのバージョン
cargo ferritron sdk fetch vst3       # ライセンスを表示し、同意を求めます
cargo ferritron sdk fetch clap
cargo ferritron sdk status           # 各 SDK がどこから・なぜ使われるか
```

取得した SDK は Ferritron の SDK フォルダ（Windows は `C:\Ferritron\SDK`、ほかは
`~/Ferritron/SDK`）にバージョンごとに置かれます（`<root>/<id>/<version>`。手作業で置いても
かまいません）。ビルドは次の規則で SDK を探します。

1. プロジェクトファイルで固定したバージョン（`[sdk] vst3 = "3.8.1"`。`cargo ferritron bundle` が使います）
2. `sdk.toml`（Windows は `%APPDATA%\Ferritron\sdk.toml`）の `source`: `auto`（既定。環境変数が
   あればそれ、なければ管理フォルダのバージョン）、`env`、`managed`、`path`
3. どれでも見つからなければ、探した場所をすべて示してビルドを止めます

```toml
# sdk.toml（cargo ferritron sdk use / source と Editor が書きます）
root = "C:/Ferritron/SDK"       # FERRITRON_SDK_ROOT で上書きできます
[vst3]
source  = "managed"
version = "3.8.1"
[ara]
source = "path"
path   = "D:/work/ARA_SDK"
```

`sdk.toml` がなければ Ferritron 1.1 から何も変わらず、環境変数がそのまま使えます。
手作業で用意する場合は、Steinberg の VST3 SDK（<https://github.com/steinbergmedia/vst3sdk>、
サブモジュールを含む）と CLAP（<https://github.com/free-audio/clap>）を入手してライセンスに
同意し、`VST3_SDK_DIR`（`pluginterfaces/` を含むフォルダ）と `CLAP_SDK_DIR`
（`include/clap/clap.h` を含むフォルダ）を指定します。たとえばプロジェクトの
`.cargo/config.toml` で:

```toml
[env]
VST3_SDK_DIR = "C:/SDKs/vst3sdk"
CLAP_SDK_DIR = "C:/SDKs/clap"
```

### 2. 必要なもの

- Rust 1.99 以降
- C++17 コンパイラ: Windows では Rust の MSVC ツールチェーンが使う Visual Studio Build Tools、Linux では GCC か Clang

**macOS**（Apple Silicon と Intel、macOS 13 以降。`MACOSX_DEPLOYMENT_TARGET` で変更可）では Xcode のコマンドラインツール
（`xcode-select --install`）が必要です。`cargo ferritron bundle gain` は Info.plist 付きの
`<name>.vst3`、`<name>.clap`、`<name>.component`（Audio Unit）のバンドルを書き出し、署名
します（アドホック、または `FERRITRON_CODESIGN_IDENTITY` の ID で。続けて
`cargo ferritron notarize <bundle>` で `xcrun notarytool` による公証もできます。資格情報は
`FERRITRON_NOTARY_PROFILE`、または `FERRITRON_NOTARY_KEY` / `_KEY_ID` / `_ISSUER`。公証して
いないプラグインをダウンロードで配ると Gatekeeper に止められます）。`--install` は
`~/Library/Audio/Plug-Ins/{VST3,CLAP,Components}` にコピーします。エディタ（Web:
WKWebView、GPU: Metal）、ホットリロード、プロセス分離、ARA、Audio Workgroup はすべて
macOS 向けの実装があります。**これらは書かれていて型検査
（`cargo check --target aarch64-apple-darwin` / `x86_64-apple-darwin`）も通っていますが、
Mac の実機ではまだビルドも実行もしていません。** 状況は
[docs/architecture.md](docs/architecture.md) を参照してください。

**Linux** も同じ方法で動きます（`cargo ferritron bundle gain` は
`<name>.vst3/Contents/x86_64-linux/<name>.so` と `<name>.clap` を書き出し、`--install` は
`~/.vst3` と `~/.clap` にコピーします）。Linux にはまだエディタがありません。Linux の VST3 では、別スレッドからの値の変更と
レイテンシの変更をメインスレッドでホストへ届けません（それを行う周期的な処理がまだないためです）。ホット
リロードとプロセス分離は macOS と同じ POSIX のコードを使いますが、Linux では未テストです
（分離には `ferritron-host` ヘルパーが必要で、これは VST3 のようなディレクトリ形式の
バンドルにしか入りません）。すべてのサンプルは Linux（Docker 上の Debian と GCC で確認）
で両方のバリデータに合格しています。ソフトウェア GPU（llvmpipe、lavapipe、WARP）は GPU
なしとみなし、GPU ノードは CPU で動きます。

### 3. プラグインを作る（任意）

```bash
cargo install --path crates/ferritron-cli   # provides `cargo ferritron` everywhere
cargo ferritron new my-plugin
```

すぐにビルドできるプロジェクト（ゲインのサンプル、日本語訳、SDK 設定のひな形）が作られ
ます。プロジェクトはこの Ferritron のフォルダをパスで参照します。このリポジトリの中では、
インストールしなくても `cargo ferritron` のエイリアスが使えます。インストールした
`cargo-ferritron` は `FERRITRON_HOME` から Ferritron を探すので、このフォルダ
（`crates/ferritron` を含むフォルダ）を設定してください。

#### Ferritron Editor

**Ferritron Editor** は、JUCE の Projucer のように、プロジェクトの作成と編集をウィンドウ、
コマンドライン、AI アシスタントから行えます。このリポジトリには含まれていません。
クローズドソースで、[Releases](https://github.com/Ztraqto/Ferritron/releases) から単体で、
または Ferritron 本体と一緒になったスターターキットとしてダウンロードできます。

```bash
ferritron-editor new my-synth --template instrument --vendor "Acme"
cd my-synth
ferritron-editor param add cutoff --type float --min 20 --max 20000 --default 1000 --unit Hz
ferritron-editor feature mcp on
ferritron-editor info
ferritron-editor bundle
```

- `cargo ferritron new` と同じプロジェクトを作り、すべての編集を、書き込む前にビルドと
  同じ規則（`ferritron-manifest`）で検査します。不正な編集は何も変更せず、プロジェクト
  ファイルのコメントは保持されます。
- **GUI**（Tauri 2、Apple の Human Interface Guidelines に準拠）: 複数のプロジェクトを
  同時に開き、パラメータ、機能、ビルドを扱えます。英語と日本語に対応しています。
- **AI:** `ferritron-editor mcp` は stdio の MCP サーバーです
  （AI クライアントにコマンド `ferritron-editor mcp` を登録します）。
- **プロジェクトのロック:** プロジェクトを1つのファイルに暗号化し、パスキー（Windows
  Hello、セキュリティキー）かリカバリーコードでしか開けないようにできます。Editor で
  開いている間だけ解除されます。
- 新しいプロジェクトは、`FERRITRON_HOME`、または Editor の隣（スターターキットの構成）に
  ある Ferritron 本体を参照します。

### 4. ビルドとバンドル

```bash
cargo ferritron bundle gain
```

`gain` パッケージをリリースモードでビルドし、`target/bundled/Ferritron Gain.vst3` と
`target/bundled/Ferritron Gain.clap`（macOS では `Ferritron Gain.component` も）を書き出し
ます。これらを `C:\Program Files\Common Files\VST3\` と `...\Common Files\CLAP\` に
コピーするか、管理者のシェルで `--install` を付けて実行してください。その後、DAW で
プラグインを再スキャンします。

毎回のバンドルの後にすることは、プロジェクトファイルの `[bundle]` に書いておけます
（`cargo ferritron bundle` が読みます。プラグインには入りません）:

```toml
[bundle]
install = true          # 毎回、各形式をインストール先にコピーする（--install と同じ）
shortcuts = true        # target/bundled に各形式のインストール先へのショートカットを置く
shortcut_prefix = "_"   # ショートカットの名前の先頭（既定 "_"）
```

- `shortcuts`: `_VST3 Plugins`、`_CLAP Plugins` のように `<先頭><形式> Plugins` の名前で、
  バンドルした形式ごとに作ります（Windows は `.lnk`、ほかはシンボリックリンク）。インストール先の
  ない形式（スタンドアロン）は作りません。フォルダがまだなくても作り、警告を出します。
  その回だけ作るなら `--shortcuts`、その回だけ作らないなら `--no-shortcuts`。
- `install`: `--install` と同じコピーを毎回します。`--target` と `--pgo` のビルドではしません。
  管理者の権限が要るフォルダに書けなかったときは警告にとどめ、バンドルは成功にします
  （`--install` を付けたときはこれまでどおりエラー）。その回だけしないなら `--no-install`。
- VST2 のインストール先は、ホストがレジストリから読むフォルダ（`HKLM\SOFTWARE\VST` の
  `VSTPluginsPath`）、なければ `%COMMONPROGRAMFILES%\VST2` です。環境変数 `VSTPLUGINS` で変えられます。

#### Audio Unit（macOS）

`au` 機能（既定で有効。他のシステムでは何もビルドしません）は AU v2 のアダプタを追加
します。AU v2 は macOS の C インターフェイスなので、SDK は不要です。コンポーネントの
登録コードは、既定では `aufx` / `aumu`（エフェクト、インストゥルメント）、`plugin.id` から
導いたサブタイプ、`plugin.vendor` から導いたメーカーコードです。変わらないように明示
してください:

```toml
[au]
type = "aufx"          # aufx (effect), aumu (instrument), aumf (effect taking MIDI)
subtype = "Gain"       # 4 characters, unique among your plugins
manufacturer = "Ztrq"  # 4 characters, at least one not lowercase
```

`--install` の後、`auval -v aufx Gain Ztrq` でバンドルを確認できます。対応するホストは
Audio Workgroup（レンダーコンテキストのオブザーバー）を渡し、Ferritron のワーカー
スレッドがそこに参加します。

#### Windows や Linux から macOS 向けにビルドする（xclang）

```bash
rustup target add aarch64-apple-darwin x86_64-apple-darwin
cargo ferritron sdk fetch xclang     # クロスビルド用のツールチェーン（Apache 2.0）
cargo ferritron sdk fetch macos      # Apple の macOS SDK（xclang 経由）
cargo ferritron bundle gain --target universal-apple-darwin
```

`--target` には `aarch64-apple-darwin`、`x86_64-apple-darwin`、`universal-apple-darwin`
（両方を 1 つのバイナリに）を指定できます。バンドルは `target/<target>/bundled/` に出ます。
Mac 以外では [xclang](https://github.com/clice-io/xclang)（`xclang cargo build`）を通して
ビルドし、xclang は SDK と同じ規則（`XCLANG_DIR`、`sdk.toml`、SDK フォルダ）で探します。
macOS SDK は Apple のもので、Apple の利用規約（Apple 製ハードウェア上での利用が前提）の
もとで使います。Windows や Linux でこれを使ってビルドするかどうかは、利用者の判断です。
こうして作ったバンドルの署名はリンカによるアドホック署名だけです（`rcodesign` があれば
その署名）。配布するには Mac で署名と公証を行ってください。この方法で確認できるのは
「ビルドできる」までで、動作の確認は Mac で行います（CI の `.github/workflows/macos.yml` は、
リポジトリ変数 `FERRITRON_CROSS_MACOS` が `true` のとき、クロスビルドしたバンドルを Mac で
検証します）。

#### Windows や Linux から macOS のコードを検査する

```bash
rustup target add aarch64-apple-darwin
FERRITRON_SKIP_NATIVE=1 cargo check --workspace --target aarch64-apple-darwin
```

`FERRITRON_SKIP_NATIVE` は C、C++、Objective-C の部分を飛ばし（コンパイルする Apple の
ツールチェーンがないため）、すべての Rust コードを macOS 向けに型検査します。C を
コンパイルする依存クレート（wasmtime）は、そのターゲット用のコンパイラを必要とするので、
`CC_aarch64_apple_darwin` に clang を指定してください。

### ホットリロード（開発用）

DAW を再起動せずに、動作中のプラグインを更新できます:

```bash
cargo ferritron bundle gain --dev --install
```

開発用バンドルを一度インストールして DAW で読み込みます。その後は、

```bash
cargo build -p gain
```

を実行するたびに、2つのオーディオブロックの間で新しいコードが動作中のプラグインに
差し替えられます。パラメータの値と状態は引き継がれます。リロードのログは
`%TEMP%\ferritron-hot-reload\<package>.log`（macOS と Linux では、本人だけが開ける `$TMPDIR/ferritron-hot-reload-<uid>/`）
に記録されます。

- ホットリロードはデバッグビルドにだけ組み込まれます。リリースのバンドルはプラグインを
  直接呼び出します。
- パラメータの一覧が変わった場合は、新しいパラメータを表示するためにプラグインを挿し
  直してください。
- プラグインのコードがパニックすると、プラグインは無音を出力します。コードを直して
  再ビルドすると、読み込み直したコードで処理が再開します。

DAW なしで試すには、最小のテストホストでバンドルを動かし、その間に再ビルドします:

```bash
cargo run -p ferritron-testhost -- "target/bundled/Ferritron Gain.vst3" --seconds 60
```

### 検証

- VST3: VST3 SDK の `validator` ターゲットを CMake でビルドし、
  `validator -e "target/bundled/Ferritron Gain.vst3"` を実行します。
- CLAP: [clap-validator](https://github.com/free-audio/clap-validator) をビルドし、
  `clap-validator validate "target/bundled/Ferritron Gain.clap"` を実行します。とても軽い
  プラグインでは、Ferritron が処理中にフラッシュ・トゥ・ゼロを有効にしていても、
  `process-audio-denormals` のチェックが警告を出すことがあります。計測時間に、
  バリデータ自身がデノーマルのテストデータを生成する時間が含まれるためです。

## プラグイン形式の追加

形式は1つのクレートです。Ferritron のコアも CLI も変更しません:

1. **エントリポイント**: ホストが探すシンボルをエクスポートし、`ferritron_plugin_entry()`
   からプラグインを取得します（`ferritron_plugin_api` の表。
   `crates/ferritron-core/include/ferritron_abi.h` を参照）。通常は、開発者が用意した
   形式の SDK に対してコンパイルする小さなシムです。
2. **パッケージング**: クレートの `Cargo.toml` で宣言します:

   ```toml
   [package.metadata.ferritron.format]
   name = "VST3"
   entry-symbol = "GetPluginFactory"                 # how bundle detects the format
   root = "{name}.vst3"                              # packaged and installed item
   binary = "{name}.vst3/Contents/{arch}/{name}.vst3"
   arch = { windows-x86_64 = "x86_64-win" }          # values for {arch}
   install = { windows = "{COMMONPROGRAMFILES}/VST3" }
   ```

3. **リンク**: 組み込みの形式は `ferritron` クレートの機能です。サードパーティの形式は、
   プラグインから `use ferritron_xyz as _;` でリンクします。

形式のメタデータには、ほかに次のキーも書けます（どれも CLI に形式ごとのコードはありません）:

| キー | 意味 |
|---|---|
| `files` | プロジェクトファイルから生成するファイル（テンプレート。`{#params}...{/params}` のような繰り返しと条件が使えます。LV2 の Turtle、WAM の `descriptor.json`） |
| `assets` | そのままコピーするファイル（WAM の JavaScript、Android の Java） |
| `ui` | プラグインの HTML/JS エディタのフォルダを置く場所 |
| `launcher` / `launcher-kind` | アプリの実行ファイル（`cargo ferritron` がコンパイルするランチャー。`appex` は Apple のアプリ拡張） |
| `package` | ファイルを置いた後の処理（`apk`: Android の APK） |
| `symbol-values` | バイナリがエクスポートするシンボルから取るテンプレートの値（AUv3 のクラス名） |

C ABI には `ferritron.describe.v1` が加わりました。パラメータのキー・種類・範囲・翻訳済みの
名前と、エディタのメッセージを JSON で返します（WAM と Android アプリが使います）。

`crates/ferritron-vst3` と `crates/ferritron-clap` はまさにこの方法で書かれています。

## リポジトリの構成

| パス | 役割 |
|---|---|
| `crates/ferritron` | プラグインが依存するクレート（再エクスポート、prelude） |
| `crates/ferritron-core` | 形式に依存しない API と C ABI（`include/ferritron_abi.h`） |
| `crates/ferritron-macros` | `#[ferritron::plugin]`: プロジェクトファイル（`.frtx`）を読み、コードを生成 |
| `crates/ferritron-vst3` | VST3 アダプタ: ご自身の VST3 SDK に対してコンパイルする C++ のシム |
| `crates/ferritron-clap` | CLAP アダプタ: ご自身の CLAP ヘッダに対してコンパイルする C のシム |
| `crates/ferritron-au` | Audio Unit v2 アダプタ（macOS）、Rust 製 |
| `crates/ferritron-web` | HTML/JS エディタのバックエンド（wry による WebView2 / WKWebView） |
| `crates/ferritron-ara` | ARA 2: ご自身の ARA SDK 上のドキュメントコントローラー、`AraRender` |
| `crates/ferritron-gpu-view` | wgpu で描くエディタ（`[view] backend = "gpu"`） |
| `crates/ferritron-cli` | `cargo ferritron bundle` |
| `crates/ferritron-build` | ビルドスクリプト用の補助: SDK の検出、`FERRITRON_SKIP_NATIVE` |
| `tools/testhost` | DAW なしでテストするための最小の VST3 ホスト |
| `crates/ferritron-gpu` | GPU 演算のバックエンド（`Convolver`、IIR バンク、グラフのノード。wgpu） |
| `crates/ferritron-slang` | ビルド時の Slang カーネルコンパイラ（WGSL + C++） |
| `bindings/csharp` | C# バインディング（`Ferritron.cs`） |
| `bindings/blood` / `crates/ferritron-blood` | Blood バインディングと、ビルドスクリプト用のビルド補助（実験的） |
| `crates/ferritron-wasm` | 分離レベル 2: wasmtime サンドボックス内のプラグイン |
| `crates/ferritron-vulkan` | ネイティブ Vulkan: パーシステントカーネル、Tensor コア（Slang シェーダー、SPIR-V 同梱） |
| `crates/ferritron-graph` | ノードグラフ: レイテンシ補正、CPU/GPU の自動配置 |
| `examples/gpu-reverb` | GPU 畳み込みリバーブのサンプル |
| `examples/ara-reverse` | オーディオファイルを逆再生する ARA 2 プラグイン |
| `examples/gpu-view` | エディタを GPU（wgpu）で描くゲイン |
| `examples/slang-drive` | Slang カーネルのサチュレーター（1つのソースから CPU と GPU） |
| `examples/gpu-chain` | Ferritron Chain: 1つのグラフの3つのモジュールを境界を越えて融合 |
| `examples/cpp-gain` | `ferritron.hpp` を使って C++ で書いたプラグイン |
| `examples/csharp-gain` | C# で書いたプラグイン（NativeAOT のコンパニオンライブラリ） |
| `examples/blood-gain` / `blood-synth` | Blood で書いたエフェクトとシンセサイザー（コンパニオンライブラリ） |
| `examples/wasm-sandbox` | 分離レベル 2: WebAssembly サンドボックス内の `examples/wasm-crusher` |
| `examples/gain-match` | DirectLink: エフェクトを挟むゲインマッチのペア |
| `examples/gpu-modal` | GPU モーダルシンセサイザーのサンプル（インストゥルメント、レイテンシを報告） |
| `tools/ferritron-mcp` | AI クライアント用の MCP ハブ（コンピューターに1つ） |
| `crates/ferritron-manifest` | プロジェクトファイル（`.frtx`）の検出、解析、新規プロジェクトのテンプレート。マクロ、CLI、Ferritron Editor で共有 |
| `tools/bench` | ランタイムのベンチマーク（並列化の高速化、GPU 畳み込み） |
| `tools/crash-fixture` | プロセス分離のテスト用に、指示でクラッシュするプラグイン |
| `examples/gain` | 最小のエフェクトのサンプル |
| `examples/sine-synth` | インストゥルメントのサンプル（ポリフォニックのサインシンセ） |
| `docs/architecture.md` | 設計書（日本語） |

## バージョン

Ferritron のすべてのクレートは1つのバージョンを共有します（現在 **2.0.0**）。
[CHANGELOG.md](CHANGELOG.md) を参照してください。プラグインでは
`ferritron = { path = "...", version = "3.0.0" }` で固定できます。`ferritron::VERSION` と
`cargo ferritron --version` で確認できます。

> **Ferritron 1.4.x 以前は非推奨です。** 新しい開発には 2.0.0 を使い、既存のプラグインも
> 移行してください。手順は [docs/migration-2.0.md](docs/migration-2.0.md) と [CHANGELOG.md](CHANGELOG.md) の「1.4.x からの移行」を参照してください。
> 古い版は修正されません。古い版を使うプラグインを `cargo ferritron bundle` すると警告が出ます。

## ライセンス

Ferritron は次のいずれかのライセンスで提供します。どちらを選ぶかは利用者の自由です。

- Apache License, Version 2.0（[LICENSE-APACHE](LICENSE-APACHE)）
- MIT license（[LICENSE-MIT](LICENSE-MIT)）

明示的な別段の意思表示がない限り、Ferritron に含めるために意図的に提出された貢献は、
Apache-2.0 ライセンスの定義に従い、追加の条件なしに上記の二重ライセンスで提供される
ものとします。

プラグイン形式の SDK（VST3、CLAP、ARA、Audio Unit）は Ferritron に含まれていません。
開発者がご自身で入手し、それぞれの提供元のライセンスに従ってください。

VST は Steinberg Media Technologies GmbH の欧州およびその他の国における登録商標です。
Audio Unit は Apple Inc. の商標です。ARA は Celemony Software GmbH の商標です。
Ferritron はこれらの企業と提携しておらず、承認を受けたものでもありません。

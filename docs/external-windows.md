# 外部ウィンドウ（`gpu_view`、2.2）

[English](external-windows.en.md) | **日本語**

GPU エディタは、UI スレッド上からいつでも、ホストのエディタウィンドウとは別のトップレベル
ウィンドウを開けます。各ウィンドウは独自の内容を持ち、専用のエディタ型（任意の `GpuEditor`、
`FngAdapter<_>` も含む）と独自の `Ui` を使って、エディタと同じプラグインのパラメータ、
インスタンス、データストリーム、GPU デバイス上で動作します。

```rust
use ferritron::gpu_view::{Decorations, HitTest, Placement, WindowId, WindowOptions};

// In the editor's `input` (or `new`, `render`):
ui.open_window::<FngAdapter<Meters>>(
    WindowId(1),
    WindowOptions {
        title: "メーター".into(),
        size: (360.0, 200.0),
        placement: Placement::Editor { x: ui.width(), y: 0.0 }, // right of the editor
        decorations: Decorations::Frameless { rounded: true, shadow: true, resize_border: 6.0 },
        ..Default::default()
    },
)?;

// The frameless window's editor says which parts move the window:
fn hit_test(&self, _x: f64, y: f64, _ui: &Ui) -> HitTest {
    if y < 28.0 { HitTest::Caption } else { HitTest::Client }
}
```

動作するサンプルは [examples/gpu-windows](../examples/gpu-windows) にあります（スライダー付きの
フレームありウィンドウと、ドラッグバーおよび閉じるボタン付きのフレームなしパネル）。

## API

| 項目 | 機能 |
|---|---|
| `Ui::open_window::<E>(id, options)` | `E` で描画されるウィンドウ `id` を開きます。エラー: `Unsupported`、`InvalidOptions`、`IdInUse`、`NoEditorWindow`、`Failed` |
| `Ui::close_window(id)` | ただちに非表示にし、現在のメッセージの処理後に破棄します（ウィンドウ自身を閉じることもできます） |
| `Ui::is_window_open`、`window_ids` | どのウィンドウが開いているかを返します（開いた順） |
| `Ui::window_id()` | その `Ui` が描画しているウィンドウを返します（エディタ自身のウィンドウでは `None`） |
| `Ui::window_rect(id)`、`move_window(id, x, y)` | 画面上の物理ピクセル単位での可視領域と移動です。`WindowId::EDITOR` はエディタウィンドウを指します |
| `Ui::window_group(id)` | 直接、または他のウィンドウ経由で `id` にドッキングしているウィンドウ一覧を返します |
| `Ui::take_window_events()` | `WindowEvent::Closed(id)`（ユーザーまたはシステムが閉じた）と `ScaleChanged { id, scale }` を返します。いずれかが届くとエディタが再描画されます |
| `GpuEditor::hit_test` / `FngEditor::hit_test` | フレームなしウィンドウ向け: `HitTest::Client`、`Caption`（ウィンドウを移動）、`Resize(Edge)` |
| `Input::ScaleChanged(scale)` | スケールが変わったときにウィンドウのエディタへ送られます |

`WindowOptions`: `title`、`size`（論理サイズ）、`placement`（`CenterOnEditor`、エディタの左上を
基準とした論理座標の `Editor { x, y }`、物理座標の `Screen { x, y }`）、`min_size`、`max_size`、
`resizable`、`decorations`（`Framed` または `Frameless { rounded, shadow, resize_border }`）、
`always_on_top`、`owned`（ホストのトップレベルウィンドウが所有し、その手前に表示されて、ホストと
一緒に最小化・非表示になります）、`taskbar`、`docking`（`DockOptions { enabled, threshold, targets: DockTargets { windows, editor, screen } }`）。
`WindowOptions::validate` がこれらを検証します（有限のサイズ 1〜16384、min ≤ size ≤ max、
しきい値と境界幅は 0 以上）。

## ライフサイクル

- すべてエディタと同じく UI スレッド上で動作します。
- エディタを閉じると、すべての外部ウィンドウも閉じます（それらを保持するビューの `Ui` も
  破棄されます）。
- ユーザーがフレームありウィンドウを閉じる（閉じるボタン、Alt+F4）とウィンドウは閉じ、エディタに
  通知されます（`WindowEvent::Closed`）。システムによって破棄されたウィンドウ（所有者であるホストの
  ウィンドウが閉じた場合）も閉じたものとして扱われます。
- ウィンドウのエディタが使わないキー（`wants_key`）は、エディタビューからと同様にホストのウィンドウへ
  渡ります。ウィンドウはホストからアクティブ状態を奪わずに表示されます。
- プラグインのアンロード: エディタより長く生き残るウィンドウはありません。ウィンドウクラスはビュー
  固有のものです（このライブラリのウィンドウプロシージャにちなんで命名されます）。

## ドッキング

`crates/ferritron-gpu-view/src/dock.rs` の純粋な幾何計算で実装されています（単体テスト済み）:

- 移動中のウィンドウは、他のウィンドウやエディタウィンドウの端（外側同士の接触および端の整列）や
  画面の作業領域の内側の端に、しきい値以内まで近づくと吸着します。しきい値は論理ピクセルにその
  ウィンドウがあるモニターのスケールを掛けた値です。
- 端同士が接しているウィンドウ（1 ピクセル以内、共通の辺に沿って重なりがあるもの）は 1 つの
  グループを形成します。
- グループのリーダーは、グループ内にエディタウィンドウがあればエディタウィンドウ、なければ最初に
  開いたウィンドウです。リーダーをドラッグするとグループ全体が動き、他のメンバーをドラッグすると
  そのメンバーだけが動きます。引っ張る距離がしきい値以内ならドッキング位置にとどまり、しきい値を
  超えるとグループから外れます。
- ホストのウィンドウが動く（エディタウィンドウも一緒に動く）と、エディタのグループに属する
  ウィンドウも追従します（エディタのタイマーが 16 ms ごとに確認します）。エディタのサイズ変更では
  何も移動しません。
- 吸着するのは移動時のみで、サイズ変更時には吸着しません。

## 対応プラットフォーム

| プラットフォーム | 状況 |
|---|---|
| Windows（Win32、Direct3D 12 または CPU 描画） | 上記すべてに対応。テスト済み: `crates/ferritron-gpu-view/tests/external_window.rs`（画面から読み戻した 2 つのウィンドウ、ヒットテスト、ユーザーのドラッグメッセージを通じたドッキングと解除、ホストウィンドウへの追従、ユーザー・エディタ・エディタ終了によるクローズ）。モニターごとの DPI v2 ウィンドウ（Windows 10 1607 以降）。角丸は Windows 11 以降 |
| macOS | エディタの `NSView` を保持する `NSWindow`（サブクラス、独自のデリゲート）。フレームあり・フレームなし、タイトル、サイズ、配置、最小 / 最大サイズ、リサイズ可否、常に手前（フローティングレベル）、所有関係（ホストウィンドウの子ウィンドウになり、一緒にも移動します）、クローズ通知、キャプション領域（`performWindowDragWithEvent:`）、フレームなしウィンドウの端からのリサイズ（後述）、スケール変更に対応。**ドッキングと taskbar オプションはありません。** **型検査のみで、Mac の実機では未実行です。** |
| macOS AUv3（アプリ拡張） | `WindowError::Unsupported` |
| Linux、iOS、Web（WAM） | `WindowError::Unsupported`（Linux にはまだエディタがなく、Web エディタは HTML のため） |

未確認: 別プロセスのエディタ（`[view] process = true`）、および実際の DAW 上での動作。

## フレームなしウィンドウのサイズ変更

どちらのプラットフォームも同じ方法で判定します（`crates/ferritron-gpu-view/src/external.rs` の
`frameless_hit`、単体テスト済み）。リサイズ可能なフレームなしウィンドウでは、外側の
`resize_border` 論理ピクセルの範囲がリサイズ領域になります（2 辺の境界内にある角は両方向に
リサイズします）。それ以外の場所ではエディタの `hit_test` が応答し、`HitTest::Resize(edge)` も
その端からのリサイズを行います（独自のグリップ用）。リサイズ不可のウィンドウでは、`Resize` は
`Client` として扱われます。

- **Windows**: `WM_NCHITTEST` がシステムに領域を返し、システムがリサイズを行い、`WM_GETMINMAXINFO` が
  `min_size` / `max_size` を維持します。
- **macOS**: ウィンドウは `NSWindowStyleMaskResizable` を持たないボーダーレスウィンドウです
  （AppKit 自身のボーダーレスウィンドウの端はウィンドウの数ポイント外側にあり、幅が固定で、エディタの
  `hit_test` を認識しません）。ビュー側でリサイズを処理します。リサイズ領域での左ボタン押下でリサイズを
  開始し、ドラッグごとに画面上のポインタ位置（`NSEvent.mouseLocation`、すべての画面で共通のポイント
  座標のためバッキングスケールや画面に依存しません）から `resized` を通じてフレームを設定し
  （ドラッグしている端が追従し、他の端は固定され、`min_size` / `max_size` と 1〜16384 の制限を
  保ちます）、ボタンを離すと終了します（エディタには押下も解放も届きません）。フレームありウィンドウと
  同じく `windowDidResize:` がビューとエディタに新しいサイズを伝えます。スケールは変わりません
  （別画面への移動では引き続き `Input::ScaleChanged` が送られます）。リサイズ領域上ではエディタに
  `Input::Leave` が届いて移動イベントは届かず、ポインタはリサイズ形状を表示します。macOS 15 以降では
  システムのフレームリサイズカーソル（`+[NSCursor frameResizeCursorFromPosition:inDirections:]`）、
  それ以前では辺に左右・上下カーソル、角に十字カーソルを使います（公開の斜めカーソルがなく、非公開
  API は使わないため）。リサイズ時に他のウィンドウへ吸着はしません（macOS にはドッキングがないため）。

### Mac でのチェックリスト（未実施）

Mac 上でサンプルをビルドして開きます（`cargo ferritron bundle gpu-windows`、または
`--target aarch64-apple-darwin` / `x86_64-apple-darwin`）。その後
`target/bundled/Ferritron GPU Windows.app` を開きます（スタンドアロンアプリ。VST3 / CLAP / AU を
読み込むホストでも同様です）。エディタの「フレームなしを開く」を押すと、フレームなしパネル「パネル」が
開きます（リサイズ可能、`resize_border` 6、200×140〜600×400）。

1. パネルの各辺と角（外側 6 ポイント）にカーソルを合わせる: ポインタがその辺のリサイズカーソルに
   変わること（macOS 15 以降は角でシステムの斜めカーソル、それ以前は辺で左右 / 上下、角で十字）。
   内側に動かすと矢印に戻ること。
2. 右辺、下辺、右下の角をドラッグする: パネルがポインタに合わせて拡大・縮小し、左辺と上辺は固定された
   ままで、中身（バー、×、テキスト）が引き伸ばされず新しいサイズで描画されること。
3. 左辺、上辺、左上の角をドラッグする: 反対側の辺は固定されたまま、ドラッグした辺に合わせてウィンドウが
   動くこと。
4. 制限を超えてドラッグする: パネルが 200×140 と 600×400 で止まり、ドラッグした辺もそこで止まること
   （反対側の辺は動かないこと）。
5. 上部のバー（× や上端 6 ポイント以外）をドラッグする: パネルが移動すること。× は引き続きパネルを
   閉じること。
6. スケールの異なる 2 つの画面（Retina と非 Retina）で、それぞれの画面上でパネルをリサイズし、画面を
   またいでドラッグする: どちらの画面でもサイズがポインタに追従し、描画がくっきり保たれること。
7. Retina 画面上で、リサイズ後も描画がくっきりしていること（バッキングスケールに合わせてサーフェスが
   再構成されること）。
8. フレームありウィンドウ（「フレームありを開く」、タイトル「ゲイン」）が、引き続きシステムの端で
   240×100〜900×300 の範囲内でリサイズできること。

異なる点があれば、macOS のバージョンとともに報告してください。

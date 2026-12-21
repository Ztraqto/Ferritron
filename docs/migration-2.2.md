# Ferritron 2.1 から 2.2 へ

2.2 には、プラグインのコード、C ABI（版 3）、パラメータの ID、保存データを壊す変更はありません。
2.1 で作ったプラグインは、そのままビルドできます。版の指定 `version = "2.1.0"`（や `"2.0.0"`）は 2.2.0 も受け入れます。
作業は要りません。

## 使えるようになったもの

- `FngEditor::draw_still` / `FngEditor::still_version`（`gpu_view`、feature `fng`）: 動かない部分を 1 回だけ描いて残し、毎フレームは `draw` の動く部分だけを描く。既定は何もしない（今までどおり）。GPU ではレイヤー `fng::LayerId(u32::MAX)` を使うので、エディタではこの番号を使わない。
- `fng::CpuRenderer::render_baked`、`fng::Bake`、`fng::BakeStats`、`CpuRenderer::trim`: 同じことを `gpu_view` なしで。
- （Alpha 7 の後）`InstanceHandle::set_param_label` / `set_param_text` / `labels_changed`: インスタンスごとのパラメータ名・非表示・値の文字列。ホストには VST3 `restartComponent(kParamTitlesChanged)`、CLAP `rescan(INFO | TEXT)` で伝わる（C ABI の拡張 `ferritron.param-labels.v1` と `REQUEST_LABELS`）。プロセスの隔離と WebAssembly の隔離ではプロジェクトファイルの名前のまま。
- （Alpha 7 の後）`gpu_view::Ui::window`: ビューのネイティブウィンドウ（Windows は `HWND`）。

## 挙動が変わったもの

| 何が | 2.1 | 2.2 |
|---|---|---|
| Web エディタの先読み（Windows、`[view] preload`） | インスタンスがある間、ブラウザを動かし続ける | エディタが 5 分開かれなければ終える。次に開くエディタは最初と同じく 300 ms 以上かかる |
| FNG の CPU 描画、`PixelFormat::Rgba8` | 浮動小数で描く | 8 ビットで描くので、1 バイトあたり最大 3 違うことがある（GPU と同じ丸め）。ウィンドウの形式（`Bgra8Premultiplied`）は変わらない |
| `dsp::DelayLine::capacity()` | 常に 2 のべき乗 | 65536 サンプルを超え、2 のべき乗にすると 1/8 より大きくなる遅延では `max_delay + 2` |
| データストリーム（`[streams]` の data） | 常にバッファを持つ | エディタが開いている間だけ持つ。閉じた後は最新の値だけ読める（書き込みは今までどおりエディタがないと捨てられる） |
| ARA | サンプルへのアクセスが切られてもファイル全体を保持 | 切られたら解放し、戻ったら読み直す |
| AI Access（MCP） | オフにしてもキャプチャのリングを保持 | オフにしたら解放。次にオンにしたときは空から |
| プロセスの隔離 | 状態を保存するインスタンスをすぐ作る | 状態の保存・読み込みなどで初めて作る。新しいインスタンスのパラメータの値は `ParamInfo` の既定値から |

## FNG だけを使うプラグイン

FNG（`backend = "gpu"`）のプラグインには WebView2 は入らず、起動もしない。`[view] preload`（既定で有効）は代わりに GPU デバイスを最初のインスタンスで作る（D3D12 で約 110 MB）。エディタを開かないセッションでこれを避けたいときは `[view] preload = false` にする（最初にエディタを開くのがその分遅くなる）。

# Ferritron 2.2 から 2.5 へ

2.5 には、プラグインのコード、C ABI（版 3）、パラメータの ID、保存データを壊す変更はありません。
2.2 で作ったプラグインは、そのままビルドできます。版の指定 `version = "2.2.0"`（や `"2.1.0"`、`"2.0.0"`）は
2.5.0 も受け入れます。作業は要りません。

## 使えるようになったもの

- ZKR のエディタ（`editor = "ZkrAdapter<Editor>"`、ZKR の `zkr-ferritron`）。新しいプラグインには ZKR を勧めます。
  FNG はそのまま使えます。詳しくは `docs/zkr.md`。
- `gpu_view::Ui::open_window` ほか: エディタとは別の外部ウィンドウ（枠あり・枠なし、吸着）。
  `GpuEditor::hit_test`・`FngEditor::hit_test` は既定が `HitTest::Client`、`Input::ScaleChanged` は外部ウィンドウに
  だけ届くので、今までのエディタは変わりません。macOS の枠なしウィンドウも、端と `HitTest::Resize` の部分で
  大きさを変えられます。詳しくは `docs/external-windows.md`。

## 挙動が変わったもの

ありません。

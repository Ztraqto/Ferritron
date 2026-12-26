# Ferritron 2.5 から 3.0 へ

3.0.0 Experimental 1 には、プラグインのコード、C ABI（版 3）、パラメータの ID、保存データを壊す変更はありません。

## 必要な作業

版の指定だけを書き換えます。`"2.x"` の指定は 3.0.0 を受け入れません。

```toml
ferritron = { path = "...", version = "3.0.0" }
```

`ferritron` 以外の Ferritron のクレート（`zkr-ferritron` など、Ferritron に依存する別のリポジトリのものを含む）に
版の指定があれば、同じように書き換えてください。`cargo ferritron` も 3.0.0 のものを使います。

## 使えるようになったもの

- Blood でのプラグイン開発（実験的）。README の「Blood でプラグインを書く」と `examples/blood-gain`、`examples/blood-synth`。
- コンパニオンライブラリの HTML エディタ（`ferritron_macros::companion_web!`、実験的）。

## 挙動が変わったもの

ありません。

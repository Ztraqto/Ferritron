# 変更履歴

[English](CHANGELOG.en.md) | **日本語**

Ferritron における主な変更点です。バージョンは [Semantic Versioning](https://semver.org/) に従い、
ワークスペース内のすべてのクレートが 1 つのバージョンを共有します（`Cargo.toml` の
`[workspace.package]`）。プラグインからは `ferritron = { path = "...", version = "2.0.0" }` のように
バージョンを指定でき、実行時には `ferritron::VERSION` で読み取れます。

## 2.5.2 Alpha 10 — 2026-12-30

おもに macOS（Apple Silicon）での不具合の修正と、小さな追加です。破壊的変更はありません。すべてのクレートが 2.5.2 であり、
`version = "2.5.0"` の指定で受け入れられます。

**確かめた範囲**: 「修正（macOS）」の多くと `Input::Pinch` は、[@asonas](https://github.com/asonas) さんが Apple Silicon の環境で、
2.5.0 Alpha 8 または 2.5.1 Alpha 9 に修正を当てて確かめたものです（検証用のプログラムと `auval` を使い、DAW では試していません）。
2.5.2 は、Windows で作った universal のバンドルを Intel 版 macOS 26.7 の仮想マシンで動かし、検証用のプログラム、AU v2 と AUv3 の
`auval`、AUv3 の別プロセスでの起動、スタンドアロンの大きさの変更を確かめました。Apple Silicon の Mac でも DAW でも動かしていません。

**謝辞**: 「修正（macOS）」（universal のビルドのクラス名、`auval` と `family()` の修正、⌘ を押しながらのキーを除く）は、
@asonas さんが問題を見つけて再現し、修正を書いてくださったものです。`Input::Pinch` も追加してくださいました。
ありがとうございます。

### 追加

- GPU エディタ（macOS）: トラックパッドのピンチが `Input::Pinch { x, y, factor, modifiers }` として届きます。`factor` は
  今の拡大率に掛ける数で、指を広げると 1 より大きくなり、1 回の操作の間に何度も届きます。`Input` は `#[non_exhaustive]` なので、
  今あるエディタはそのままビルドできます。確かめたのは模擬のイベントだけで、指での操作は未確認です。Windows ではまだ届きません。
- FNG: 記録した描画命令を読み取れるようにしました（`Scene::commands`、`fng::Command`、`Stops::iter`）。
  FNG のエディタの絵を、別のレンダラ（ZKR など）で描くためのものです。

### 修正（macOS）

- AUv3: `cargo ferritron bundle` が AUv3 の段階で止まり、その後の CLAP や VST3 も作られない不具合を直しました。
- AUv3: ホストが別プロセスで開くと、起動が終わらない不具合を直しました。拡張が、サンドボックスに拒否される方法で
  プラグインの dylib を読んでいました。今の形での起動は 2.5.0 Alpha 8 で確かめたものです。
- AUv3: universal のビルドで、2 つのアーキテクチャのクラス名が違い、片方で AUv3 を開けなくなる問題を直しました（こちらで追加した
  修正です。Intel の側だけを動かして確かめました）。
- AUv3: `auval` に合格しない不具合を直しました。保存した状態に、プラグインのものと違う製造元コード（`FrV2`）が入っていました。
  これまでに保存した状態も読み込めます（問題を見つけたのは @asonas さん、修正はこちらです）。
- AU: Web エディタを開くと panic し、画面が出ない不具合を直しました。エディタは、ビューがホストのウィンドウに入ったときに開きます。
  エディタを開けないとき、ホストには `nil` ではなく空のビューが渡り、Ferritron のログに記録されます。
- AU: エディタを開いたまま、メインスレッド以外で AU を閉じると落ちることがある不具合を直しました。
- AU: プラグインの処理が失敗したブロックで、入力がそのまま出力に残ったり、ホストのバッファの外に 0 を書き込んだりする不具合を直しました。
- AU: レンダリング中に別のスレッドから送られたノートや、時刻を指定したパラメータの変更が、まれにエラー（-50）で失われる不具合を
  直しました。待ち行列はロックを使わなくなりました。
- GPU エディタ: ウィンドウが覆われている間の変化が、見えるようになっても描かれない不具合を直しました（覆われた状態を模擬して確認）。
- GPU エディタ: ⌘ を押しながらのキー（⌘C、⌘V、⌘A など）が、ホストのメニューより先に、フォーカスのあるエディタへ届くように
  しました（`wants_key` が true のものだけ）。⌘ や Control を押している間の文字は、`Input::Char` として届きません。
- FNG: Menlo の太字を指定しても、標準の太さの書体が選ばれる不具合を直しました。
- FNG: Mac の古い形式の名前しか持たない書体（Helvetica など）で、`family()` が空になり、登録しても名前で選べない不具合を直しました。
- スタンドアロン: エディタがウィンドウの大きさに追従し、最小・最大・縦横比の制限と、エディタからの大きさの変更（`request_resize`）が
  働くようにしました。Hide、Quit、Minimize、Close のメニュー（英語）も付きました。縦横比の制限と `request_resize` は、
  画面に出さないウィンドウで確かめただけです。
- `cargo ferritron bundle --dev`: 署名に失敗して止まる不具合を直しました。

### 修正（Windows）

- GPU エディタ（D3D12）: GPU のデバイスを失ったあと（エラー、ドライバの更新やリセット）、
  エディタが約 5 秒止まっていた不具合を直しました。新しいデバイスに古いサーフェスを使い回していたため、
  1 回目の作り直しが必ず失敗し、次の試行を待っていました。サーフェスも作り直すようにし、
  約 0.3 秒で描画に戻ります。切り替わるまでは最後のフレームが表示されたままです。
  デバイスを明示的に破棄（`wgpu::Device::destroy`）したときにプロセスごと終了する問題も直りました。
  macOS も同じ処理になりますが、型確認のみです。
- `cargo ferritron bundle --target universal-apple-darwin`: Mac 以外で作ると、アプリの起動プログラムを作る段階で止まる不具合を
  直しました。
- `cargo ferritron bundle`（Windows から macOS 向け、`rcodesign` で署名）: AUv3 の拡張に App Sandbox の権限が入らず、macOS が AUv3 を
  登録しない不具合を直しました。

## 2.5.1 Alpha 9 — 2026-12-27

2.5.0 Alpha 8 に、修正を 1 つだけ加えた版です。破壊的変更はありません。すべてのクレートが 2.5.1 であり、
`version = "2.5.0"` の指定で受け入れられます。

- 修正（Apple Silicon の macOS）: 共有メモリ（DirectLink、MegaLink、`ferritron::share`）を、同じプロセスやほかの
  プロセスから 2 回目に開けないことがありました。`shm_open` は可変長引数の関数ですが、固定の引数で宣言していたため、
  arm64 では新しい領域の権限が不定になっていました。Intel の Mac、Windows、Linux には影響ありません。

## 2.5.0 Alpha 8 — 2026-12-21

ZKR でエディタを作るプラグイン向けのリリースです。破壊的変更はありません（`docs/migration-2.5.md`）。
すべてのクレートが 2.5.0 であり、`version = "2.2.0"`、`"2.1.0"`、`"2.0.0"` の指定で受け入れられます。

### Wipper 事前チェック

- J11 独自のキャプチャデバイスを開くプラグインは `Process::OWNS_INPUT` を設定します。これにより、スタンドアロンホスト（Windows、Linux、macOS、iOS）は既定の入力を開かなくなります（`audio_flags` の `AUDIO_OWNS_INPUT`。古いプラグインでは未設定）。

- A01 AU が任意のサイドチェーンをメイン出力とは別に取得するようにしました。
- A02 AU がコアのテール長を報告し、不明なテール長の場合は開いたまま維持するようにしました。
- A03 AU がスケジュールされたオフセットを保持し、レンダリング間でサンプルランプを引き継ぐようにしました。
- A04 AU が両方のトランスポートコールバックを受け入れ、データ欠落時に再生状態を維持するようにしました。
- A05 AU が有効化とレンダリングの失敗をホストへ伝播するようにしました。
- A06 AU がビュー作成に失敗した際にエディタを解放するようにしました。
- A07 AU と LV2 がエディタのリサイズ要求をコンテナへ転送するようにしました。
- V01 Wipper が録音インスタンスへアクセスせずにエディタを識別するようにしました。
- V02 LV2 が復元時にコントロールの基準値を取り込むようにしました。
- V03 空の LV2 実行でコントロール変更を保留のまま残すようにしました。
- V04 LV2 がシリアライズ後の状態サイズが増えたときに状態のコピーを再試行するようにしました。
- V05 LV2 がトランスポートイベントでブロックを分割し、負の再生速度を追跡するようにしました。
- V06 LV2 が小節開始位置を進め、部分的な拍子情報を保持するようにしました。
- V07 LV2 がサイドチェーンポートを任意としてマークし、ステレオペアをグループ化するようにしました。
- V08 Cocoa LV2 が新しい子ビューを返し、子ビューがない場合は拒否するようにしました。
- F01 Wipper がスムージングされた録音ゲインをサンプルごとに適用するようにしました。
- F02 状態の読み込みで、値を適用する前にエントリとストアデータを検証するようにしました。
- F03 CLAP がトランスポート変更を各イベントのオフセット位置で処理するようにしました。
- F04 CLAP が拒否された編集を保持し、保留中のゲインジェスチャーを統合するようにしました。
- F05 VST3 と CLAP がオートメーション容量を超える最終値を保持するようにしました。
- F06 AU と CLAP のオーディオコンシューマーが、使用中の編集キューをスピンせずにスキップするようにしました。
- F07 VST3 と CLAP が、復元が拒否された際に実際のウィンドウサイズを保持するようにしました。
- F08 透過型レコーダーがバイパス中も処理を継続できるようオプトインできるようにしました。
- F09 状態の読み込みが成功した際に、それ以前の保留中の一括値変更を取り消すようにしました。
- F10 macOS VST3 が保留中のホスト通知をメインキューでポーリングするようにしました。
- F11 CLAP がエディタ変更を、ソート済み時刻付き出力イベントより前に送信するようにしました。
- F12 AU の MIDI パケットがサンプルオフセットを保持するようにしました。
- I01 Wipper がフォーマットモジュール間で独立したライブキーを使うようにしました。
- I02 DirectLink が最初の未公開スロットで所有権取得を直列化するようにしました。
- I03 DirectLink がポート再開時に放棄されたライターを回復するようにしました。
- I04 ピアが共有ヘッダの初期化を完了し、一時的なオープン失敗を再試行できるようにしました。
- I05 Darwin のマッピングリースが再利用時に古い名前を回復し、サイズ設定失敗時に後片付けするようにしました。
- I06 Darwin が名前の変更を並行するオープンおよびクローズに対して直列化するようにしました。
- I07 MegaLink が次の読み取り成功より前にオーバーランを報告するようにしました。
- I08 無制限の MegaLink の存在確認でライタープロセスを検証するようにしました。
- I09 Wipper が拒否されたオーディオを報告し、リーダーの停滞中も送信を継続するようにしました。
- G01 Cocoa のリサイズ要求がバッキングスケールに依存せずポイント単位を使うようにしました。
- G02 Wipper がコンパクトなフルウィンドウを実際のリサイズ制限内で復元するようにしました。
- G03 コンパクトなエディタ向けに、明示的な最小サイズに 100 px 未満を指定できるようにしました。
- G04 開いているエディタが、ローカル変更とは独立して状態の復元を追跡できるようにしました。

### ZKR エディタ

- ZKR（Ztraqto Kanvas Renderer、FNG の後継）は `.zkr` の画面定義からプラグインのエディタを描画します。
  `zkr-ferritron` クレートにより `gpu_view::GpuEditor`（`ZkrAdapter<E>`、`backend = "gpu"`）として
  GPU（wgpu）または CPU 上で動作し、パラメータ、オートメーションジェスチャー、DPI スケール、External
  Floating Canvas（後述の外部ウィンドウ）、外部 3D、プラグインを動かしたまま画面を再読み込みする
  Development Mode に対応しています。ZKR は独立したリポジトリで Ferritron に依存しており、逆向きの
  依存はありません。FNG はそのまま残り、変更はありません。プラグインの設定方法は `docs/zkr.md` を
  参照してください。

### 外部ウィンドウ（`gpu_view`）

- `Ui::open_window::<E>(id, WindowOptions)` により、エディタとは別にトップレベルウィンドウを開けます。
  各ウィンドウは専用のエディタ `E`（任意の `GpuEditor`、`FngAdapter<_>` も可）と独自の `Ui` で描画され、
  パラメータ・インスタンス・GPU デバイスをエディタと共有します。それぞれに `WindowId` を付けていくつでも
  同時に開け、`close_window`、`is_window_open`、`window_ids`、`window_id`、`window_rect`、`move_window`、
  `window_group`、`take_window_events`（ユーザーが閉じたときの `WindowEvent::Closed`、`ScaleChanged`）を
  提供します。エディタを閉じると外部ウィンドウも閉じます。
- オプション: タイトル、サイズ、配置（エディタ中央、エディタ基準の相対位置、または画面座標）、
  最小 / 最大サイズ、リサイズ可否、フレームあり / フレームなし（`Decorations::Frameless`: Windows 11 での
  角丸、システムの影、リサイズ境界）、常に手前、ホストウィンドウによる所有、タスクバーボタン。
  フレームなしウィンドウの移動とリサイズは `GpuEditor::hit_test`（`FngEditor::hit_test`）の
  `HitTest::Caption` / `Resize(Edge)` / `Client` で制御します。
- 磁気ドッキング（`DockOptions`: 有効化、モニターごとにスケールされる論理ピクセルのしきい値、吸着対象:
  他のウィンドウ、エディタ、画面の作業領域）。ドッキングしたウィンドウはグループを形成し、リーダー
  （グループ内にエディタがあればエディタ、なければ最初に開いたウィンドウ）をドラッグするとグループ全体が
  移動します。他のメンバーはしきい値以内なら位置を保ち、それ以上引っ張るとグループから外れます。
  ホストのウィンドウが動くと、エディタにドッキングしているウィンドウも追従します。
- モニターごとの DPI: ウィンドウはモニターごとの DPI に対応します（変化時に `Input::ScaleChanged`）。
  エディタが使わないキーは、エディタビューと同様にホストへ渡ります。
- Windows: 完全実装・テスト済み（`tests/external_window.rs`）。macOS: `NSWindow` 実装、型検査のみで
  未テスト。ドッキングとタスクバーオプションはありません。macOS のフレームなしウィンドウも Windows と
  同様に `resize_border` とエディタの `HitTest::Resize` 領域でリサイズでき（ビューがドラッグを追跡、
  `min_size` / `max_size` を維持、リサイズカーソル表示、macOS 15 以降は斜めカーソルに対応）、Mac 用の
  チェックリストを `docs/external-windows.md` に用意しました。`examples/gpu-windows` のフレームなしパネルは
  リサイズ可能です。Linux、iOS、AUv3 アプリ拡張、Web では `WindowError::Unsupported` を返します。
  詳細は `docs/external-windows.md`、サンプルは `examples/gpu-windows` を参照してください。

## 2.2.0 Alpha 7 — 単独では未公開（Alpha 8 で公開）

破壊的変更はありません（挙動が変わる点は `docs/migration-2.2.md` にまとめています）。すべてのクレートが
2.2.0 であり、`version = "2.1.0"` または `"2.0.0"` の指定で受け入れられます。

### FNG: 大幅なメモリ削減と、動かない部分の 1 回描画（「ベイク」）

- 1800×1050 ピクセル（1.5× で 1200×700）の FNG エディタのメモリ使用量を 1 プロセスで
  `examples/mem_bench.rs` により計測しました（数値は `docs/performance.md`）: CPU 描画は 105 MB → 約 16 MB
  （プライベートメモリ）、GPU 描画は 397 MB → 約 146 MB（うち約 110 MB は FNG が何かを作る前の D3D12
  インスタンス・アダプター・デバイスなどグラフィックスドライバー自身の分）になりました。
- `FngEditor::draw_still` と `FngEditor::still_version`（どちらも既定実装ありのため既存エディタは
  変更不要）: 動かない部分（パネル、ラベル、目盛り、画像）を 1 回だけ描いて保持し、`draw` では動く部分
  （ノブ、メーター、数値、アニメーション）だけを描きます。GPU では動かない部分を 1 枚のレイヤーテクスチャに
  保持します（`fng::LayerId(u32::MAX)` を予約）。CPU では余分なバッファを持たず、毎フレーム動く部分が
  あった領域の下だけ静止部分を再描画します（計測したエディタで 1 フレーム約 59 → 23 ms）。
- `gpu-view` なしで同じことを行う `fng::CpuRenderer::render_baked`、`fng::Bake`、`fng::BakeStats` と、
  フルフレーム描画後にキャッシュを解放する `CpuRenderer::trim` を追加しました。
- CPU レンダラー: レイヤーを 8 ビット乗算済み形式にし（以前は 32 ビット浮動小数点）、ウィンドウフレームを
  ビューのバッファへ直接描画するようにしました。大きな塗りつぶしは帯状に分割して描画し、シャドウマスクは
  16 ビット化して繰り返される中央行を 1 回だけ保持し、グリフキャッシュとシャドウキャッシュは各 4 MB に
  制限しました。`PixelFormat::Rgba8` の描画結果は以前とバイトあたり最大 3 異なる場合があります
  （GPU と同じ 8 ビット丸めのため）。
- Windows ではシステムフォントをメモリへ読み込む代わりにメモリマップするようにしました（以前のフォント使用量
  48 MB の大半を削減）。
- GPU レンダラー: アトラスのメモリ側コピーを廃止し（GPU 上のテクスチャコピーで拡張）、256×256 より大きい
  マスクは 128×128 のタイルとして保持するようにしました。2 フレーム未使用のシェルフはアトラスを拡張する
  前に再利用し、画像のピクセルデータはアップロード後に破棄します。`gpu-view` は wgpu に 8 MB の
  メモリブロックと FNG に必要なバインドグループサイズだけを要求するようにしました。

### エディタ以外のメモリ削減

- Web エディタ（Windows）: 先行起動されたブラウザ（`[view] preload`、約 230 MB）は、インスタンスが存在して
  エディタが開かれていない状態が 5 分続くと終了するようになりました。次のエディタはその際、初回と同様に開きます
  （約 60 ms ではなく 300 ms 以上）。
- ARA: メモリに保持していた音声ファイル全体（サンプル・チャンネルあたり 4 バイト、48 kHz ステレオ 5 分で
  約 115 MB）を、ホストがサンプルアクセスをオフにしたときに解放し、再びオンにしたときに読み込み直すように
  しました。解析済みのノート情報は保持されます。
- AI Access（MCP）: キャプチャ用リングバッファ（48 kHz でインスタンスあたり 7.7 MB、192 kHz で 31 MB）を
  AI Access オフ時に解放し、サンプルレート変更で置き換えられたリングも解放するようにしました（以前は
  インスタンス破棄まで保持されていました）。
- データストリーム（`[streams]`、タップ以外）: バッファ（値あたり 16 バイト）はエディタが開いている間だけ
  存在し、リーダー向けには最新の値だけを保持するようにしました。
- プロセス分離: 状態の保存と読み込みを行うホストプロセス側のインスタンスを、全インスタンス作成時ではなく
  最初に必要になったときに作るようにしました。
- VST3: インスタンスを無効化した際、アクティブなインスタンス数を超える分のオートメーションキューバッファ
  （各 266 KB）を解放するようにしました。
- `dsp::Oversampler` が入力サンプルを最大 512 サンプルのチャンクで処理するようにしました（4096 × 8 で
  チャンネルあたり約 1 MB 削減、わずかに高速化）。65536 サンプルを超える `dsp::DelayLine` は、2 のべき乗への
  切り上げで 8 分の 1 を超える増加が生じる場合に切り上げないようになりました（その場合 `capacity()` は
  `max_delay + 2`）。`PartitionedConvolver` / `TwoStageConvolver` は同じインパルス応答・ブロックサイズの
  コンボルバー間でスペクトルを共有し、同じ長さの FFT はプランを共有するようにしました。
- GPU: IIR バンクとコンボルバーの入力キューを 16 ブロックではなく 4 ブロック（またはレイテンシの 2 倍）に
  しました。
- WebAssembly 分離: インスタンスなしでの呼び出し用サンドボックス（`to_plain`、`format_param` など）を
  必要時に作成し、最後のインスタンスとともに解放するようにしました（ゲストメモリ約 1.2 MB）。
- ノードグラフ: 各ノードが最も幅の広いノードに合わせた 1 組の入力バッファを共有するようにしました。

### 他のプラグインを読み込むプラグイン向け、Ear Safety、ファイルの出し入れ

- **インストゥルメントでもサイドチェーン入力を持てるようにしました**（インストゥルメントのプロジェクトファイルで
  `[audio] sidechain`）。インストゥルメント唯一の音声入力となり、VST3 では音声入力バス 0（aux）、CLAP では
  入力ポート 0、LV2 では出力の前のサイドチェーンポートになり、エフェクトと同様に `ctx.sidechain()` で
  読み取れます。以前はシムがインストゥルメントのサイドチェーンを捨てていました。サイドチェーンを持たない
  インストゥルメントのバスとポートは変わりません。
- **インスタンスごとのパラメータ名**（`ferritron.param-labels.v1`、C ABI ヘッダおよび両シム）:
  `InstanceHandle::set_param_label(index, name, hidden)`、`param_label`、`set_param_text`（値テキスト用の
  関数）、`labels_changed` を追加しました。実行時まで内容がわからないパラメータ向けに、スロットを宣言し
  （`[params.slot] repeat = N`）インスタンスごとに名前を付けられます。ホストには新しい `REQUEST_LABELS` ビットを
  通じてメインスレッドで通知されます（VST3 は `restartComponent(kParamTitlesChanged)`、CLAP は
  `params->rescan(INFO | TEXT)`）。ホットリロードプロキシはこれを転送し、プロセス分離と WebAssembly 分離は
  プロジェクトファイルの名前を維持します（`abi::Coverage`）。`testing::Harness` の `host_param` と
  `text_index` もホストと同様にラベルを返します。
- **Ear Safety**（`ferritron::ear_safety`、全プラグイン対象、**既定はオフ**）: プラグインとバイパスの処理後、
  各ブロックの出力を BS.1770 短期ラウドネス（K 重み付け、3 秒、10 ms ステップ）で計測します。0 LUFS を超えるか、
  NaN または無限大のサンプルが出ると、5 ms 以内に出力を無音へフェードし、ユーザーが解除するまで遮断を保ちます
  （`InstanceHandle::ear_safety_tripped()`、`resume_ear_safety()`）。`InstanceHandle::ear_safety()` /
  `set_ear_safety(on)` でプラグイン単位に読み書きできます（プラグイン設定の `ferritron.ear_safety` に保存され、
  そのプラグインの全インスタンスに一括適用されます）。耳元での音量（システム音量、ヘッドホン）はプラグインからは
  わかりませんが、短期 0 LUFS はマスタリング済みの音楽を大きく上回ります。遮断されたことを表示して解除手段を
  提供するまでは既定オフとしています（誰も解除できない遮断は、ホストが読み直すまでプラグインを無音にしてしまうため）。
  プラグインは `set_ear_safety(true)` で有効にできます（`ear_safety::DEFAULT_ON` は `false`）。
- `gpu_view::Ui::window()`: ビューのネイティブウィンドウ（`HWND` / `NSView`）を返します。ビューの中に独自の
  ネイティブウィンドウを配置するエディタ向けです。
- `gpu_view` のファイル入出力（Windows）: エディタにドロップされたファイルは `Input::FilesDropped` として届き
  （パスは `Ui::take_dropped_files`）、`Ui::drag_files(paths)` でエクスプローラーと同様にシェルのデータオブジェクト
  （`SHCreateDataObject`、`SHDoDragDrop`）を使ってエディタからファイルをドラッグアウトできます（ホストのトラックや
  デスクトップなどへ）。エディタ自身のドラッグを自分自身にドロップした場合は無視します。macOS ではまだ動作しません。
  ドロップはビューのウィンドウに登録した OLE `IDropTarget`（`RegisterDragDrop`、スレッドで OLE が使えない場合は
  従来の `WM_DROPFILES`）で受け取ります。ホストが自身のウィンドウにターゲットを登録していると、ビューの
  `WM_DROPFILES` より先にホストがドロップを受け取ってしまうためです。

### 修正

- LV2: `ferritron-lv2` には LV2 1.18 から書き出した定義が含まれており、その ISC ライセンスはすべての複製に
  表示を求めているため、`crates/ferritron-lv2/LICENSE-LV2` を追加し、クレートのライセンスを
  `(MIT OR Apache-2.0) AND ISC` としました。
- CLAP: ARA SDK なしでシムがコンパイルできない問題を修正しました（`CLAP_PLUGIN_FEATURE_ARA_SUPPORTED` が
  ARA SDK の `ARACLAP.h` で定義されているため）。
- gpu-view: フレーム描画中にリサイズがビューへ届いた場合（エディタが `draw` 内から `Ui::request_resize` を呼び、
  ホストが即座にウィンドウをリサイズした場合）、テクスチャを保持したままサーフェスを再構成してしまい、wgpu の
  検証エラーでデバイスが置き換わり、次のフレームでホストがクラッシュすることがありました。リサイズはフレームの
  表示完了後まで待つようにしました（GPU・CPU とも）。
- macOS: 名前付き共有メモリ（DirectLink、MegaLink、`share`、ランタイムカウンタ）がまったく開けませんでした。
  `shm_open` の名前が 32〜37 バイトあり、macOS の上限 31 バイトを超えていたためです（`ENAMETOOLONG`）。
  長すぎる名前は `/fr-` と元の名前全体のハッシュを使うようにしました（`shmem::short_path` および
  `ferritron_megalink.h`）。Linux と Windows の名前は変わりません。
- macOS: `megalink::now_ns`（および DirectLink と MegaLink のすべてのタイムスタンプ）が常に 0 になっていました。
  macOS では存在しない Linux の `CLOCK_MONOTONIC` 番号でクロックを問い合わせていたためです。libc の定数を
  使うようにしました。

## 2.1.0 Alpha 6 — 2026-12-05

破壊的変更はありませんが、`gpu_view::FileDialog` に新しいフィールド（`folder`）が追加されました。
`..Default::default()` を使わず全フィールドを明示して `FileDialog` を構築しているコードでは `folder: false` を
追加してください。

**Rust 1.99 以降が必要です**（ワークスペースの `rust-version`。以前は 1.89）。`rustup update stable` で
更新してください。

### セキュリティ修正

- WebAssembly 分離（`ferritron-wasm`、分離 Level 2）: wasmtime を 50.0.3 → **50.0.4** に更新しました。
  RUSTSEC-2026-0633〜0648 を修正します（メモリ破壊、Cranelift のオフセットオーバーフロー、バルクメモリ上の
  Spectre ガード欠落、古いスタック上限など、ゲストがホストをクラッシュまたは破壊し得る問題を含みます）。
- Unix の共有メモリ（DirectLink、MegaLink、リソース共有、プロセス分離）: 既存の領域やシグナルパイプは、
  同じユーザーの所有かつ十分なサイズがある場合のみ使うようにしました。`/dev/shm` や `/tmp` は全ユーザーで
  共有されるため、別ユーザーが先に作成してデータを読み書きしたり、小さすぎる領域でプラグインをフォルトさせたり
  できました。`ferritron_megalink.h` も同様に別ユーザーの領域を拒否します（`FERRITRON_MEGALINK_ERROR`）。
- 一時フォルダ内のログファイル（`ferritron-isolation.log`、`ferritron-companion.log`、`ferritron-wasm.log`）:
  Unix ではシンボリックリンクを辿らず、かつ自分の所有ファイルである場合のみ開くようにしました（新設の
  `util::open_temp_file`、`util::append_temp_log`）。`/tmp` に仕掛けられたリンクで別ファイルへ追記させることを
  防ぎます。
- ホットリロード（デバッグビルド）: Unix では読み込むライブラリのコピーとログを、本人のみが開けるフォルダ
  `<temp>/ferritron-hot-reload-<uid>` に置くようにしました（`util::private_temp_dir`）。別ユーザーが作成した共有の
  `/tmp/ferritron-hot-reload` で読み込み前にコピーを差し替えられる問題を防ぎます。
- MCP: 同じ理由で、`capture_audio` の WAV ファイル出力先を `<temp>/ferritron-mcp` から
  `<Ferritron data folder>/mcp-captures` に変更しました。またハブ、プラグイン、ブリッジは、相手がトークンを
  持っていることを証明するまでハンドシェイク行を最大 64 KiB に制限して読み込むようにし
  （`mcp::read_handshake_line`）、ローカルプログラムが無制限に長い行をメモリに溜め込ませられないようにしました。
- `pin-project-lite` を 0.2.17（yanked）→ 0.2.19 に更新しました。
- Android: 2.0 以降 `ferritron-core` が Android 向けにビルドできませんでした（`extend.rs` が Android の libc にない
  `libc::Elf64_Ehdr` を使っていたため）。Windows や macOS の経路と同様に、ELF ヘッダをオフセットから読むように
  しました。
- Rust 1.99 に伴い、非推奨になった `AtomicU32::fetch_update` を `try_update` に置き換えました。

### フォルダ選択ダイアログ

- `gpu_view::FileDialog::folder(title)`（フィールド `folder`）: システムのフォルダ選択ダイアログを追加しました。
  出力フォルダを選ぶために保存ダイアログを流用する必要がなくなります。Windows（`FOS_PICKFOLDERS` 付きの
  `IFileOpenDialog`）と macOS（`NSOpenPanel`）に対応します。Windows では Wipper で使用中、Mac では未確認です。

### エディタ独自のサイズ制限

- `Ui::set_size_limits(Some(SizeLimits { min, max, aspect }))`: GPU エディタが独自のリサイズ制限と維持する
  縦横比を設定でき、実行中にも変更できます（例: 等倍拡大のみのコンパクトレイアウトと、自由にリサイズできる
  フルレイアウトの切り替え）。`None` で `[view]` の制限に戻ります。古い制限外のサイズへ変える場合は
  `request_resize` の前に設定します。
- 新しい拡張 `ferritron.view-limits.v1`（`ferritron_abi.h` の `ferritron_view_limits_api`、`ferritron_view_limits`、
  および `abi::ViewLimitsApi`、`abi::ViewLimits`）: `get(view, out)` が開いているエディタの制限を返し、それが
  返る間は `ferritron_view_api` の制限と `ferritron.view-aspect.v1` に優先します。GPU ビューが提供しますが
  （生成された `PluginMeta::view_limits`）、`[view] process` からは提供されません。ホットリロードプロキシはこれを
  転送し、プロセス分離と WebAssembly 分離は転送しません。
- VST3: `checkSizeConstraint` がこの制限と比率（これまで VST3 が維持していなかった `[view] keep_aspect` の比率も
  含む）に従い、ユーザーがより大きく動かした辺を基準にします。
- CLAP: `get_resize_hints` と `adjust_size` がこれらに従い、`set_size` は調整後のサイズから 1 ピクセル以内の
  サイズを受け入れます。CLAP でエディタの `request_resize` が動作するようになりました。ヒント変更をホストへ
  伝えたうえで要求し、受け入れられたサイズをシムが適用します。
- スタンドアロン（Windows）: ドラッグ中にウィンドウがエディタの制限と比率に従うようになり（`WM_SIZING`、
  `WM_GETMINMAXINFO`）、`request_resize` でウィンドウサイズが変更されます（以前は動作していませんでした）。
  Audio Units と macOS スタンドアロンは `[view]` の制限のままです。
- テスト済み: `ferritron-gpu-view` の `cpu_view` テスト（指定どおりの制限、整数比）、ABI レイアウトファイルの
  再生成。シムは Wipper でビルド済みですが、ホスト上でのリサイズは未試行です。

### C / C++ からの MegaLink 利用

- 新規追加 `crates/ferritron-core/include/ferritron_megalink.h`: Ferritron で書かれていないプログラム（OBS ソース、
  配信ツール、ゲームエンジンなど）向けの MegaLink リーダー側 API です。ライブラリ不要で `static inline` 関数のみから
  なる単一ヘッダで、`ferritron_megalink_join`（チャネルを新規作成せず、誰かが作るまでは
  `FERRITRON_MEGALINK_NOT_FOUND`）、`_read`（レコード取得で 1、追いつきで 0、必要サイズ付きで `_TOO_SMALL`）、
  `_wait`、`_has_writer`、`_pending`、`_max_record`、`_now_ns`（レコードの時計。Windows では OBS の `os_gettime_ns` と
  同じ `QueryPerformanceCounter`）、`_close` を提供します。フォーマット **MegaLink 1**（`FML1`）として読み取り、
  そのレイアウトは固定され、別のフォーマットのチャネルは拒否されます（`FERRITRON_MEGALINK_INCOMPATIBLE`）。
  Windows および Unix の 64 ビット環境向けです。Wipper の OBS ソース「Wipper Audio」のために追加しました。
- Windows で確認済み: `tools/shim-tests` で C11 および C++17（MSVC）としてコンパイルし、両方で Rust のライターから
  読み取りを検証しました（順序・タグ・時刻・バイト列、4 KiB リングを一周する 5000 レコード、遅れたリーダーの
  スキップと欠落カウントが Rust リーダーと完全一致すること、小さいバッファでも次のレコードが保持されること、
  全速力のライタースレッド下でも破損レコードが出ないこと、双方向の存在確認、別プロセスからのレコード受信、
  未作成チャネルへの join でチャネルを作らないこと）。Clang（C・C++）と GCC（MinGW）でもコンパイル確認済み
  （アトミック操作の別経路を通ります）ですが、Linux と macOS では未実行です。

## 2.1.0 Alpha 5 — 単独では未公開（Alpha 6 で公開）

プラグインコード、C ABI（バージョン 3）、パラメータ ID、保存状態に対する破壊的変更はありません。
1 つだけコマンドが必要なケースがあります。2.0 の `cargo ferritron sync` で生成された Cargo.toml
（`default-features = false`）を持ち、`[mcp]`、プロセス分離、または `[view] process = true` を
使っているプラグインでは、`cargo ferritron sync` を一度実行してください（ビルド時に案内が出ます）。
詳細は [docs/migration-2.1.md](docs/migration-2.1.md) を参照してください。

### MegaLink: プラグインとプロセス間のストリーム

- 新規追加 `ferritron::megalink`（feature `megalink`、既定で有効）: DirectLink が 1 ポートあたり 64 個の
  float を運ぶのに対し、MegaLink チャネルは名前付き共有メモリの 1 本のリング（4 KiB〜1 GiB）でレコードの
  ストリームを運びます。ライターは 1 つで、待機・ロック・メモリ確保を一切行わず（オーディオスレッドで安全）、
  複数のスライスから 1 レコードを集めて書き込めます（`write(tag, &[as_bytes(left), as_bytes(right)])`）。
  リーダーはいくつでも自分のペースで読め、リング 1 周分遅れると先頭へスキップして欠落数を数え、破損した
  レコードは決して返しません（ライターは書き換える直前にそのバイト範囲をマークします）。レコードにはタグ、
  連番、全プロセス共通の単調時計 `megalink::now_ns()`（DirectLink が以前から使っていた時計を
  `shmem::clock_ns` に統合）のタイムスタンプが付きます。`has_reader` / `has_writer` で相手の有無がわかり、
  解放せずに終了したプロセスのライターは置き換えられます。ソースコードが `ferritron::megalink` を
  使っていると `cargo ferritron sync` が自動で有効にします。Wipper（DAW からマスターバスを取り出す
  レコーダー）のために追加しました。
- Windows で確認済み: デバッグおよびリリースで単体テスト 11 件（順序、ラップアラウンド、遅れたリーダー、
  全速力ライタースレッド下での無破損、小さいバッファ、レコードサイズ上限、単一ライターと終了済みライターの
  置換、最初の利用者による容量決定、存在確認、**別プロセスからのレコード受信**）と、`tests/megalink_alloc.rs`
  （`--features alloc-check`: 1000 ブロックの読み書きでメモリ確保ゼロ）を確認しました。
  x86_64-unknown-linux-gnu と aarch64-apple-darwin は型検査済みですが、実行はしていません。

### 単一ソースからの C ABI 生成

- Rust の構造体を ABI レイアウトの単一の情報源にしました。`ferritron_core::abi_layout` が C 側での
  各フィールド名を定義し、テストで Rust 構造体とサイズ・アライメント・全オフセットを照合します。そこから
  `include/ferritron_abi_layout.h`（64 ビット環境と wasm32 向けに全サイズとオフセットを静的アサート、
  `ferritron_abi.h` からインクルード）、`bindings/csharp/FerritronAbi.g.cs`（C# バインディングの明示的
  レイアウトで使用し、登録時に全構造体のサイズを検証）、`crates/ferritron-wam/web/abi.js` を生成します。
  `FERRITRON_UPDATE_ABI=1 cargo test -p ferritron-core --lib abi_layout` でこれらを書き換えます。
  この環境変数なしでは、いずれかが古いままだとテストが失敗します。`ferritron-wasm` も同じ表に対して
  wasm32 定数を検証します。
- **修正: Web ビルド（WAM）が 2.0 以降読み込めなくなっていた問題を修正しました。** `guest.js` が
  依然として ABI バージョン 1 を要求し、1.x の `process` を呼んでいました。生成されたレイアウトを読み込み、
  パラメータ変更を ABI 3 のキューとして、ブロックを `ferritron_process_data` として渡すようにしました。
  gain と sine-synth の Web バンドルを Node 上で確認済み（パラメータ、ノート、状態）ですが、ブラウザの
  AudioWorklet では未実行です。

### シムとプラグイン間の経路

- `abi::EXTENSIONS` にすべての拡張を列挙し、シムとプラグインの間に立つ各経路がそれぞれどう応答するかを
  宣言するようにしました（`abi::Coverage`: `Forward`、または理由付きの `Unsupported`）。経路の一覧から
  拡張が漏れているとテストが失敗します。
- ホットリロードプロキシ（`bundle --dev`）は以前、レイテンシ、レンダリング、エディタしか転送しておらず、
  dev バンドルのプラグインではスリープ、ホスト編集、トラック情報、メインスレッド要求、スピーカー配置、
  ボイス、ロール、説明情報、エディタサイズ、縦横比が機能していませんでした。これらすべてを各インスタンスが
  実行するコードへ転送し、シムが行った設定（ロール、ホストコールバック、トラック、配置）をリロード後の
  新しいインスタンスへ引き継ぐようにしました。ARA はリロード対象外です（文書化済み）。
- プロセス分離でも describe、view-aspect、voices を転送するようにしました。WebAssembly 分離では
  引き継がないものを明示しています。

### シム

- MIDI 変換を一本化しました: `ferritron_events.h` の `ferritron_event_from_midi` / `ferritron_event_to_midi` と
  コアの `Event::from_midi` / `Event::to_midi` を、VST2・CLAP・AAX シムおよび LV2・AU・スタンドアロン
  アダプタで使用します（以前は 6 か所に重複していました）。AAX 入力でキーとベロシティのバイトを 7 ビットとして
  扱えていなかった不具合も直りました。
- `tools/shim-tests`: 共通の C ヘルパーを C11 と C++17 でコンパイルし、Rust コアと結果を比較します
  （すべての MIDI ステータス・ベロシティバイト、ノートベロシティの丸め、イベントソート、無音判定）。
  SDK 不要で、Windows のワークフローで実行されます。

### ランタイム

- ワーカースレッドプールをベンダーごとに共有するようにしました。2.0 ではベンダーや Ferritron のバージョンに
  関係なく、プロセス内のすべての Ferritron ライブラリで 1 つのランタイムを共有していました。Runtime ABI
  バージョン 2 はベンダーキー（プラグインの `vendor`）を持ち、`ferritron_runtime_v1` の代わりに
  `ferritron_runtime_v2` を使うことで、2.0 と 2.1 のライブラリが別のプールを保つようにしました。

### コアの任意機能

- `mcp`、`directlink`、`share`、`isolation`、`hot-reload` を `ferritron-core` と `ferritron` の feature に
  しました（既定で有効）。既定をオフにするとこれらを省けます（CLAP のみの gain プラグインでリリースビルド
  Windows 868 KB → 536 KB）。`hmac`、`sha2`、`getrandom` は `mcp` 有効時のみ必要になります。
- `cargo ferritron sync` は、既定 feature が有効だった依存関係の既定 feature をすべて保ちつつ、プロジェクト
  ファイルが必要なもの（`[mcp]`、`[isolation] mode = "process"`、`[view] process = true`、`[ara]`）と
  ソースコードが使うもの（`ferritron::directlink`、`ferritron::share`）を有効にします。
- プロジェクトファイルが必要とする feature がオフの場合、`#[ferritron::plugin]` がその feature 名を示して
  ビルドを止めます。`bundle --dev` は常に `hot-reload` を有効にします。
- ワークスペースの `ferritron-core` 依存はコアの既定 feature をオフにし、コアを直接使うクレート（C++・C# の
  サンプル、`ferritron-mcp`）は必要なものだけを列挙します。

## 2.0.0 Alpha 1–4（2.0.0 以降の変更）

- `[view] keep_aspect = true`: リサイズ可能なエディタが既定サイズの縦横比を保ちます（`ferritron.view-aspect.v1`。古いコアは NULL を返します）。現時点では CLAP のみで、シムがホストに `preserve_aspect_ratio` ヒントを渡し、`adjust_size` が比率に従います。VST3 や他のシムはまだ対応していません。
- `ferritron::log`: プラグイン自身のログをメモリ内に保持します（プラグインコード内で捕捉したパニック、GPU フォールバックなど）。`ferritron-diag` はこれをレポートへ追加でき（`Report::add_log`）、レポートをプレーンテキストで書き出せます（`to_text`）。
- AU（macOS）: ホストがエディタを見つけられない問題を修正しました。`objc/view_factory.m` を参照する箇所がなく、`kAudioUnitProperty_CocoaUI` が指す Cocoa ビュークラスがリンカーに削られていたため、クラス名をそのファイルから返すようにしてバイナリに残しました。またビューがユニットへ自身のビューファクトリを問い合わせる（`kFerritronProperty_ViewFactory`）ようにし、同一プロセスで AU と VST3 として同時に読み込まれたプラグインが正しいコピーのコードでビューを作れるようにしました。これにより Intel Mac 上で AU、VST3、CLAP の動作を確認できました（2.0.0 Alpha 4）。
- macOS の GPU エディタ: 素の `CAMetalLayer`、Metal なしで CPU フレームをレイヤーの contents として表示、ファイルダイアログ（`NSOpenPanel` / `NSSavePanel`）、`Ui::screen_rect` / `monitor_rect` に対応しました。FNG は macOS で CoreText を通じてフォントを探します。型検査済みですが、Mac 上で個別には未確認です。
- `process`: オートメーション点、イベント、スムージングがないブロックは分割せず 1 塊として処理します。`channels_mut` は貸し出すチャンネルのみを書き込みます。
- CLAP: 各ブロックのコストが約 12 ns 減り、入力と出力で別のバッファを渡すホストではステレオフレームあたり 1.2 ns 減りました（Metis Clipper で計測、2026-11-30）。`ferritron_copy_quiet` は `memcpy` でコピーした後にコピー先を検査し、最初の有音サンプルで止めます（コピーと同時に検査するループは MSVC でベクトル化されずサンプルあたり 0.65 ns かかっていました）。シムはロックなしでエディタの編集カウントを読み、編集が待っているときだけロックします。`get_extension` はシムが毎ブロック問い合わせる 2 つの ID を最初に比較します。出力はビット単位で同一です。
- セキュリティ: RustSec アドバイザリのある依存関係を更新しました。wasmtime / wasmtime-wasi 50.0.1 → 50.0.3（WebAssembly 分離。ゲスト起因の異常終了、およびゲストにフォルダを与えないため Ferritron では露出していなかった Windows 上の WASI パス脱出）、time 0.3.45 → 0.3.55、url 2.5.8 → 2.5.9、cookie → 0.18.3。wasmtime 50.0.3 は `wasm` feature に Rust 1.97 以降を必要とします。
- パラメータキュー（LV2、AU）: 同じサンプルオフセットにある同一パラメータの 2 つの変更がホストの順序を保つようになり、最後の値が採用されます。以前は `QueueBuilder` が不安定ソートをしていたため、先の値で終わることがありました。
- `ferritron::diag::reveal` がエクスプローラーでスペースを含むパスのファイルを選択できるようになりました（引用符付きの `/select,` 引数でドキュメントフォルダが開いていました）。
- FNG: 小さい文字が細く灰色っぽく見える問題を改善しました（Metis Clipper で報告）。グリフをヒンティングなしでラスタライズしガンマ補正なしでブレンドしていたため、小さいサイズでステムが 2 ピクセルにまたがって部分カバレッジになり、暗い背景の明るい文字で顕著でした。現在は小さいサイズでグリフの部分カバレッジを持ち上げます（macOS や FreeType と同様のステムダークニング）。11 デバイスピクセルまでは最大適用し、26 ピクセルにかけてフェードアウトします。完全不透明と空のピクセルは変わりません。CPU と GPU の両レンダラーに適用されます（`glyph::rasterize` を共有）。
- エディタがホストのクリック操作を固まらせないようになりました（Athena-LX、Athena DIXA、Dixastor で報告: エディタがアニメーションし続ける一方でプラグイン内やホスト自身のウィンドウでクリックが効かなくなり、ウィンドウのドラッグもかくついていました）。Windows はスレッドへ入力イベントより先にポスト済みメッセージを渡すため、フレーム描画にフレーム周期と同じ時間がかかると描画ティックが常に待機し入力が届きませんでした。現在（Windows）はマウスやキーボードの入力が待っていればティックを 2 ms 先送りし（連続最大 4 回）、GPU モードでも前回 UI スレッドで要した時間の 2 倍が経つまで次のフレームを始めない（以前は CPU モードのみ）ことで、UI スレッドの半分以上をホスト用に空けます。
- エディタが画面上のウィンドウ位置を追跡できるようになりました（Dixastor の光の反射表現より）: `Ui::track_screen_position(true)` を使うと、ウィンドウが画面上で動くたびにフレームを描画します（プラグインのウィンドウはホストの子ウィンドウでありホストのドラッグ通知を受け取らないため、タイマーごとに `Ui::screen_rect` を比較します）。`Ui::monitor_rect()` はウィンドウがあるモニターの領域を物理ピクセルで返します。テスト用に `Ui::set_screen_for_tests(window, monitor)` で両方を設定できます。現時点では Windows のみで、他ではどちらも `None` です。
- 診断レポート: 新規クレート `ferritron-diag` と `diag` feature による `ferritron::diag` を追加しました（Athena-QX のレポートを汎用化）。`Report`（所見と OK / CHECK / FAIL マーク付きの行セクション）を JSON データ添付の PDF として出力でき（`to_pdf`、`write_pdf`。外部依存なし、標準 Helvetica のためラテン文字向け）、`system::collect()`（OS、CPU、SIMD、メモリ、ホストのファイル名とバージョン、読み込まれた形式。ユーザー名・コンピュータ名・フォルダパスは含めない）、`Graphics::current()`（`gpu-view` 有効時）、オーディオスレッドがブロックごとに relaxed アトミックで更新しエディタが `InstanceHandle::attach` / `shared` 経由で読む `RunStats`（リアルタイム予算に対する負荷、遅延ブロック、非有限出力）、プラグイン独自のオフライン検査向けの固定テスト信号・ブロックサイズヘルパーを持つ `SelfTest`、保存ファイルを表示する `reveal()` を提供します。Athena-LX で使用中。macOS・Linux・WebAssembly は型検査済みで、実行は Windows のみです。
- **破壊的変更（パラメータ格納、計画 PM-1..PM-6）:**
  - `ParamCell` は 8 バイト（値のみ）になりました。`ParamCell::set` は廃止され、`ParamCell::store` はどこにも通知せず書き込みます。セット経由で書き込んでください: `params.write(&params.gain, -6.0)`（範囲内に収めます）または `ParamSet::set_value(index, plain)`。どちらも変更をマークします。`Process::migrate_state` は引き続きセルへ直接書き込め、その後は全パラメータが変更済み扱いになります。
  - `smooth` を持つ float パラメータは `SmoothedFloatParam`（16 バイト: ホストの値とスムージング後の値）になりました。`value()` と `target()` は変わりませんが、スムージング対象フィールドの型名を明示しているコードは `FloatParam` からの変更が必要です。`FloatParam::value()` は 1 回の読み取りになりました。
  - 変更追跡: すべてのパラメータセットが `ParamChanges`（1 つのエポックと、オーディオスレッド用・ワーカー用の各パラメータ 1 ビット）を持ちます。`ParamEpoch`、`ParamSet::epoch`、`ParamSet::bind_epoch`、`ParamCell::version`、`InstanceHandle::params_revision` は廃止されました。`InstanceHandle::params_epoch()` と `Context::params_epoch()` は `u64` を返します（`Option` ではなくなりました）。手書きの `ParamSet` は `changes()` を実装し（`ParamChanges::new(n)` を保持）、`shown()` でスムージング後の値を公開します。
  - `ctx.changed(&p)` はテーブル参照 1 回とビット検査 1 回になり、`changed_indices()` は立っているビットだけを巡回し、セルのインデックスは検索ではなく `Params` 内のオフセットから求めます（`ParamSet::index_of_cell`）。`ramp`、`ramp_linear`、`is_smoothing`、`value_for` は任意の float パラメータ（`AnyFloatParam`）を受け取ります。
  - スムージングはスムージング対象のパラメータ分だけスロットを確保します。
  - `ParamInfo::text` は `ParamText`（`Display(..)` または `Custom { format, parse, param }`）になり、`ParamScale::Custom` は `param: ParamRef` を保持してプラグインの 2 つの関数を全パラメータで共有します。マクロがパラメータごとに 2 つのクロージャを生成しなくなりました。
- **破壊的変更（C ABI 3、計画 RT-4..RT-6、RT-8、RF-2、RF-3）:** `FERRITRON_ABI_VERSION` は 3 になり、v2 のシムとプラグインは混在できません。
  - 1 ブロックにつき `process` 呼び出しは 1 回です。`ferritron_process_data` がサイドチェーン、トランスポート、オフラインフラグ（`FERRITRON_PROCESS_OFFLINE`）、どの入力が無音か（`FERRITRON_PROCESS_SILENCE_KNOWN` と `silent_inputs`）を運び、`process` は `ferritron_process_result { status, out_count }`（`FERRITRON_RESULT_OK`、`FERRITRON_RESULT_SILENT`）を返します。`out_count` ポインタ、`ferritron.sidechain.v1`、`ferritron.transport.v1`、`ferritron.param-queues.v1`、`ferritron_sleep_api::silent` は廃止されました。`ferritron.render.v1` は `activate` 前の通知用に残ります。
  - パラメータ変更はパラメータごとのキュー（`queues`）のみで `process` に届き、`events` はノート・MIDI・ノート単位イベントを運びます。シムはパラメータ変更の結合やソートをしなくなり、コアもキューをイベントへ変換しなくなりました（`queued` プールと `events_with_queues` を削除）。1 ブロックで 256 パラメータを超える場合、超過分の最終値をシムが先に `set_param` で設定します。
  - シムはホストの無音フラグ（VST3 の `silenceFlags`、CLAP の `constant_mask`）を渡すか、入力コピー中に無音を判定する（`ferritron_copy_quiet`、コアと同じ -120 dBFS、遅い非正規化数比較を避けるビット判定）ため、コアはスリープ判定のために入力サンプルを読みません。シム向けヘルパー: `ferritron_group_queues`（C）、`abi::QueueBuilder`（Rust）。
  - すべてのシム（VST3、CLAP、VST2、AAX、LV2、AU、スタンドアロン、WebAssembly サンドボックス、プロセス分離、ホットリロード）、`ferritron.hpp`、C# バインディングを ABI 3 に移行しました。WebAssembly ホストはゲストの結果を隠し結果ポインタ（wasm32 C ABI）またはパック済み `i64` で受け取ります。
- `[process] automation = "ramp"`（計画 RT-8）: ブロックを分割せず、`ctx.param_ramps()` が変化する各パラメータについて制御周期ごとの開始値と終了値（`ParamRamp`）を返し、`value()` はブロック終了時の値を返します。
- `cargo ferritron sync` が、依存関係の既定 feature が有効だった場合に `dsp` を残すようにしました（以前は `default-features = false` を書いて落としていました）。
- `[build] shuffle_layout = true` が有効になりました（計画 PX-5）: シード付きビルド（`cargo ferritron bundle --shipping`）で、メモリ上のパラメータ配置順序（`Params` および各グループの `#[repr(C)]` フィールド）がシードに従い、新しいシードで再ビルドされます。インデックス、ID、保存状態は変わりません。それ以外のビルドでは記述順のままです。
- 3 つの `[build]` エラー（`not-list`、`unknown-value`、`empty-list`）に、エディタのカタログで英語と日本語の文言を追加しました。
- `extend::module::path()` が再び WebAssembly 向けにビルドできるようになりました（無条件に OS モジュールのパスを返していました）。
- **破壊的変更（ビルド設定、計画 BL-2）:** `ferritron` クレートの既定 feature は `dsp` のみになりました。プラグインは形式を明示する（`features = ["vst3", "clap", ...]`）か、プロジェクトファイルに新設の `[build]` セクション（`formats`、`targets`、`post_link`、`shuffle_layout`）を書いて `cargo ferritron sync <package>` で Cargo.toml に反映します。`cargo ferritron bundle` は `[build] targets` ごとに `[build] formats` をビルドし、ターゲットが対応しない形式は名前を表示してスキップします。新規プロジェクトには従来の既定形式が列挙されます。
- `cargo ferritron bundle --fast` は視聴確認用の `release-fast` プロファイル（LTO なし、16 コードユニット、インクリメンタル）をビルドします。`--shipping` は出荷用ビルドを行い、`shipping` feature、ソースパスのリマップ、シンボル除去、Control Flow Guard（Rust および形式シム: `/guard:cf /GS`）、`FERRITRON_BUILD_SEED`（または `--seed <hex>`）による新しいビルドシードを有効にし、形式と feature とともに `target/bundled/<name>.build.json` へ記録します。新規プロジェクトには `dev` / `release-fast` / `release` プロファイルが付き、ワークスペースにも同様に追加しました。
- 拡張ポイント（計画 PX-1、PX-2、PX-4、PX-6、PX-7、PX-10）: `Process::admit`（最初のインスタンス前に一度だけ問い合わせ）、`set_block_hook`（毎ブロックでプラグインの前後に呼ぶ関数）、`reserve_blob!`（リンク後にツールが埋めるバイナリ内の領域、`extend::find_blob`）、`module::path()` / `module::sections()`、`background::schedule`（Ferritron のポンプスレッドでランダム間隔実行する処理）、`halt()`（全インスタンスを無音にし、エディタを空白にし、新規インスタンスを作らず、ホストは動かし続ける）。サンプル: `examples/extend-points`。
- `i18n::system_language()`: Ferritron の設定や `FERRITRON_LANGUAGE` を無視して OS ユーザーの言語を返します（デモ版など OS に従う必要がある製品向け）。`FERRITRON_LANGUAGE` は他の開発者向け変数と同様、`shipping` ビルドでは読み込みません。
- アイドル時のホストが Ferritron を起こさないようになりました（計画 ID-1..ID-6）: 通知フォールバックとインスタンス監視は 1 本のポンプスレッドで動き、音声が動いているか処理が待っている間だけ 30 ms ごとに確認し、それ以外は起こされるまでスリープします（音声再開時にブロックが一度起こします）。並列ワーカーもタイムアウトなしでパークします。VST3 シムのタイマーは処理があるインスタンスだけをポーリングし、アイドル時はメモリ確保を一切行いません。
- オートメーションキューが VST3 インスタンスごとに約 315 KB 消費していた問題を解消しました（計画 MW-1）: シムと Ferritron のバッファをプロセス全体共有のプール（アクティブなインスタンスごとに 1 つ、最大 32）からブロックごとにロックフリーで取得します。`MemoryReport::shared` がプール使用量を報告します。
- 翻訳をビルド時に `.ftl` ファイルから読み込むようにしました（計画 LD-1）: プラグイン読み込み時に Fluent をパースしなくなりました（ユーザーの言語パックのみパースします）。
- 各パラメータイベントの検索と変換を最大 3 回からブロックあたり 1 回にしました（RT-1）。トランスポート変換もブロックあたり 1 回にしました（RT-7）。非正規化数ガードは、ホストがまだ flush-to-zero を設定していないときだけ MXCSR/FPCR を書き換えます（RT-9）。
- `ferritron-core` が実行時に `ferritron-manifest`（ひいては `toml` と `serde`）へ依存しなくなりました（MW-6）。
- GPU エディタは使用するバックエンドのみをビルドするようにしました: Windows は DX12、Apple は Metal、その他は Vulkan（OpenGL なし、Windows では Vulkan なし。MW-8）。
- セキュリティ（SC-1）: Web エディタがページのホストを厳密比較し（`ferritron.localhost.example.com` やユーザー情報付き URL を拒否）、他ページからの IPC を拒否し、全ページに Content-Security-Policy を付与します。（SC-3）開発用環境変数（`FERRITRON_WEB_DIALOG_ANSWER`、`FERRITRON_MCP_TOKEN`/`_PORT`、`FERRITRON_SETTINGS_DIR`、`FERRITRON_PRESETS_DIR`、`FERRITRON_WORKERS`、`FERRITRON_MIDI_OUT`、`FERRITRON_ISA`、`WGPU_BACKEND`、`FERRITRON_GPU_POLICY`、`FERRITRON_WASM_NO_CACHE` など）は `shipping` ビルドで読み込みません。（PX-9）shipping ビルドでは Ferritron のスレッドに短い中立的な名前を付けます。
- 滑らかな曲線描画（Immerith FE のスペクトラムから取り込み、Athena-QX で使用）: `Path::smooth_through`（全点を通る Catmull-Rom 曲線を 3 次ベジェで生成）、`Path::monotone_through`（Fritsch-Carlson: ステップ・ノッチ・ピークで点を行き過ぎない）、`Path::closed_to(baseline)`（曲線下の塗りつぶし領域）。`Ui::frame_dt`（前フレームからの経過秒数、初回は 0、最大 0.25。`FngAdapter` が `draw` の前に呼ぶ `Ui::begin_frame` で設定）と `gpu_view::Ballistics`（任意のリフレッシュレートで同じ速度の高速立ち上がり・低速立ち下がり、`Ballistics::ANALYZER`）。診断用の `renderer_info()` も追加しました。
- dsp: `Oversampler` が x32 に対応し、カスケード補間を高速化しました（ベンチマーク項目を追加）。
- FNG の新機能: `Scene::backdrop_blur(rect, radius, blur)` で角丸矩形の下に描画済みの内容をぼかせます（パネル背面のすりガラス表現）。wgpu と CPU の両バックエンドに対応します。
- サンプル精度オートメーション（"sample" モード）で、イベントがブロックの末尾ちょうどにあるときにノートが落ちたりブロックが失敗したりする不具合を修正しました。
- `ctx.changed()` / `changed_indices()` が、スムージング中のパラメータの値が動いている間も変更として報告するようになりました。
- スリープ中のインスタンスが、サイドチェーン入力に音が来たときに起きるようになりました。
- Ferritron がブロックを分割した際、`ctx.transport()` が各断片に合わせて進むようになり、新たに `ctx.block_offset()` を追加しました。
- プリセットの値（`load_values`、`presets::load`）が、次のブロック後ではなく直ちにホストから読み取り・保存されるようになりました。
- 状態の読み込み時、保存データに含まれないパラメータ（後から追加されたもの）が現在値を維持するのではなく既定値になるようにしました。
- LV2: プログラムチェンジとチャンネルプレッシャー（2 バイト MIDI）がプラグインへ届くようになりました。
- LV2: ホストの位置更新の間もトランスポート位置が進むようになりました。
- 読み込めない設定ファイルは、再書き込みの前に `<name>.json.damaged-<time>` として退避されるようになりました。
- VST3、VST2、AAX プラグインの `on_notify` ハンドラが、ホストのメインスレッドが一時的にビジーでも必ずメインスレッド上で実行されるようになりました。
- GPU 畳み込みで、GPU スレッドが一瞬ロックを保持したときにテールブロックが失われないようになりました。
- ホストがプラグインライブラリをアンロードして再読み込みした後も、GPU エディタが再び開けるようになりました。
- Web エディタがプラグイン自身のページ外への遷移や新しいウィンドウのオープンを拒否するようになりました。
- `migrate_state`、カスタムパラメータのテキスト・スケール関数、および on_notify / on_message ハンドラでのパニックがホストへ届かないようになりました。
- VST3 と CLAP で、1 ブロックにシムの容量を超えるイベントが来た場合、ノートを優先して保持し、超過したパラメータ変更はブロック後に順序どおり適用されるようになりました。
- 新規追加: C ABI のテーブル末尾に `reset` を追加し、CLAP ホストの reset() がプラグインをクリアするようになりました。C++ および C# ヘッダも更新しました。
- 状態の保存時、サイズ問い合わせとコピーの間に状態が大きくなった場合、ゼロを保存するのではなく再試行するようになりました。
- `ctx.midi_out` がキー、コントローラー番号、値を 0..=127 の範囲に収めるようになりました。
- プラグインのカスタムパラメータスケールでのパニックが、起床判定、エディタ、インスタンスハンドルの変換からホストへ届かないようになりました。
- 組み込みバイパスをオフにした後、再実行の前にプラグインをリセットするようにしました。バイパスをまたいで保持されたノートが止まり、古いディレイの中身も戻ってきません。
- Ferritron の通知スレッドと監視スレッドが自身の DLL を読み込み維持するようになりました。これによりスリープ中にホストがプラグインをアンロードしてもクラッシュしません。
- All Notes Off と All Sound Off（CC 123、120）が無音判定用の保持ノートを解放するようになり、インストゥルメントが再びスリープできるようになりました。
- CLAP: ノートオフ到達時にプラグインが各ボイスの終了（`CLAP_EVENT_NOTE_END`）を報告するようになり、ホストがボイス単位のモジュレーションを解放できます。`Process::REPORTS_VOICE_END` と `ctx.voice_ended` により、リリーステール終了時にプラグイン自身から報告することもできます。NOTE_CHOKE はノートオフとして届きます。同一キー上で重なったノートを誤って奪わなくなりました。
- `VoiceMods` が解放済みボイスのオフセットを `end()` まで保持し、テーブルが満杯のときは解放済みボイスを再利用します。ノート ID のみ指定された場合はそのノート ID のボイスにだけ届きます。
- プラグインが `midi_out` と `set_param` で送る MIDI およびパラメータイベントが、分割断片内ではなくホストのブロック内オフセットに配置されるようになりました。
- 2 つのスレッドから同時に書き込まれたデータストリームは、バッファを壊す代わりに 2 つ目の書き込みを落とすようにしました。
- MCP: インスタンスの削除時にハブが処理中のリクエスト完了を待つようになり、解放済みメモリを読む問題を防ぎました。キャプチャはサンプルレート変更に追従し、古い WAV ファイルは削除されます。
- MCP: ハブとプラグインはトークンそのものを送る代わりに HMAC チャレンジ＆レスポンスで保持を証明するようになり、ポートで待ち受けるプログラムに奪われなくなりました。Unix ではトークンファイルを所有者のみ読み取り可能にしました。
- プロセス分離で、ホストのオフラインレンダリング中はブロックあたり最大 30 秒、有効化後の最初のブロックは 5 秒待つようにしました。またパイプラインモードでブロック長がレイテンシを超えてもメモリ確保しなくなりました（ホストのオフラインフラグが分離クライアントへ届くようになりました）。
- WebAssembly 分離: ゲストを一度に 1 スレッドからのみ呼び出し、パラメータ読み取りはホスト側のコピーから行い、編集は次のブロックでゲストへ届くようにしました。
- WebAssembly 分離: ゲストのスクラッチ領域より大きい状態はゼロとして保存せず、シムが空の状態を保存して stderr へメッセージを出します。
- VST3: メインスレッドのポーリング中にホストが破棄したインスタンスをスキップし、Windows では setActive 内で見つかったレイテンシ変更を setActive 内からではなく次のポーリングで報告するようにしました。
- Web エディタで、ファイルダイアログが開いている間は画面更新を一時停止するようにしました。
- パラメータ ID の検査対象に、プログラムパラメータと VST3 MIDI コントローラー範囲も追加しました。
- [vst3] controller_id、LV2 プリセット、スタンドアロンアプリ、Linux 版 VST3 の制限を文書化しました。
- wasm-sandbox: Windows で WebAssembly ゲストが再びビルドできるようになりました。ゲストのビルド失敗時に空のモジュールを埋め込むのではなく、ビルドを失敗させるようにしました。
- WebAssembly プラグイン: ホストが完全なプラグインテーブル（reset）を渡すようになり、VST3 シムが受け入れるようになりました。
- MCP: 200 ms の読み取りタイムアウトをまたいで分割されたリクエスト行が途中で切れないようにしました。
- プロセス分離: 子プロセスがホストのオフラインレンダリングを知れるようになり、そこでも ctx.quality() が Best になります。
- WebAssembly 分離: ホストのオートメーションやゲストからのパラメータ変更がホスト側コピーにも反映され、コントローラーと保存状態の同期が保たれるようになりました。
- WebAssembly 分離: ゲストの出力イベント（`ctx.set_param`、`ctx.midi_out`、ボイス終了）がホストへ届き、ホスト側パラメータコピーもゲスト自身の編集に追従するようになりました。
- プロセス分離: プラグインの出力イベント（`ctx.set_param`、`ctx.midi_out`、ボイス終了）が子プロセスからホストへ返るようになりました。
- VST2: プラグインの MIDI 出力（`audioMasterProcessEvents`）とプラグイン自身のパラメータ編集（`audioMasterAutomate`）がホストへ届くようになりました。DAW では未テストです。
- LV2: ctx.midi_out を運ぶ MIDI 出力ポート（midi_out）をプラグインに追加しました。
- LV2: プラグイン内で選んだプリセットがプロジェクトの保存と再読み込みをまたいで維持されるようになりました。ホストのポート値が復元状態を上書きしなくなりました。
- LV2: 記録したポート値を deactivate と activate の間で保持し、変更のない値を再送するホストがプラグインの状態を上書きしないようにしました。
- スタンドアロン: Windows と Linux で、`ctx.midi_out` を `standalone/midi-out.txt`（または環境変数 `FERRITRON_MIDI_OUT`）に書かれた MIDI 出力へ送信するようにしました。見つかったポート名は `standalone/midi-out-ports.txt` に一覧出力されます。
- AU: `kAudioUnitProperty_MIDIOutputCallback` による MIDI 出力と、プラグイン自身の編集に対するパラメータ変更通知を追加しました。型検査のみで、Mac では未実行です。
- AAX: プラグイン自身のパラメータ編集がホストタイマーから Pro Tools へ届くようにしました。AAX SDK 2.10 に対してコンパイルとリンクのみ確認済みで、Pro Tools では未実行です。
- VST3 `[vst3] controller_id`: コントローラー自身のインスタンスを instances() と MCP から隠し、ホストが同一プロセス内で接続した際にエディタがプロセッサのインスタンスへ接続するようにしました。
- Windows の GPU エディタが GPU デバイスロストから回復できるようになりました。ロストや未捕捉の wgpu エラー後に共有デバイスを作り直し、その上でエディタを再度開きます（実際のデバイスロストでは未テスト）。
- エディタのウィンドウコード内のパニックがホストのウィンドウプロシージャへ巻き戻るのを防ぎ、そのビューの描画だけを停止するようにしました。
- GPU エディタへの入力メッセージ内では描画を行わず、次のチェック時（1 フレーム以内）に描画するようにしました。
- テキスト入力を受け付ける GPU エディタに日本語などの IME 文字が届き、変換ウィンドウがエディタのキャレット位置に表示されるようになりました（`Ui::set_text_input`。実際の IME では未テスト）。
- マウスボタンを押したままマウスキャプチャを失った際、エディタ上でボタンを解放してポインタロックを解除するようにしました。
- GPU エディタがウィンドウのあるディスプレイのリフレッシュレートを読み取るようになり、サーフェスはデバイスの最大テクスチャサイズまでに制限されます。
- GPU コンボルバーで GPU が遅れた際、テールを永久にオフにするのではなく入力ストリームを再開するようにしました（`Convolver::restarts()` が再開回数を数えます）。実際のストールでは未テストです。
- GPU の 1 ラウンドが 2 秒以内に終わらないかデバイス呼び出しがパニックした場合、コンボルバーをロスト扱いにして入力を素通しします（`Convolver::device_lost()`）。実際のデバイスロストでは未テストです。
- `Convolver::process` と `Graph::process` が `max_block` より長いブロックを分割して処理するようになり、未処理のフレームが残らなくなりました。
- GPU スレッドが 1 ミリ秒ごとに起きるのではなく処理が来るまでスリープするようになり、パニックで終了したスレッドは次のコンボルバーやバンクによって置き換えられます。
- `choose_keyed` が設定キーごとに配置を再利用し、固定配置を受け付けるようになりました。GPU ノードはまだ使用していません。
- Vulkan でデバイスロストを記録し、フェンス待機を最大 2 秒に制限しました。ロスト時、ミキサーと永続モーダルバンクは無音を出力します。実際のデバイスロストでは未テストです。
- FNG のマスクアトラスが満杯になった際、フレームを最初からやり直すのではなく最も長く使われていないシェルフを追い出すようにしました。1 フレームの予算を超えたマスクはそのフレーム限りで保持します。アトラス容量が枯渇するデバイスでの GPU 挙動は未テストです（実際のデバイスロストも未テスト）。
- FNG の CPU レンダラーがフレーム間でバッファを保持し、呼び出し側所有の `Rgba8` または `Bgra8Premultiplied` 出力向け `render_into` を追加し、1 辺 16384 ピクセルを超える画像は切り詰めず拒否するようにしました。
- FNG の不透明度グループが描画した部分だけを合成するようになり、ぼかし影は平坦な内部を一度だけ計算して形状ごとにカバレッジをキャッシュします。
- FNG のグリフマスク（通常と輪郭付き）が 32 MB の予算を共有して古い順に追い出され、輪郭付きグリフもキャッシュされるようになりました。
- FNG のレイヤーが配置時の変換の拡大率で描画されるようになり（1 辺最大 4096 ピクセル）、拡大したレイヤーが両バックエンドでくっきり描画されます。
- `Scene::push_clip_rect` に、矩形クリップが整数デバイスピクセルに丸められることを文書化しました。
- GPU デバイスがウィンドウに表示できない場合、または 3 回試行してもデバイスロストが続く場合、FNG エディタ（`FngAdapter`）はウィンドウ内で CPU 描画を行います（Windows のみ）。ビューは 5 秒ごとに GPU を再試行します。`FERRITRON_GPU_VIEW=cpu` を設定すると直ちに CPU モードになります。GPU が必須のエディタは引き続き GPU なしでは開きません。デバイスロスト時の GPU 経路は実際のデバイスロストではまだ検証していません。
- GPU ロスト後、GPU コンボルバーが新しいデバイス上で再構築されるようになりました（手動シミュレーション。実際のデバイスロストでは未テスト）。`Convolver::rebuilds()` と `device_generation()` で確認できます。入力ストリームは現在位置から再開します。
- 共有 Vulkan デバイスがロスト後に置き換えられるようになりました（失敗が続く間は 5 秒に 1 回まで）。`PersistentModalBank::revive` と `TensorMixer::revive` がバンクやミキサーを再構築します。実際のデバイスロストでは未テストです。
- `Graph::placement` がノードの実行場所を返し、`Graph::set_placement` で固定できます（ノードを再構築しグラフを再準備します）。GPU ノードは設定ごとの配置を記憶します。
- デバイスを失った GPU ノード（`IirNode`、`KernelNode`、`MatrixMixerNode`）が次の制御周期から CPU 候補を実行するようになりました。候補は空の状態から始まるため、フィルタやディレイの内容は引き継がれません。`Graph::take_latency_changed()` がレイテンシ変化を報告します。手動設定したロストフラグでテスト済みですが、実際のデバイスロストは未テストです。
- `Graph::prepare` が各ノードの `revive` を呼ぶようになり、ロストした永続カーネルや Tensor コアミキサーが再構築され（`PersistentModalBank::revive`、`TensorMixer::revive`）、成功するとノードが GPU に戻ります。`ConvolverNode` には CPU 候補がなく、自身の GPU スレッド上で再構築します。前 2 つには 5 秒ごとの再試行はありません。実際のデバイスロストでは未テストです。
- GPU ロスト後、次の利用時に共有デバイスが開き直され、以降の呼び出しはすべて同じデバイスを受け取ります。置き換えられた旧デバイスはプロセス終了まで保持されます。wgpu 側からデバイスを引き渡した後は、ロスト後に Vulkan 側が独自デバイスを開くことはなく、引き渡し前のみ従来どおり開きます。実際のデバイスロストでは未テストです。
- `max_block` より長いブロックで呼ばれた畳み込みでもブロック全体を処理するようになりました。最初のそのような呼び出しでは GPU スレッドから警告を出し、GPU がリアルタイムで間に合わないテールブロックは `missed_blocks()` で数えます。これを避けるにはホストのブロック以上の `max_block` でコンボルバーを構築してください。（リアルタイム速度での計測: `max_block` 256 に対する 1024 サンプル呼び出しは 6.4 秒中 300 回中 5 回欠落、`max_block` 1024 では 2 秒間で欠落 0。）
- FNG が各パスとグリフマスクのキーから整数ピクセル位置とターゲットサイズを外したため、1 つのマスクが任意の整数ピクセル位置で使われ、リサイズ後も再利用されます。オフセットは 1/4 ピクセルに丸められ（最大 1/8 ピクセルのずれ）、幅 4000 ピクセル超の図形は従来のキーを保ちます。
- FNG がレイヤーテクスチャをデバイスの最大テクスチャ辺長以内に収めるため、レイヤーを小さく描いて合成時に引き伸ばすようにしました（拒否されずぼける形になります）。グループテクスチャは親のサイズに合わせられ、個別には制限されません。
- FNG の画像に格納時にミップチェーンを生成し、両バックエンドが同じ詳細度でサンプリングするようにしたため、大きな画像を小さく描いてもちらつかなくなりました（nearest サンプリングは引き続き元サイズを使います）。
- FNG のストローカーがレンダラー内にバッファを保持するようになり、CPU バックエンドで破線や丸端の線を描くたびにメモリ確保しなくなりました。
- FNG の CPU 不透明度グループが描画部分だけを保持し、2 枚後に未使用バッファを返すようになりました。入れ子グループを持つ 2560×1440 のテスト画像でピークワーキングセットが約 140 MB から約 76 MB に下がりました（Windows で計測）。
- GPU レイヤー拡大テストで、アルファが 2/255 以下のピクセルを色差カウントから除外しました。そこではストレートカラーがノイズになるためです（両バックエンドのカバレッジ丸めはそれらのピクセルで依然異なり、根本修正はしていません）。
- AAX: 出力 MIDI ノードによる MIDI 出力を追加しました。AAX SDK 2.10 に対してコンパイルとリンク済みですが、Pro Tools では未実行です。
- `cargo ferritron bundle --features` が、Ferritron ワークスペース外のプラグインでも既定オフの形式（VST 2、AAX）をパッケージするようにしました。以前はビルドされてもパッケージされていませんでした（`docs/external-fixes.md` X1）。
- FNG の新機能: `Picture`（`Scene::draw_picture` で何度でも配置できる描画記録）と `Scene::draw_scene`、`Scene::inner_shadow`、`Scene::text_line`（ベースラインと揃えで配置する 1 行テキスト）、`Layout::baseline`、`Fonts::fit`（指定幅に収まるよう省略記号で切る）、`TextStyle::letter_spacing` / `with_letter_spacing`（手書きの `TextStyle` には新フィールドが必要）。`FngEditor::render_gpu`、`draw_without_gpu`、`draw_over` により、2 つの FNG シーンの間にエディタ独自の wgpu 描画を挟めます。PanStudio からの取り込み（`docs/external-fixes.md` X4）。
- FNG: マスクアトラスより幅の広いマスク（大きなウィンドウ全体の影など）が後続のマスクをアトラステクスチャ外へ押し出し、毎フレーム wgpu の検証エラーが出ていた不具合を修正しました（`docs/external-fixes.md` X3）。
- 新規追加: プロジェクトファイルの `[bundle]`（`install`、`shortcuts`、`shortcut_prefix`）と `bundle --shortcuts` / `--no-shortcuts` / `--no-install`。バンドルごとに自動インストールでき、バンドルの隣に各形式のインストールフォルダへのショートカットを作ります（`_VST3 Plugins.lnk` など。Windows 以外はシンボリックリンク）。VST 2 にもインストールフォルダを追加しました（`{VSTPLUGINS}`: レジストリの `VSTPluginsPath`、なければ `%COMMONPROGRAMFILES%\VST2`）。`--install` はインストールフォルダを持たない形式（スタンドアロンアプリ）で失敗せずスキップします（`docs/external-fixes.md` X2）。

## 2.0.0 — 2026-11-10

**Ferritron 1.4.x 以前は非推奨です。** 新しいプラグインと修正は 2.0.0 を対象とします。計画と項目ごとの結果は
`release/plans/`（未エクスポート）にあります。実行済みと記したものは
すべて Windows（i7-10700KF、Windows 10）で実行しました。

### 1.4.x からの移行

詳細と変換表は `docs/migration-2.0.md` を参照してください。

1. **オートメーションは制御周期ごとに適用されます**（32 サンプル、`[process] automation = "control"`）。
   `"sample"` で 1.x のタイミングに戻せます。`"events"` では変更イベントをプラグインへ渡します
   （`ctx.param_events()`）。float パラメータは `smooth = "20ms"` で滑らかに変化させられます。
2. **`Context` のフィールドはメソッドになりました**: `ctx.params()`、`ctx.io()`、`ctx.notes()`、`ctx.midi()`、
   `ctx.sample_rate()`、`ctx.quality()`、`ctx.transport()`。`Context` は `#[non_exhaustive]` です。
3. **C ABI v2**: `process` は `ferritron_process_data*` を受け取ります（C++ および C# バインディングも移行）。
4. **組み込みバイパス**は 10 ms でクロスフェードし、ドライ信号をプラグインのレイテンシ分遅延させます。
   完全にバイパスされている間は `process` を呼びません。
5. **GPU エディタ**: `gpu_view::Input` は `#[non_exhaustive]` になり、ポインタイベントが `modifiers` を持ち、
   `Wheel` に `delta_x` が追加されました。
6. `FloatParam::value()` はスムージング後の値、`target()` はホストの目標値です。
7. **`.frtx` プロジェクトファイルは読み込まれなくなりました。** `cargo ferritron migrate-frtx <package>` で
   `.ferritroject` へリネームできます。
8. **Windows VST3: 明示的な GUID が記述どおりに表示されます。** `[vst3] class_id`、`controller_id`、
   `compatibility.id` は Windows 上で COM 順に格納されるようになり、ホストに記述どおり表示されます
   （以前は最初の 3 フィールドのバイト順が入れ替わって見えていました）。明示的な `class_id` で公開済みの
   プラグインは、ホストに表示されていた旧 ID を `compatibility.replaces` に記載してください
   （`examples/multiband-test` がその例です）。`plugin.id` から導出される ID は変わりません。

9. 手書きで構築し得る公開構造体の**新しいフィールド**: `TrackInfo`（`kind`、`location`、`channels`）、
   `voice::Expression`（`tuning`、`volume`、`pan`、`vibrato`、`expression`。既定値が中立の volume 1、pan 0.5 に
   なりました）、`ParamOptions`（`poly`）。C 側では `ferritron_track_info` に 3 フィールド追加され、
   `ferritron_event` に `voice` メンバーが追加されました（イベントのサイズは不変）。構築箇所に
   `..Default::default()` を追加してください。
10. **ボイス終了**: ノートオフが届くと Ferritron が各 CLAP ボイスの終了（`NOTE_END`）を報告します。
    リリーステールを持つプラグインは `Process::REPORTS_VOICE_END` を設定し、`ctx.voice_ended` で終了を
    自分で報告します。`VoiceMods` は `end(id)` が呼ばれるまで解放済みボイスのモジュレーションを保持します。
11. **`ctx.midi_out` と `ctx.set_param` のイベント**は、Ferritron が分割した断片内ではなくホストのブロック内
    オフセットに配置されます。

パラメータキー、パラメータ ID、`plugin.id` から導出されたクラス ID、保存状態の互換性は保たれます。
1.4.0 で保存した 13 サンプルの状態を `tests/fixtures/1.4.0/` に保持し、テストで読み込んで検証しています
（`ferritron::testing::check_fixture`）。

### 追加

- **パラメータフロー**: `[process]`（`automation`、`control_block`）、`smooth`（linear、log、exp）、
  `ctx.ramp`、`ctx.changed` / `any_changed` / `changed_indices`、`ctx.set_param` と `ctx.midi_out`
  （出力イベント。VST3 はテストホストで実行、CLAP はビルドのみで未実行）、繰り返しパラメータとグループ
  （`[params.<group>] repeat = N`、`ctx.params().band[i].freq`）、表示書式（`display`、`format`、`digits`）、
  ファクトリープリセット（`[presets.<name>]`、`ferritron::presets`）、コアでのポリフォニックモジュレーション
  （`VoiceMods`、`ctx.value_for`）、`Process::STATE_VERSION` と `migrate_state`。
- **スレッドとメモリ**: `Process::scratch` と `ctx.scratch`（メモリ確保なしで貸与）、ワーカー
  （`#[ferritron::plugin(worker = ...)]`）、`[streams]` と解析タップ（`examples/analyzer`）、
  `InstanceHandle::attach` / `shared` / `is_editor_open`、`util::Swap`、`util::CachePadded`。
- **プロジェクト横断の設定**: `ferritron::settings::<P>()` / `settings_for(id)` — プラグイン ID ごとに 1 つの
  JSON ファイルで、複数プロセス間で安全、変更コールバック付き。Web エディタの `ferritron.settings` も
  プラグイン内で同じファイルを使います。
- **`ferritron-dsp`**（`ferritron::dsp`、feature `dsp`、既定で有効）: 実行時 ISA 選択付き SIMD、バイクアッド
  （4 並列・8 並列）、ディレイライン、スムージング、スライディング最小 / 最大、FFT、分割畳み込み、
  オーバーサンプリング、ディザなど。ここでは AVX2 と SSE2 を実行済みで、AVX-512 と NEON は未実行です。
- **Ferritron Native Graphics**（`crates/ferritron-native-graphics`）および `FngEditor` / `FngAdapter`
  （`ferritron-gpu-view` の feature `fng`）: Windows の実際の VST3 ウィンドウで描画を確認済み。macOS、iOS、
  Linux、Android、Web は型検査または未ビルドで未実行です。
- **エディタ**: GPU エディタのフレームペーシング（アイドル時は再描画なし、DWM リフレッシュ）、ポインタロック、
  テーマ変更、`request_resize` と `scale_factor`（VST3）、Web エディタのテーマ・設定・独自コンテキスト
  メニュー・ファイルダイアログ（Windows）。VST2 アダプタもエディタに対応しました（テストホストで確認、
  DAW では未確認）。
- **VST3**: `[vst3] controller_id`、`compatibility`（1.3.0 の組み込みパラメータ ID 向け `IRemapParamID`）、
  `moduleinfo.json`。
- **メインスレッドへの通知**: オーディオスレッドを含む任意のスレッドから `InstanceHandle::notify(code)` /
  `ctx.notify(code)` を呼べ（ロックフリー、メモリ確保なし、最大 64 コード待機、すでに待機中のコードは重複
  登録せず、あふれをカウント）、メインスレッド上で `on_notify(|code, handle| ..)` が実行されます。
  配送はシムのメインスレッドポーリング（VST3・VST2・AAX は 30 ms ごと、CLAP は `request_callback`）、
  メインスレッドのない形式（LV2・スタンドアロン・AU・WAM）では Ferritron のスレッドが行い、分離環境では
  プラグイン側のプロセス内で配送されます。
- **各形式でのプリセット**: `[presets]` を持つプラグインには非表示の組み込み「Program」パラメータが付き、
  VST3 のプログラムリスト（`IUnitInfo`、`kIsProgramChange`）、CLAP の `preset-load` とプリセット検出、
  VST2 プログラムになります。選択するとメインスレッドで読み込まれます。ユーザープリセット:
  `presets::save_user` / `user_list` / `load_user` / `delete_user`（Ferritron のデータフォルダにパラメータ
  キー別の JSON で保存）、`presets::current`。
- **ホストからのノート単位モジュレーション**: float パラメータの `poly = true` により CLAP でノート単位の
  モジュレーションが可能になります（`PARAM_MOD`、ノート ID / キー / チャンネル単位、および全ノート）。
  `Process::VOICES` を設定したインストゥルメントでは CLAP の `voice-info` が報告され、CLAP ノート
  エクスプレッションと VST3 Note Expression（volume、pan、tuning、vibrato、expression、brightness）に
  対応します。プラグインは `ctx.voice_events()` を読み、`VoiceMods::feed_note` / `feed_voice` でボイスごとの
  オフセットと `Expression` に変換します。
- **インスタンスとエディタの監視**: プロセス全体で 1 本の Ferritron スレッド上での
  `instances_watch(|event| ..)`（追加、削除、変更、パラメータ変化、エディタの開閉・フォーカス）、
  `RedrawHandle::wake_on`、開いた順の `editors::<P>()`、`SingletonView`（1 つのエディタが共通処理を担って
  引き継ぐ）、`InstanceHandle::params_revision`。
- **ミキサー情報の拡充**: `TrackInfo::kind`（track、return、bus、master。CLAP）、`location`（フェーダー前後、
  パンナー。VST3）、`channels`（CLAP）。ミュート・ソロ・フェーダー値を伝える形式はありません
  （`docs/host-mixer-info.md`）。
- **テストと計測**: `tools/bench-fx`（`--json`、`--compare`、`--golden`）、`AllocGuard`（feature `alloc-check`）、
  `Harness` の新メソッド（`assert_no_alloc`、`measure_latency`、インデックス・ID によるパラメータアクセス、
  `flags`、`host_latency`、`load_values`、`set_automation_mode`、`process_events`、`param_event`、
  `memory_report`）、`testing::check_latency`、`check_fixture`、`time_blocks`。`cargo ferritron check`
  （報告レイテンシと実測レイテンシの比較）、`bundle --size`、`bundle --pgo`（手順は実装済みだが `llvm-tools` が
  手元になく未実行）。`ferritron-testhost --bench N` で VST3 / VST2 シム経由（S9）および
  `FERRITRON_ISOLATION=process` によるプロセス分離経由（S7）のブロック時間を計測できます。

### 変更

- 高密度オートメーション: ポイントごとではなく制御周期ごとに 1 回 `process` を実行し、各周期内の各パラメータの
  最後の値だけを検索・変換するようにしました（8 パラメータを毎サンプル自動化、512 サンプルブロックで
  呼び出し回数 512 → 16 回、処理時間 142.3 → 67.2 µs）。
- オートメーションなし時のブロックあたりコストは 1.4.0 と同等です（512 サンプルで 0.25 µs 対 0.29 µs）。
- プロセス分離の共有メモリを実際のチャンネル数とブロック長に合わせてマップするようにしました（ステレオ
  512 サンプルのインスタンスあたり約 41 KB。以前は 2.1 MB）。
- すべてのアダプタでイベントのソート方法を統一しました（安定、O(n log n)、メモリ確保なし。以前は LV2、AU、
  AAX、VST2 アダプタがメモリ確保または O(n²) ソートをしており、LV2 アダプタは毎ブロック確保もしていました）。
- インスタンスあたりのフレームワーク使用メモリは約 1.6 KB です（1.4.0 は約 1 KB）。バイパスのクロスフェード用
  入力コピーはプロセス共有の 4 バッファのプールから取得し、同時に 4 つを超えるインスタンスがクロスフェードする
  場合は残りがフェードなしで切り替わります。

### 検証中に修正した点

- ワーカースレッドがプラグインライブラリより長く生き残る可能性があったため、最後のワーカー終了時に join する
  ようにしました。
- CLAP: `clap_host_latency::changed` を `activate` 内部でのみ呼ぶようにし、スピーカー配置を持たないチャンネル数の
  ポートに `surround` 型を付けないようにしました。
- C# バインディング: 1.3.1 でプラグイン情報構造体が拡張されていなかった問題（CLAP が末尾を越えて読んでいた）を
  修正し、Visual Studio インストーラーが `PATH` にない場合でも NativeAOT が `vswhere.exe` 経由でリンカーを
  見つけるようにしました。
- WebAssembly 分離（Level 2）が C ABI v1 のまま残っており読み込めなかったため、v2 に対応させました。
- プロジェクトファイルの `[companion]`（`examples/csharp-gain`）がプロジェクトファイル検査で拒否されていた
  問題を修正しました。

### 今後のバージョンへ見送った項目

ホストのコンテキストメニュー、フルスクリーン、VST3 以外の形式でのリサイズ、AudioSuite、64 ビット浮動小数点
音声経路、Web エディタのプリセットメニュー（`ferritron.presets`）とフォーカス報告、LV2 プリセット、VST3
カスタムノートエクスプレッションとしての `poly` パラメータ、トラックのミュート / ソロ / フェーダー（提供する
形式がないため）。理由は結果表に記載しています。

## 1.4.0 — 2026-11-09

**Ferritron 1.3.0 以前は非推奨です。** 修正は提供されず、古いバージョンでビルドされたプラグインに対しては
`cargo ferritron bundle` が警告を出します。新規開発は 1.4.0 以降で行ってください。

このリリースは 1.3.1 として計画されていました（`release/plans/ferritron-1.3.1-plan.md`）が、予約パラメータ ID と
組み込みバイパスの変更のためマイナーバージョンとしました。計画のうち未完了の項目はこのセクションの末尾に
記載し、1.4.x へ移します。

### 1.3.0 以前からの移行

1. `ferritron` のバージョンを `version = "1.4.0"` に設定し、一致する `cargo-ferritron` をインストールして
   ください（`cargo install --path crates/ferritron-cli`）。プラグインとツールのバージョンを揃える必要があります。
2. **予約パラメータ ID が移動しました**: `0x40000000` 以降になります（Bypass `0x40000000`、Quality +1、
   AI Access +2、インスタンスおよびエディタサイズ状態 +3..+6）。保存状態は引き続き動作します（キー名で保存
   されるため）。**1.3.0 で記録された組み込みの Bypass / Quality / AI Access のホストオートメーションおよび
   MIDI マッピングは接続されなくなります。** プラグイン独自のパラメータ ID は変わりません。固定値が必要な場合は
   `id = <n>` で固定してください。
3. 公開構造体の `PluginInfo` と `Setup` に新しいフィールドが追加され、`Context` にも新しいフィールドが追加
   されました。これらを手書きで構築しているコードでは `..` または新フィールドの追加が必要です。
   `#[ferritron::plugin]` を使うプラグインには影響ありません。
4. その他の機能はすべてプロジェクトファイルの新しいキーの後ろに追加されているため、それらを使わないプラグインの
   パラメータ ID、クラス ID、バス構成、LV2 ポートは変わりません。
5. 組み込みバイパスはまだ計画どおりのディレイライン / クロスフェード版になっておらず、1.3.0 と同じ挙動です
   （P8 は未完了）。

### 追加（Windows の単体テストで確認済み。各形式は記載のとおり）

- **P1 明示的パラメータ ID** — `id = <n>`（0〜0x3FFFFFFF）。省略時は 1.3.0 のハッシュを維持します。重複や
  Ferritron 自身の ID との衝突はコンパイルエラーになります。**予約 ID は `0x40000000` からの固定値へ移動**
  しました（Bypass `0x40000000`、Quality +1、AI Access +2、インスタンスおよびエディタサイズ状態 +3..+6）。
  *既存プロジェクトへの影響:* 1.3.0 で書き込まれた組み込みの Bypass / Quality / AI Access のホストオートメーションや
  MIDI マッピングは接続されなくなります（値は保存状態からキーで復元されます）。VST3 の `IRemapParamID` による
  再マッピングはまだありません。
- **P3 カスタムテキスト** — `text = "custom"` と `Process::format_param_text` / `parse_param_text`
  （`ParsedText::{Value, Reject, Default}`）。すべてのホスト経路で使用されます。**P4 スケール** —
  `scale = "log" | { skew_center = v } | "custom"`（`Process::param_normalize` / `param_denormalize`）。保存値は
  生値のままです。範囲は有限のまま `-INF` などをカスタムテキストで表示します。（計画との違い: 別トレイトではなく
  `Process` のメソッドにしました。）
- **P5** `[vst3] class_id`（GUID）。`controller_id` / `compatibility` は未実装。
- **P6** `[plugin] categories`、`[vst3] subcategories`、`[clap] features`。
- **P7** `initial`（新規インスタンス時の初期値。ホストの既定値は `default` のまま）。
- **P9** `ctx.request_latency(n)`。VST3 は `restartComponent(kLatencyChanged)`、CLAP は `request_restart` +
  `latency.changed`。`Setup::latency`。
- **P10** `InstanceHandle::load_values` / `load_values_by_key`: ブロック先頭でオートメーションなしにまとめて適用
  します。VST3 は `kParamValuesChanged` + `setDirty`、CLAP は `rescan(VALUES)`。
- **B4** VST3 と CLAP からの `ctx.transport`（テンポ、拍子、再生状態、拍、小節開始、サンプル位置、ループ）。
  `[isolation]` 越しの転送はまだです。
- **B1 サイドチェーン** — `[audio] sidechain = { channels = "main" | n }`、`ctx.sidechain()`（モノラルは L = R で
  読まれ、未接続時は `None`）。VST3 は `kAux` バス（ホストが有効化するまで非アクティブ）、CLAP は第 2 入力ポート。
- **B2 チャンネル数** — `[audio] channels = { min, max }`（最大 32）と `layouts`（名前で範囲を制限）、
  `Setup::layout`（チャンネルごとの `Speaker`。VST3 はアレンジメント、CLAP はチャンネル数に応じた既定レイアウト）。
  `AudioIo` と ABI は 32 チャンネルを運びます。`unsupported = "passthrough"` はパースされますが、シムはまだ範囲外の
  レイアウトを拒否します。CLAP はまだ `surround` 拡張を使っていないため、スピーカー配置はチャンネル数から決まります。
- **B3 MIDI 入力** — エフェクト用の `[plugin] midi_input = true`、`ctx.midi`（`MidiKind`: ノート、CC、ピッチベンド、
  チャンネル / ポリプレッシャー、プログラムチェンジ。`ctx.notes` は継続）。VST3 は非表示パラメータ（ID は
  `0x40001000` から 16 チャンネル × 131）を持つ `IMidiMapping` と従来の CC / ポリプレッシャーイベント、CLAP は
  すべての `CLAP_EVENT_MIDI` メッセージとプレッシャーエクスプレッションに対応します。非表示パラメータが付くのは
  `midi_input` を持つエフェクトのみです。
- **プロセス分離** — サイドチェーン、MIDI、スピーカー配置、トランスポート、メインスレッド要求（レイテンシ）が
  共有メモリ（32 チャンネル、インスタンスあたり約 2 MB）経由で `[isolation] mode = "process"` を越えるように
  なりました。テストホストで、分離されたプラグインが同一プロセス実行と同じ出力を返すことを確認済みです。
- **LV2** — `lv2_port_plan`（Turtle ファイルとアダプタで共通の一覧）: 1.3.0 以降の新規オーディオ機能を使う
  プラグイン向けに、チャンネルごとのポート、サイドチェーン入力、MIDI アトムポート、トランスポートポート
  （`time:Position`）を生成します。いずれも使わないプラグインは 1.3.0 とまったく同じポートを維持します。
  `examples/multiband-test` の小型 LV2 ホストで確認済みです。
- **VST 2**（`ferritron-vst2`、feature `vst2`、既定オフ、Windows でテスト済み）— `VST2_SDK_DIR` を使用。
  **取得や同梱は一切行いません**（Steinberg がライセンス提供を終了しているため）。パラメータ、テキスト、
  チャンク、MIDI、トランスポート、サイドチェーン（メイン入力の後ろの入力）、最大 32 チャンネル
  （`effSetSpeakerArrangement`）、`effSetBypass`、レイテンシ変更（`audioMasterNeedIdle` -> idle -> `ioChanged`）、
  `[vst2] unique_id` に対応します。**エディタはまだありません。** `examples/multiband-test` の小型 VST 2 ホスト
  （`--features vst2-test`、お手持ちの SDK が必要）で確認済みですが、DAW では未試行です。
- **AAX**（本リリースで実物の AAX SDK を使ってコンパイルとリンクを確認済み。シムは変更なしでビルドでき、ACF
  エントリポイントをエクスポート）— 全 MIDI メッセージ、トランスポート（テンポ、拍子、再生状態、ティック、
  サンプル、ループ）、チャンネル範囲内のステム形式ごとの登録（既定の 1..2 範囲は従来どおりステレオのみ登録）、
  ホストタイマーからのレイテンシおよび一括値変更に対応します。**Pro Tools では未実行**（バリデータや Pro Tools が
  手元になく、そもそも PACE 署名が必要なため）。**サイドチェーン**: AAX にはモノラルサイドチェーン入力が 1 つあり、
  L = R として読み取られます。`StaticDescribe` にはサイドチェーンフィールドがないため、レンダー情報の未使用
  スロットに対してシム側で同等の登録処理を繰り返して実装しています。`AAX_SDK_DIR` が必要で、
  `Extensions/Topology` もコンパイルに含めるようになりました。AudioSuite は対象外です。
- `cargo ferritron bundle <package> --features <list>` により、プラグインの feature を通じて既定オフの形式
  （VST 2 と AAX）を有効化できるようになりました。
- **AU**（実装済み、`cargo check --target aarch64-apple-darwin` で型検査済み、Mac では未実行）— 全 MIDI メッセージと
  ホストのトランスポートに対応。2 チャンネルまでで、サイドチェーンとレイテンシ通知はまだありません。
- `unsupported = "passthrough"`（VST3、CLAP）、CLAP の `surround` 拡張、`[midi] vst3_cc = "host"`。
- **Ferritron Editor**: パラメータが `id`、`initial`、`scale`、`text`、`automatable`、`hidden` を保持・編集できる
  ようになり（更新時に消えなくなりました）、`plugin.midi_input` / `categories`、`[audio]`、`[midi]`、`[vst3]`、
  `[vst2]`、`[clap]` 向けの `SetOption`、`NewGuid`、新しいフィールドと `options` を返す `Describe` を追加しました。
  CLI には `option`、`guid`、`param --param-id/--initial/--scale/--text` を追加しました。GUI には「Audio & Formats」
  画面とパラメータシート内の Advanced セクションを追加しました。**新しい外観** — エディタ独自のデザインに刷新:
  光る銅色のバーを備えた暗いラックサイドバー、淡い計測グリッド上の温かみのある紙面とグラファイトのサーフェス、
  角の立ったハードウェア風コントロール、ラベルとキー用の等幅書体、新しいアクセントカラー（Copper、Verdigris、
  Indigo、Magenta、Moss、Steel。古い選択は Copper にフォールバック）。挙動は Human Interface Guidelines に沿った
  ままです（キーボード操作、フォーカスリング、視差効果を減らす、ライト・ダーク、コントラスト）。Tauri ブリッジの
  代替を使ってブラウザ上で確認し、Tauri アプリのビルドも確認済みですが、ここではウィンドウとして実行していません。
- **R1** `AudioIo::channels_mut()` と `split_mut::<N>()`。
- **テスト** `Harness`: `process_with_sidechain`、`midi`、`set_layout`、`reactivate`、`host_param`、`normalized`、
  `set_normalized`、`text`、`parse_text`、`set_transport`、`take_main_requests`。

上記の範囲外: AUv3 はサイドチェーン、MIDI、レイアウト、トランスポートに未対応です。AU はサイドチェーン、
3 チャンネル以上、レイテンシ通知に未対応です。

**未完了（1.4.x へ移動）:** P2、P8、B5、R2–R5、E1–E13（VST 2 エディタを含む）、FNG（E3）、F2、T1、N1–N6、および
完了項目のドキュメント。

## 1.3.0 — 2026-11-08

あらゆるプラットフォームに対応しました。同じプラグインから LV2、AUv3、AAX、スタンドアロンアプリ、iPhone と
iPad、Android、Web（WAM 2.0）をビルドできます。1.2 で作ったプラグインはそのままビルドでき、パラメータ ID と
保存状態も引き続き有効です。新しい既定 feature（`lv2`、`standalone`、`auv3`）で形式が追加されます。
`default-features = false` を指定すると列挙した形式のみをビルドします。

### 追加
- **LV2**（`ferritron-lv2`、feature `lv2`、既定。Windows、macOS、Linux）: Rust で実装し、SDK は不要です。
  パラメータごとのコントロールポート（生値、トグル、選択肢付きの列挙型、単位）、インストゥルメント向け MIDI
  （サンプル精度）、状態（1 つの `atom:Chunk`）、レイテンシ、freewheel（書き出し音質）、任意長のブロックに
  対応します。エディタは `ui:parent` 経由で埋め込まれ（Windows、macOS）、`ferritron.instance` 用に
  `instance-access` を備えます。Turtle ファイルはプロジェクトファイルから生成します。プラグイン URI は
  `urn:ferritron:<plugin id>` です。
- **スタンドアロンアプリ**（`ferritron-standalone`、feature `standalone`、既定）: コンピュータのオーディオと
  MIDI を使ってプラグインを単体で動かせます（Windows は WASAPI と midir、macOS は Core Audio と Core MIDI、
  Linux は ALSA でエディタはまだなし）。アプリのウィンドウ内にエディタを表示し、実行間で状態を保持します。
  アプリの実行ファイルは `cargo ferritron` がコンパイルするランチャーです。
- **Android**（`--target android` / `aarch64-linux-android` / `x86_64-linux-android`）: Android SDK のツールと
  JDK だけで（Gradle なし）APK をビルドします。AAudio、`android.media.midi`、同じ `window.ferritron` を備えた
  WebView 上のプラグイン HTML/JS エディタ（またはパラメータから自動生成する、インストゥルメント用キーボード付き
  エディタ）に対応します。デバッグ鍵、またはリリース鍵（`FERRITRON_ANDROID_KEYSTORE`）で署名します。Android NDK
  （新 SDK ID `ndk`、`ANDROID_NDK_HOME`）が必要です。
- **AUv3**（`ferritron-auv3`、feature `auv3`、既定。macOS、iPhone、iPad）: スタンドアロンアプリ内のアプリ拡張
  です。拡張内に AU v2 コードを登録し、その `AUAudioUnitV2Bridge` をホストへ渡します。macOS ではビューが
  プラグインのエディタになります。**iPhone / iPad**（`--target ios`）: AUv3 を含むアプリ（RemoteIO、Core MIDI）。
  Xcode のある Mac が必要です。
- **AAX**（`ferritron-aax`、feature `aax`、既定オフ）: 開発者の AAX SDK（新 SDK ID `aax`、`AAX_SDK_DIR`）で
  コンパイルする `AAX_CMonolithicParameters` 上の C++ シムです。プラグイン独自のテキスト付きパラメータ、
  Master Bypass、1 チャンクとしての状態保存、インストゥルメント向け MIDI、レイテンシ、プラグインのエディタに
  対応します。SDK がない場合は警告を出して空のクレートとしてビルドされます。
- **WAM 2.0**（`ferritron-wam`、`--target web`）: AudioWorklet 上の WebAssembly として動作し、任意の WAM 2.0
  ホストが読み込める Web Audio Module です。サンプル精度のオートメーションと MIDI、状態保存、レイテンシ、
  キーと翻訳名を含むパラメータ情報、プラグインの Web エディタ（またはパラメータから自動生成するエディタ）、
  動作確認用ページ（`index.html`）を備えます。
- C ABI: `ferritron.describe.v1` を追加し、プラグインの情報を JSON（パラメータキー、種別、範囲、翻訳済みの
  名前と選択肢、エディタメッセージ）として返します。
- `cargo ferritron bundle --target web | android | ios`（および完全なターゲットトリプル）、形式メタデータキー
  `files`（リストとセクションを持つテンプレート）、`assets`、`ui`、`launcher` / `launcher-kind`、`package`、
  `symbol-values` を追加しました。テンプレートでは `{file}`、`{binary.uri}`、`{id.package}` が使えます。
- `ferritron_manifest`: `Manifest::host_params`、`template_scope`、`render`、`param_id`（コアと同一であることを
  テストで固定）、`java_package`、`Manifest::view` を追加しました。
- AU v2 上に構築するアダプタ向けに `ferritron_au::factory`（macOS では `editor_view` も）を追加しました。
  `ferritron-au` は iOS 向けにもビルドできます（Cocoa ビューなし）。

### 修正
- WebAssembly: インスタンス作成時にパニックしないようにしました（プロセス ID がないため）。これにより 1.2 で
  ビルドした分離 Level 2 ゲストが壊れていた問題も直りました。
- コアの Android ビルドを修正しました（POSIX 共有メモリがないため、Android ではプロセス分離を提供しません）。
- Mach-O バンドル: 内側のコード（フレームワーク、エンタイトルメント付きのアプリ拡張、ヘルパー）をバンドル本体
  より先に署名するようにしました。

## 1.2.0 — 2026-11-07

自身・トラック・互いを認識できるインスタンス機能を追加しました。1.1.x で作ったプラグインはそのままビルドでき、
パラメータ ID も引き続き有効です。1.2 で保存した状態にはパラメータエントリの後にインスタンス ID とストアが
付きますが、1.1 はこれらを無視して読み込めます。1.2 はそれ以前の全バージョンの状態を読み込めます。

### 追加
- **インスタンスハンドル**（`ferritron::InstanceHandle`、`Send + Sync`、クローン軽量）: プラグインは
  `Process::init`（新設、作成後に一度だけ呼ばれる）と `Context::instance` で自身のハンドルを受け取り、エディタは
  `Ui::instance`（GPU）と `window.ferritron.instance`（Web）、任意のコードは `ferritron::instances::<P>()`
  （プロセス内の生存中インスタンス一覧）と `instances_revision()` から取得できます。ハンドルが提供する機能:
  - `id()`: プロジェクトと一緒に保存される `InstanceId`。複製されたインスタンス（元のインスタンスが生存中に
    同じ状態を読み込んだ場合）には新しい ID が割り当てられます。
  - `track()`: ホストからの `TrackInfo { name, color, index }`（VST3 `IInfoListener`、CLAP `track-info`）。
    `[mcp]` 使用時に限らず全プラグインで利用できるようになりました。
  - `value` / `normalized` と `begin` / `set` / `end` / `edit`: 任意のスレッド（オーディオスレッド以外）から
    パラメータを変更してジェスチャーとしてホストへ伝え、DAW が正しいトラックへオートメーションを記録できます。
  - `wake()`: スリープ中のインスタンスに次のブロックを処理させます（CLAP は `request_process`）。ハンドル経由の
    編集や状態読み込みでも起床します。
  - `store()`: プロジェクトと一緒に保存されるキー・バリューストア（テキストまたはバイト列）。
  - `on_message` / `post`: Web エディタとの JSON メッセージ送受信。
- Web エディタ: `ferritron.send(obj)`、`ferritron.onMessage(fn)`、`ferritron.instance`（`{ id, track }`）、
  `ferritron.onInstanceChange(fn)` を追加しました。
- GPU エディタ: `Input::Leave`、`Ui::set_cursor(Cursor::…)`、`Ui::redraw_handle()`（任意のスレッドから
  `RedrawHandle::request()`）、`Ui::request_redraw()` を追加しました。インスタンス（トラック、ストア）や
  インスタンス一覧の変化時にも再描画されます。また `Ui::track()`、`Ui::track_name()`、`Ui::instance_id()`、
  ホストや GPU なしでエディタロジックを単体テストできる `Ui::for_tests::<P>(w, h)` を追加しました。
- パラメータ: プロジェクトファイルで `automatable = false` と `hidden = true` を指定できるようになりました
  （`ParamOptions`、`ParamSet::options`）。VST3 では `kCanAutomate` / `kIsHidden`、CLAP では
  `CLAP_PARAM_IS_AUTOMATABLE` / `CLAP_PARAM_IS_HIDDEN` に反映されます。Ferritron Editor の CLI は `--hidden` と
  `--not-automatable` を受け付けます。
- テスト: `Harness::params()`（型付き）、`Harness::instance()`、`Harness::set_track()`、`Harness::send_message()`。
- `ferritron-testhost`: PNG 形式のスクリーンショット（BMP 用に `--bmp`）、`--gui` と併用できる `--instances N`
  （各インスタンスに固有のトラック情報を通知）、マウス操作スクリプト `--drag X0 Y0 X1 Y1`、`--move X Y`、
  `--wheel X Y N`、`--leave`。
- `cargo ferritron bundle` が、ツールとプラグインの Ferritron バージョンが異なるときに警告を出すようになりました。
- C ABI: `ferritron.host.v2`（`ferritron_host_callbacks2`: ジェスチャーとしての編集、`request_process`）、
  `ferritron.track.v1`（`ferritron_track_info`）、`FERRITRON_PARAM_HIDDEN`。コールバックの `ctx` はエディタの
  `ferritron_view_host::ctx` と同じポインタであり、エディタはこれを使って自身のインスタンスを見つけます。
- サンプル `examples/instances`: 各インスタンスをトラックとともに表示し、どのインスタンスのエディタからでも
  レベルを設定でき、ストアにトラックごとのメモを保存します。
- **SDK 管理**: すべての SDK を 1 つのルールで探すようになりました（`ferritron_build::sdk`）: プロジェクト
  ファイルでのバージョン固定（`[sdk] vst3 = "3.8.1"`）、なければ `sdk.toml` の `source`（`auto`、`env`、
  `managed`、`path`）、それもなければ探索場所を列挙してビルドを停止します。Ferritron の SDK フォルダには
  複数バージョンを並べて置けます（`C:\Ferritron\SDK` または `~/Ferritron/SDK`、`FERRITRON_SDK_ROOT`）。
  `cargo ferritron sdk status | list | available | fetch | use | source | remove` を追加し、`fetch` は配布元から
  ダウンロードする前にライセンスを表示して確認を取り、各パートを検証し（SHA-256 またはタグアーカイブの git
  コミット）、失敗時には何も残しません。新クレート `ferritron-sdk`（カタログと取得処理）を追加しました。
  `sdk.toml` がない場合、ビルドは 1.1 と同じ挙動です。
- **macOS ターゲット**: `cargo ferritron bundle --target aarch64-apple-darwin | x86_64-apple-darwin | universal-apple-darwin`
  （バンドル構成は実行マシンではなくターゲットで決まり、universal は lipo で結合）。Windows や Linux からは
  xclang 経由でビルドできます（`cargo ferritron sdk fetch xclang` の後、Apple の規約のもとで Apple SDK 向けに
  `fetch macos`）。最小対応は macOS 13.0（`MACOSX_DEPLOYMENT_TARGET`）。Mac 上では
  `cargo ferritron notarize <bundle>`（`xcrun notarytool`）が使え、Mac 以外では `rcodesign` がインストールされて
  いれば署名します。
- CI: macOS 上でサンプルをバンドルして VST3 validator、clap-validator、auval を実行する `.github/workflows/macos.yml`
  を追加しました（任意で Windows でクロスビルドしたバンドルも検証可能）。
- Ferritron Editor（クローズドソース）: SDK 設定（取得元、バージョン、ライセンスシート確認後の取得、削除）、
  新しい SDK と新しい Editor の更新確認を追加しました。Windows スターターキットはインストーラー形式
  （`Ferritron-StarterKit-<v>-windows-x64-setup.exe`、Inno Setup、ユーザー単位）でも提供され、それで導入した
  Editor は自動更新されます（新しいセットアップをバックグラウンドでダウンロードし、リリースの SHA-256 で検証して、
  Editor 終了時にウィンドウなしで実行）。Editor の実行ファイル名は全パッケージで `Ferritron Editor.exe` に統一
  しました。

### 変更
- **プロジェクトファイル名を `<name>.ferritroject` に変更しました。** `.frtx` もすべての箇所（ビルド、CLI、
  Editor）で引き続き読み込めますが、両方が同一パッケージにある場合はエラーになります。新規プロジェクト、
  サンプル、ロックされたプロジェクト（`.ferritroject-locked`。`.frtx-locked` も引き続き開けます）は新しい名前を
  使います。
- `ParamSet` に `options`（既定実装あり）を追加し、`Context` と `ferritron-core` の状態形式に上記フィールドを
  追加しました。`Input`（GPU）に新しいバリアント `Leave` が加わったため、網羅的な `match` にはアームの追加が
  必要です。

### このリリースに含まれないもの
- インスタンスハンドル、トラック情報、エディタメッセージは、プラグインとエディタがホストのプロセス内にあることを
  前提とします。`[isolation]` や `[view] process = true` の場合、およびホットリロード中は `Ui::instance` が
  `None` になり、ハンドルからホストは見えません。
- Audio Unit: ハンドル経由の編集は `ferritron.host.v1`（単発編集）を使い、トラック情報には未対応です。
- macOS: メンテナーによる Mac 実機でのビルドと実行はまだ行っていません。CI ワークフローは作成済みですが未実行
  です。クロスビルドしたバンドルは、Mac で検証されるまで「ビルド済み」であって「動作確認済み」ではありません。
- PanStudio からの要望のうち未対応の項目: GPU エディタ向けの日本語フォントフォールバック付き 2D 描画ヘルパー、
  ネイティブのツールチップとメニュー、マルチチャンネルバス、トランスポート、サイドチェーン、スムージングと
  メーターのヘルパー、プリセット、アンドゥ、DirectLink の検出、グループ、フローティングエディタウィンドウ。
  また CLAP バリデータの非正規化数警告は未調査です（手元にバリデータがないため）。

## 1.1.0 — 2026-11-07

動的なパフォーマンス向上とエディタの高速化を行いました。1.0.x で作ったプラグインはそのままビルドでき、
パラメータ ID と保存状態も引き続き有効です（1.1.0 で保存した状態には新しい音質スイッチが含まれる場合が
ありますが、1.0.x は無視します）。

### 追加
- **無音時のスリープ**: プラグインの入力が無音（-120 dBFS 未満）のまま出力が続き得る時間が過ぎると、
  `process` を呼ばずに無音を出力します。入力、ノート、パラメータ変更があると同一ブロック内で復帰します。
  出力が続く時間は `Process::tail() -> Tail` で指定します（既定の `Tail::Auto` は入力・出力とも無音かつ
  保持ノートなしが 2 秒続いたとき、`Tail::Samples(n)`、または `Tail::Infinite`）。ホストへも通知されます:
  VST3 の無音フラグと `getTailSamples`（以前は「テールなし」を返していたため一部ホストがリバーブのテールを
  切ることがありました）、CLAP の `CLAP_PROCESS_SLEEP`、コンスタントマスク、`clap.tail` 拡張。C ABI 拡張は
  `ferritron.sleep.v1` です。
- **書き出し音質**: `Context::quality` と `Setup::quality` に `Quality`（`Normal`、`Best`）を追加しました。
  ホストのオフラインレンダリング（書き出し、バウンス）中は Best、それ以外は Normal になります。VST3 がホストの
  ブロックごとの処理モードを渡すようになり、ブロック単位で音質が追従します。プロジェクトファイルに `[quality]` を
  書くと、ユーザーが手動で切り替えられる「Quality」スイッチ（Auto / Normal / Best、音質: 自動 / 標準 / 最高）が
  付きます。プロジェクトに保存され、オートメーションはできません。
- Web エディタ: `[view] background = "#rrggbb"`（ページが描画されるまで塗る背景色で、白いちらつきを防止）と
  `[view] preload`（既定 true）を追加しました。`ferritron.builtins` からページへバイパスと音質スイッチを渡します。
- テスト用に `Harness::set_offline` と `Harness::sleeping` を追加しました。
- `ferritron-testhost`: `timing:` 行、`FERRITRON_TESTHOST_OPEN_AFTER`、`FERRITRON_TESTHOST_REOPEN`。
  `FERRITRON_TRACE=1` でプラグイン内のエディタおよび GPU 起動をトレースできます。

### 変更
- **オープンソース化**: Ferritron を MIT または Apache-2.0 のデュアルライセンスとしました（`LICENSE-MIT`、
  `LICENSE-APACHE`）。Ferritron Editor（プロジェクトロック機能付き）はクローズドソースとし、単体または
  Ferritron 同梱のスターターキットとして Releases ページで配布します。
- 新規プロジェクトのテンプレートを Editor から `ferritron-manifest`（`Template`、`new_project`）へ移したため、
  `cargo ferritron new` が Editor に依存しなくなりました。新規プロジェクトはビルド時固定パスではなく、
  `FERRITRON_HOME` または実行プログラムの上位ディレクトリ（チェックアウト、またはスターターキットの `bin/` の
  隣の `ferritron/`）からフレームワークを探します。
- **Web エディタの高速オープン**（Windows）: WebView2 のブラウザプロセスを最初のインスタンス作成から 250 ms
  後に非同期起動し（ホストがスキャン目的だけで作ったインスタンスでは起動しない）、インスタンスが存在する間は
  非表示の WebView で維持し、全エディタで 1 つの環境を共有します。開く時間は 300 ms 以上（前のブラウザ終了待ち
  がある場合は数秒）から約 60〜80 ms になりました。
- WebView2 のデータをホストプログラムごとに分けるようにしました（`%LOCALAPPDATA%\Ferritron\WebView2\<host>`）。
  異なる WebView2 オプションを持つ 2 つのプログラム（例: 2 つの DAW の同時起動）が同じフォルダを共有すると、
  2 つ目でどのエディタも開けなくなる問題（`ERROR_INVALID_STATE`）を解消しました。
- **Web エディタでの右クリック**でブラウザのメニューが出ないようにしました。ページには引き続き独自のメニュー用
  に `contextmenu` イベントが届きます（`ferritron.nativeContextMenu = true` で元に戻せます）。ブラウザの
  ショートカットキー（再読み込み、印刷、検索）も無効化しました。
- **WebAssembly プラグイン**のコンパイル済みモジュールをディスクにキャッシュするようにしました
  （`%LOCALAPPDATA%\Ferritron\wasm`、モジュールと wasmtime 設定をキーとする）。読み込み時間が約 190 ms から
  約 2 ms になりました。`FERRITRON_WASM_NO_CACHE` で無効化できます。
- **GPU 処理**で全 wgpu バックエンドではなく最初に Vulkan（Apple では Metal）だけを起動し、ハードウェア GPU が
  ない場合のみ他にフォールバックするようにしました（`WGPU_BACKEND` で上書き可能）。初回有効化が約 790 ms から
  約 400 ms になりました。

## 1.0.1 — 2026-11-07

リファクタリングのみです。プラグイン API、プロジェクトファイル形式、C ABI、パラメータ ID、保存状態に変更は
ありません。1.0.0 で作ったプラグインはそのままビルドできます。

### 追加
- `ferritron::VERSION`: プラグインのビルドに使われた Ferritron のバージョン。
- `cargo ferritron --version`。
- 新規プロジェクト（`cargo ferritron new`、Ferritron Editor）が、作成時の Ferritron バージョンを `ferritron`
  依存関係に記録するようにしました。
- `crates/ferritron-build`: ビルドスクリプト間で共有するヘルパー（開発者の SDK 探索、エラーメッセージ、
  `FERRITRON_SKIP_NATIVE`）。

### 変更
- GPU エディタ（`ferritron-gpu-view`）: Windows と macOS のビューに重複していた描画・入力・リサイズのロジックを
  1 つの `Canvas` に統合しました。
- GPU 処理（`ferritron-gpu`）: コンボルバーとリアルタイム IIR バンクの共有 GPU スレッドを、2 つのコピーから
  1 つの汎用バッチャー（`batch.rs`）に統合しました。
- プロセス分離（`ferritron-core`）: `os.rs` と `shm.rs` に重複していた Win32 宣言を 1 つのモジュール
  （`isolation/win32.rs`）にまとめ、`rundll32.exe` 経由の子プロセス起動を、別プロセスのプラグインとエディタで
  共有する 1 つの関数にしました。
- VST3、CLAP、ARA、テストホストのビルドスクリプトが `ferritron-build` を使うようにしました。テストホストは
  `VST3_SDK_DIR` / `CLAP_SDK_DIR` に SDK が含まれているかも検査します。
- その他の小規模整理: マクロ内のパラメータ型マッピングの一本化、Slang ハーネスプレリュードの一本化、ABI テストの
  状態ヘルパー、CLI の `cargo_program()`。

## 1.0.0

最初のバージョンです。VST3 / CLAP / ARA 2 / Audio Unit（macOS、Mac 実機では未実行）、Web および GPU エディタ、
分離レベル 1〜3、ホットリロード、GPU 処理、ノードグラフ、Slang カーネル、C++ / C# プラグイン、MCP、
Ferritron Editor、プロジェクトロックを備えます。`docs/architecture.md`（v1.36 までの設計書）を参照してください。

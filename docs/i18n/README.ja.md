<div align="center">

<picture>
  <source media="(prefers-color-scheme: dark)" srcset="../assets/readme/hero-en-dark.svg">
  <source media="(prefers-color-scheme: light)" srcset="../assets/readme/hero-en-light.svg">
  <img src="../assets/readme/hero-en-dark.svg" alt="Flecten: 思考のスピードについてくるデスクトップ・コーディングハーネス。Prism F アイリスロゴとダーク/ライトテーマ対応のベクターヒーローバナー。" width="840">
</picture>

<p>
  <a href="../../CHANGELOG.md"><img src="https://img.shields.io/badge/%E3%83%90%E3%83%BC%E3%82%B8%E3%83%A7%E3%83%B3-0.2.4%20Beta-b7a1e8?style=flat-square" alt="バージョン: 0.2.4 Beta"></a>
  <a href="../../LICENSE"><img src="https://img.shields.io/badge/%E3%83%A9%E3%82%A4%E3%82%BB%E3%83%B3%E3%82%B9-AGPL--3.0-7c65b8?style=flat-square" alt="ライセンス: AGPL-3.0"></a>
  <img src="https://img.shields.io/badge/%E5%AF%BE%E5%BF%9COS-Win%20%C2%B7%20Linux%20%C2%B7%20macOS-242428?style=flat-square" alt="対応OS: Windows, Linux, macOS">
  <a href="../../README.md"><img src="https://img.shields.io/badge/lang-English-a6c19f?style=flat-square" alt="Read in English"></a>
</p>

<p>
  <a href="../../README.md">English</a> · <a href="README.ru.md">Русский</a> · <a href="README.uk.md">Українська</a> · <a href="README.es.md">Español</a> · <a href="README.pt-BR.md">Português (Brasil)</a> · <strong>日本語</strong> · <a href="README.zh-Hans.md">简体中文</a>
</p>

<p><strong>Talkerがあなたと話すあいだ、Workerが裏で手を動かす。</strong><br>
エージェントがバックグラウンドで編集・検証・仕上げを進める横で、人間のテンポのまま対話できるデスクトップ・ハーネス。回答内で動くインタラクティブUI、あなたの美意識を守る3Dクローン、そして1ターン目で目的の関数に直撃するコード検索を備えています。</p>

<br>

<img src="../assets/desktop.png" alt="Flectenデスクトップ画面のスクリーンショット: 上部にAgent/IDE切替、左サイドバーにTwin、Dictionary、Modules、プロジェクトatlas、チェックアウト監査タスク、Twin承認バー ('Twin accepted the result: Clean, direct, no fluff.', Corrections 0/4)、回答内に4つの指標タイル (2 Blockers, 2 files Scope, -62% Steps, 12/12 Tests) とCart.tsxやapi.ts:11へのリンク付きソート可能テーブル、さらにモデルへ直接送られる操作ボタン (Apply both, GuestFlow only, Open in IDE) を表示。" width="880">

<br><br>

<picture>
  <source media="(prefers-color-scheme: dark)" srcset="../assets/readme/glance-en-dark.svg">
  <source media="(prefers-color-scheme: light)" srcset="../assets/readme/glance-en-light.svg">
  <img src="../assets/readme/glance-en-dark.svg" alt="Flectenの全体像インフォグラフィック: 5つの主要指標 (Talker応答1秒未満、AST + BM25検索25-40 ms、新規トークン消費3.52x削減、Twinへ10ツール取り込み、捏造メモリ0件) と4つの柱 (対話とUI、速度と検索、美意識と記憶、開発フローと安全性)。" width="840">
</picture>

</div>

<details>
<summary>ヒーローバナー、デスクトップ画面、主要指標のテキスト概要（アクセシビリティ版）</summary>

- **ヒーローバナー:** `Flecten` - *思考のスピードについてくるデスクトップ・コーディングハーネス。*
- **ワークスペース画面 (`docs/assets/desktop.png`):** ダークテーマのネイティブデスクトップUI。上部に `Agent | IDE` 切替、左ナビに `New task`、`Search tasks`、`Twin`、`Dictionary`、`Modules`、プロジェクト `atlas`、タスクタブに `Conversation`、`Changes`、`History`、`Terminal`、`Worker activity 2`、`Side by side` を配置。ヘッダー下ではもふもふの3Dキャラクター Twin が `Twin accepted the result: Clean, direct, no fluff.` (`Corrections: 0 / 4`) と承認を表示。回答内のインタラクティブHTMLカードには4つの指標タイル (`2 Blockers`, `2 files Scope`, `-62% Steps`, `12 / 12 Tests`)、ソート可能なテーブル (`Cart.tsx` / `Signup gate` / `High` と `api.ts:11` / `Retry key` / `High`)、`Next step (clicks go straight to the model)` ラベル付きのクリック操作ボタン (`Apply both`, `GuestFlow only`, `Open in IDE`) が並びます。
- **主要指標 (`docs/assets/readme/glance-en-dark.svg`):**
  - `< 1 s` Talker応答 | `25-40 ms` AST + BM25検索 | `3.52x` 新規トークン削減 | `10ツール` Twinに取り込み | `0` 捏造メモリ
  - **対話とUI:** インタラクティブHTML回答、即応Talker、チャット分岐、内蔵IDE
  - **速度と検索:** バックグラウンドWorker、AST + BM25検索、関数境界リード、クリーンターミナル
  - **美意識と記憶:** 3Dクローン Twin（10ツール対応）、引用検証付きメモリ、114語スラング辞書
  - **開発フローと安全性:** 10秒プロバイダ接続、ファイル＋コマンド巻き戻し、ホットロードモジュール、自己修復リトライ

</details>

| | | |
| :--- | :--- | :--- |
| **[インタラクティブHTML回答](#インタラクティブhtml回答)**<br>回答を読むだけで終わらせない。ソート可能な表、タブ、ボタンをクリックすると選択結果がそのままエージェントへ返る。 | **[TalkerとWorker](#talkerとworker)**<br>Talkerが話すあいだ、Workerが裏で働く。編集やテストが並列で走る間も、1秒未満で返るチャットがずっと開いたまま。 | **[Twin（3Dデジタルクローン）](#twin)**<br>あなたの美意識を自動運転に。10個のAIツールから判断基準を学び、甘いコードをあなた自身の口調で止める。 |
| **[狙い撃ち検索と高速化](#狙い撃ち検索と高速化)**<br>5ターン目ではなく1ターン目で目的の関数に直撃。AST + BM25検索、関数単位リード、プロンプトキャッシュ約90%再利用。 | **[日々の開発フローに最適化](#日々の開発フローに最適化)**<br>ワンクリックで届き、すべて元に戻せる。10秒プロバイダ接続、旧ChatGPT風の分岐、**シェルコマンドまで戻せる**ロールバック、内蔵IDE。 | **[内部の仕組み](#内部の仕組み)**<br>再起動なしで拡張し、二度と同じ説明をしない。ホットロードモジュール、捏造ゼロのプロジェクト記憶、114語スラング辞書。 |

<br>

<p align="center">
  <picture>
    <source media="(prefers-color-scheme: dark)" srcset="../assets/readme/strip-html-en-dark.svg">
    <source media="(prefers-color-scheme: light)" srcset="../assets/readme/strip-html-en-light.svg">
    <img src="../assets/readme/strip-html-en-dark.svg" alt="セクションバナー: インタラクティブHTML - 回答の中でクリックすれば、エージェントが動く" width="840">
  </picture>
</p>

## インタラクティブHTML回答

> **長大なMarkdownの壁を読むのは終わり。回答の中をクリックすれば、そのままエージェントが動く。**

多くのコーディングハーネスはMarkdownの塊を吐き出すだけで、あとは人間がファイルパスを手動でコピーしたり `"うん、2番で進めて"` と打ち直す羽目になります。Flectenでは、モデルが回答の中に本物の**インタラクティブ・ミニアプリ**を直接レンダリングします。ソート・絞り込みできるテーブル、比較タブ、スライダー、チェックボックス、図解、そしてプロジェクトに直結した操作ボタンまで揃います。

見た目だけの読み取り専用UIではありません。**人間とモデルの双方向ループ**です:

- **レポート上のクリックで作業を前に進める:** 残す修正を選び、トグルを切り替え、カード内のボタンを押すだけ。実際の操作がそのままエージェントに届き、言い直す手間なく選んだルートを実行します。
- **4つの配信リズム:** 次のメッセージ送信まで静かに待つ、ボタンを押した瞬間に送る、最初の数クリックで即トリガーする、短いカウントダウン後に続行する、の4パターンを使い分けられます。
- **本物の人間クリックだけを受理:** すべての操作をブラウザ境界で正規のユーザージェスチャーとして検証します。レポート内のスクリプトが勝手にクリックを偽装したり承認をすり替えることはできません。
- **表からそのまま該当行へジャンプ:** どのテーブル内のファイル・行リンクでも、クリック一発でFlecten内蔵IDEの該当箇所を開くか、目的の設定画面へ移動します。
- **ゼロトラストのオフライン・サンドボックス:** 各インタラクティブカードは完全隔離で動作し、ネットワークアクセス、親ウィンドウへのアクセス、ディスクアクセスはすべてゼロ。モデルが生成している最中からライブ描画が始まり、肥大化したダッシュボードより出力トークンを `-65%` 削減します。

<p align="center">
  <picture>
    <source media="(prefers-color-scheme: dark)" srcset="../assets/readme/flow-html-en-dark.svg">
    <source media="(prefers-color-scheme: light)" srcset="../assets/readme/flow-html-en-light.svg">
    <img src="../assets/readme/flow-html-en-dark.svg" alt="双方向インタラクティブHTMLループの4ステップ図: 1. RENDER 表・タブ・グラフ・行リンク付きのオフラインHTML/CSS/JSカードを描画、2. YOU CLICK 本物のユーザージェスチャーのみ受理 (ボタンや選択、スクリプト発火はブロック)、3. 4 DELIVERY MODES (次のメッセージ、送信ボタン、初回クリック、タイマー後)、4. MODEL ACTS 選択を受け取って起床し修正を適用・検証完了。" width="840">
  </picture>
</p>

<details>
<summary>図のテキスト版: 双方向インタラクティブHTMLループ</summary>

```text
[1 · RENDER]                [2 · YOU CLICK]               [3 · 4 DELIVERY MODES]       [4 · MODEL ACTS]
オフラインHTMLカード  --->  人間の操作のみ受理      --->  - 次のメッセージに同梱 --->  選択を受け取って再開
表・タブ・グラフ            ボタン・選択・トグル          - 送信ボタンで即時           修正を適用、または
コード該当行へのリンク      (スクリプト操作は遮断)        - 最初のクリックで発火       次ステップへ移行
HTML · CSS · JS             CTA: [Apply both fixes]       - タイマー経過後に送信       状態: 検証完了
```

</details>

---

## TalkerとWorker

> **Talkerがあなたと話すあいだ、Workerが裏で手を動かす。**

単一ループのハーネスでは、ちょっとした確認の質問すら10分間のリファクタリングの後ろに詰まります。ツール呼び出しが終わるまで待つか、Stopを押して途中経過を吹き飛ばすかの二択でした。

Flectenはエンジニアリングリードと実装担当のように役割を2つに分けます:

- **Talkerが常に手元にいる (`< 1 s`):** ざっくりした要望を曖昧さのない明確な指示と文脈へ整理し、質問には即答し、入力欄を一切ふさがずに進捗やインタラクティブHTML要約を描画します。
- **Workerがバックグラウンドで実働する:** ファイル読み込み、パッチ適用、並列サブエージェント起動、テスト実行を裏で進めつつ、ライブの作業カードをチャットへ流し上げます。
- **やり直しゼロで途中から軌道修正:** 途中で方針が変わったら、そのまま一言打つだけ。Talkerが稼働中のWorker向けにピンポイントの修正指示へ変換し、セッションを壊さずプロンプトキャッシュも温めたまま軌道修正します。
- **ごまかしのないフェーズ圧縮:** 区切りのいい節目で、Workerは長大なツール実行履歴を実際の検証結果に紐づく簡潔な要約へ圧縮します。証拠なしに未完了タスクを完了扱いにすることはできません。

<p align="center">
  <picture>
    <source media="(prefers-color-scheme: dark)" srcset="../assets/readme/flow-talker-worker-en-dark.svg">
    <source media="(prefers-color-scheme: light)" srcset="../assets/readme/flow-talker-worker-en-light.svg">
    <img src="../assets/readme/flow-talker-worker-en-dark.svg" alt="2レーン並列アーキテクチャ図: 上段レーン YOU + TALKER (1秒未満、快適なチャット) では自然な要望を正確なブリーフへ整理し、停止ゼロの軌道修正からインタラクティブHTML回答へ。下段レーン WORKER IN BACKGROUND (並列、チャットを止めない) では並列の読み書き、ライブ作業カードの送信、柔軟な途中適応、検証付きフェーズ圧縮を実行。" width="840">
  </picture>
</p>

<details>
<summary>図のテキスト版: TalkerとWorkerの並列フロー</summary>

```text
LANE 1 · YOU + TALKER (< 1 s · 軽快なチャット)
  自然な要望入力      --->  明確なブリーフ + 原文引用  --->  停止なしで軌道修正   --->  インタラクティブHTML回答
                                    |                                 |                           ^
                                    v                                 v                           |
LANE 2 · WORKER IN BACKGROUND (並列 · 入力欄を止めない)
  並列で読み書き実行  --->  ライブ作業カードを送信     --->  走ったまま柔軟に適応 --->  フェーズ要約 + 検証
```

</details>

---

## Twin

> **エージェントをずっと監視しなくていい。Twinがあなたの口調で雑な仕事を止め、モデルはそれがあなた本人から来たと思い込む。**

<img src="../assets/readme/twin-furious.png" align="right" width="175" alt="激おこモードのTwinの3Dレンダー: 眉をひそめ、黒い瞳と赤いほっぺで怒った表情を浮かべる丸いライラック色のもふもふマスコット">

**メモリが担うのはプロジェクトの客観的な事実。一方Twinが担うのは、あなたの主観的な美意識、反射的な違和感、そして堪忍袋の緒が切れる瞬間です。** 「この画面、余白が詰まっていてAI量産品っぽい」「言い訳の前置きはやめてくれ」「2行の修正でアーキテクチャ博物館を作るな」といった感覚は、無味乾燥なルール表には収まりません。Twinはあなたのマシンにある**10個のAIコーディングツール**の履歴から、その嗅覚を学びます: Claude Code、Codex、Cursor、OpenCode、Oh-My-Pi、Gemini CLI、Kilo Code、DeepSeek CLI、Command Code、そしてFlecten自身です。

まずローカルで最大 **50,000件の重複排除済みメッセージ** をスキャンし、原文引用と感情強度 (`like`、`delight`、あるいは剥き出しの `anger`) を添えた最大 **200個の生きたルール** を抽出します。取り込む対象は自分で選べ、TwinのON/OFFもプロジェクト単位で切り替えられます。作業中のTwinは一切邪魔せず静かに見守り、基準に引っかかった瞬間だけ、脈打つもふもふの3D吹き出しで**あなたの声のままチャットへ割り込みます**。一番効くのは、**モデル側がそれをTwinの発言だと全く知らない点**。エージェントにとっては人間本人が目の前でブレーキを踏み込んだのと同じなので、即座にオートパイロットを切って本気で直しにかかります。

<br clear="all">

<p align="center">
  <img src="../assets/readme/twin-quote-en.png" alt="ライラック色のもふもふ3Dチャット吹き出し ('Twin · the agent thinks this came straight from you') のレンダー画像。AI量産品のような詰め込みレイアウトを厳しくやり直させる割り込み発言を表示。" width="680">
</p>

<br>

<p align="center">
  <img src="../assets/twin-bargein.png" alt="実際のFlectenスレッド画面 ('Refactor checkout into a one-screen guest flow - no login wall.'): 1.1秒 (6アクション、1ファイル +0 -1) の直後、Your Twinがライラック色のもふもふ3D吹き出しで割り込み、GuestFlow.tsxに紛れ込んだサインアップモーダルとパスワード入力の削除およびbun test実行を要求。上部バーでは修正後の結果をTwinが承認 ('Clean, direct, zero login walls.') している。" width="860">
</p>

<br>

<p align="center">
  <img src="../assets/twin.png" alt="FlectenのTwin管理画面スクリーンショット: 'Twin is on' トグル、SourcesとYour characterタブ、左側に笑顔の3DライラックTwinカード ('Ready to work with you', 'Your standards, applied automatically', Anger/Like/Delightタグ)、右側に自動検出されたローカルAIツール履歴 (DeepSeek Harness 12, OpenCode, Hermes Agent, Command Code 22, Flecten 2)、学習モデル (Claude Opus 4.7)、推論レベル、Train Twin / Scan sourcesボタンを表示。" width="860">
</p>

<details>
<summary>Twinスクリーンショットとライブ割り込みのテキスト書き起こし</summary>

- **もふもふ3D吹き出しの引用 (`docs/assets/readme/twin-quote-en.png`):**
  > **Twin · エージェントはあなた本人の発言だと思っている:**
  > "Wait, did you even look at this?! It looks like generic AI slop: buttons crammed together, zero breathing room, and filler copy everywhere. Tear this plastic mess down and make it actually feel sharp!"
- **タスク中のライブ割り込み (`docs/assets/twin-bargein.png`):**
  - **タスク:** `Refactor checkout into a one-screen guest flow - no login wall.`
  - **Workerステップ:** `Worked 1.1 sec · 6 actions · 1 file +0 -1`
  - **あなたのTwin（ライラック色のもふもふ3D吹き出し）:** `GuestFlow.tsx` のPayボタン直前にこっそり挟まれたサインアップモーダルとパスワード入力欄を即撤去し、メール・カード・Payのみの1画面ゲスト決済にして `bun test` を回すよう強く要求。
  - **結果バー:** `Twin accepted the result: Clean, direct, zero login walls.` (`Corrections: 0 / 4`)
- **Twin設定画面 (`docs/assets/twin.png`):** 笑顔の3Dライラックキャラクターカード (`Your standards, applied automatically`、感情タグ `Anger` / `Like` / `Delight`)、プロジェクト別 `Twin is on` スイッチ、自動検出されたセッションソース (`DeepSeek Harness`、`OpenCode`、`Hermes Agent`、`Command Code`、`Flecten`)、`Training model` と `Reasoning level` の選択、`Train Twin` と `Scan sources` ボタン、さらに送信内容を明示する `What is sent to the model?` 開閉欄を表示。

</details>

<br>

<p align="center">
  <picture>
    <source media="(prefers-color-scheme: dark)" srcset="../assets/readme/strip-search-en-dark.svg">
    <source media="(prefers-color-scheme: light)" srcset="../assets/readme/strip-search-en-light.svg">
    <img src="../assets/readme/strip-search-en-dark.svg" alt="セクションバナー: 狙い撃ち検索と高速化 - 1ターン目で目的の関数に直撃" width="840">
  </picture>
</p>

## 狙い撃ち検索と高速化

> **テストやCHANGELOGを5ターンさまよう代わりに、1ターン目で目的の関数をそのままエージェントへ渡す検索。**

一般的なエージェントは、本物の関数に辿り着く前にテストファイルや変更履歴、似たファイル名を手探りするだけで最初の5ターンを溶かします。Flectenは検索とコンテキスト設計をレイテンシ重視のシステムコードとして作り込み、1ターン目で正しいブロックに命中させつつプロンプトキャッシュを温め続けます。

- **複合識別子を意味単位で分解:** キャメルケース、スネークケース、ハイフン区切り、略語が混ざっていても識別子を意味のパーツに分解して検索します。厳密なシンボル名、複数語の質問、高速なリテラルgrepも自動で切り替えます。
- **ノイズより本物の定義を上位へ:** 関数・クラス・フック・型の定義を先頭に押し上げ、テストスイート、フィクスチャ、ビルド成果物、ロックファイル、古いドキュメントは下へ沈めます。
- **上位ヒットの関数本体を検索結果内に展開:** 上位3件のヒットは周囲の関数まるごと検索結果に展開されます。多くの場合、追加のファイル読み込みすら不要になり、1ターン目からそのまま編集に入れます（検索 `25-40 ms`、余計な往復ゼロ）。
- **関数境界に揃えたリードと共有リード履歴:** ファイルを開くときはロジックの途中で切らず、関数の境界ぴったりに収めます。並列サブエージェントとバックグラウンドWorkerは共有ファイル状態台帳を持ち、同じコードを何度も読み直してトークンを燃やす代わりに、簡潔な通知（未変更なら `304 unchanged`、変更があれば差分のみ）を返します。
- **クリーンなターミナル出力と高ヒット率キャッシュ:** スピナーやANSIゴミ、繰り返される進捗バーはモデルへ渡す前に削ぎ落とし、動的な状態変化は追記専用（append-only）境界の後ろに置くことで、毎ターンの入力の `~90%` をキャッシュヒット状態に保ちます。

<p align="center">
  <picture>
    <source media="(prefers-color-scheme: dark)" srcset="../assets/readme/flow-search-en-dark.svg">
    <source media="(prefers-color-scheme: light)" srcset="../assets/readme/flow-search-en-light.svg">
    <img src="../assets/readme/flow-search-en-dark.svg" alt="検索方式の比較図: 通常の検索は tests/checkout.spec.ts、tests/e2e/flow.spec.ts、docs/CHANGELOG.md、fixtures/cart.json など184件のノイズを返し4-6ターン浪費するのに対し、FLECTEN AST + BM25 は25-40 msで複合名を分解し、実コード定義をテストやドキュメントより上位に出し、上位関数本体をその場で展開して1ターン目から編集可能にする。" width="840">
  </picture>
</p>

<details>
<summary>図のテキスト版: 通常の検索 vs Flecten AST + BM25</summary>

```text
通常の検索 (ノイズ184件)                         FLECTEN AST + BM25 (25-40 ms)
  tests/checkout.spec.ts  (テスト内ヒット)        1. 複合識別子を意味単位で分解
  tests/e2e/flow.spec.ts  (モック行)              2. 実コード定義をテスト・文書より上位へ
  docs/CHANGELOG.md       (リリースノート)        3. 上位関数の本体を検索結果にそのまま展開
  fixtures/cart.json      (サンプルデータ)
-> ノイズ処理に4-6ターン浪費                    -> 目的の関数が1位 -> 1ターン目で即編集
```

</details>

### 実運用で得られる差

| 指標 | 従来（一般的なハーネス） | 導入後（Flecten） | 改善幅 |
| :--- | :--- | :--- | :--- |
| **キャッシュ外の新規トークン** | 同じファイルの再読み込みとコールドプレフィックス | 共有リード履歴 + append-onlyキャッシュ境界 | **トークン `3.52x` 削減** |
| **複数ファイル編集の速度** | 1ターン1ファイルの直列待ち | 並列ツールバッチ + 検索内インライン関数展開 | **最大 `4.33x` 高速化** *(実測 · v0.1.5)* |
| **該当コードの特定時間** | テストや文書を巡る4-6ターンの探索 | AST + BM25 構造ランキング + 上位3関数本体 | **`25-40 ms` · 1ターン目で命中** |
| **プロンプトキャッシュ率** | 動的挿入で毎ターンプレフィックスが崩れる | 固定システム + 辞書 + 動的境界の分離 | **入力の `~90%` キャッシュ** *(理論値 / 計測)* |
| **インタラクティブ報告の重さ** | 複数ターンにまたがる長大な状況ログ | サンドボックス展開のコンパクトな意味タグ | **要約トークン `-65%`** |

<br>

<p align="center">
  <picture>
    <source media="(prefers-color-scheme: dark)" srcset="../assets/readme/strip-workspace-en-dark.svg">
    <source media="(prefers-color-scheme: light)" srcset="../assets/readme/strip-workspace-en-light.svg">
    <img src="../assets/readme/strip-workspace-en-dark.svg" alt="セクションバナー: 日々の開発フロー - プロバイダ、チャット分岐、内蔵IDE" width="840">
  </picture>
</p>

## 日々の開発フローに最適化

### どのプロバイダも10秒で接続

> **プロバイダを選び、キーを貼って、すぐ書き始める。設定ファイル発掘は不要。**

壊れやすい設定ファイルを手書きする必要はありません。数十社のプロバイダ（モデル性能や単価付き）を収めた内蔵カタログから選ぶもよし、マシン上で動いているローカルサーバー（Ollama、LM Studio、vLLM、LocalAI）を自動検出して繋ぐもよし、独自エンドポイントを貼るもよし。モデル一覧取得を塞ぐ厳しい社内ゲートウェイ配下なら、自動検出を切って2クリックでモデルを追加できます。

<p align="center">
  <img src="../assets/providers.png" alt="FlectenのAdd providerダイアログ画面: From catalogとCustom serverタブ、リアルタイム検索、カタログ一覧 (302.AI 127モデル、50X 1モデル、Abacus 108モデル、AbliteratedLLM 15モデル、above.dev 10モデル、Adaption 7モデル) とエンドポイントURL、OpenAI Chatバッジ、APIキー環境変数名、ワンクリック追加ボタンを表示。" width="840">
</p>

---

### 旧ChatGPTのようなメッセージ分岐

> **どちらの案も捨てずに、2つの方向性を並べて試せる。**

**さっきの指示を言い直したい、あるいは2つの設計案を比べてみたいとき**、過去のユーザーメッセージを旧ChatGPTのように編集して別ブランチへきれいに分岐できます。`< 1 / 2 >` でいつでもバージョン間を行き来でき、以前の結果はもちろん入力欄に残した下書きまでそのまま守られます。

<p align="center">
  <img src="../assets/branching.png" alt="Flectenの対話分岐画面: タスク 'Use Redis sessions for cart caching.' に対しブランチ2/2へ編集 ('Keep cart state stateless in signed cookies instead - no Redis dependency.') し、エージェントが164 msで署名付きステートレスCookieへ切り替えた旨と/undo待機中を返信している様子。" width="800">
</p>

---

### ファイルだけでなく、ターミナルコマンドまで巻き戻せる

<img src="../assets/readme/twin-pleading.png" align="right" width="125" alt="ウルウルした目と一粒の涙でお願いするTwinの3Dレンダー。危険なコマンドを巻き戻す直前を表現">

**たいていのコーディングエージェントが戻せるのは、自前のファイル編集ツールで変えた箇所だけです。一度ターミナルコマンドがパッケージを入れ、ジェネレータを回し、20ファイルを整形し、フォルダを動かしてしまったら、後始末は人間任せになります。** FlectenはGitに一切依存せず、**ファイル編集とシェルコマンドの両方**によるワークスペース変化を追跡します。

シャドウスナップショットがコマンドのディスク変更をそのまま記録するため、Gitコミットも汚れたブランチ管理も不要。`/undo` や `/redo` を打てばステップ全体が丸ごときれいに巻き戻り、ウォームキャッシュのおかげで時間移動も一瞬です。

<br clear="all">

<p align="center">
  <picture>
    <source media="(prefers-color-scheme: dark)" srcset="../assets/readme/flow-timemachine-en-dark.svg">
    <source media="(prefers-color-scheme: light)" srcset="../assets/readme/flow-timemachine-en-light.svg">
    <img src="../assets/readme/flow-timemachine-en-dark.svg" alt="2パネル構成のタイムマシン図: 左パネル 対話分岐 (旧ChatGPT風) はv1 'Use Redis cart' とv2 'Stateless cookie cart' を2/2で切り替えつつ下書きを保護。右パネル ファイル＋コマンドUndo (Git不要) はEdit file、Run bash cmd、Patch 3 filesを/undoで一括巻き戻しし、ホットスナップショットキャッシュで即復元する。" width="840">
  </picture>
</p>

<details>
<summary>図のテキスト版: 対話分岐とファイル＋コマンドの巻き戻し</summary>

```text
対話分岐 (旧ChatGPT風)                          ファイル＋コマンドのUNDO (Git不要)
  v1 · Use Redis cart                             [Edit file] -> [Run bash cmd] -> [Patch 3 files]
  v2 · Stateless cookie cart  < 2 / 2 >           /undo がファイル編集もシェル副作用も一括巻き戻し
  いつでも分岐切替、未送信の下書きも保護          ホットスナップショットキャッシュで即座に復元
```

</details>

---

### ワンクリックで開く本格内蔵IDE

> **チャットからコード、差分、ターミナルへ1クリック。もうAlt+Tabを行き来しない。**

たった3行直したり差分を確認するためだけに別エディタへ切り替える必要はありません。上部中央の **IDE**（またはインタラクティブHTML回答内の任意のリンク）をクリックすれば、高速なファイルツリー、シンタックスエディタ、エージェントの全変更に対するインライン分割差分、行レビューコメント、ライブターミナル、そして右側にドッキングされたエージェント会話が一画面に揃います。

<p align="center">
  <img src="../assets/ide.png" alt="Flecten内蔵IDEのスクリーンショット: 上部Agent/IDE切替付きの3ペイン構成。左にファイルエクスプローラ (atlas/src/checkout/api.tsとGuestFlow.tsx)、中央にCtrl+P対応のTypeScript JSXエディタ (17行10列)、右にチェックアウト監査のインタラクティブHTMLカードとチャット入力欄をドッキング表示。" width="860">
</p>

<br>

<p align="center">
  <picture>
    <source media="(prefers-color-scheme: dark)" srcset="../assets/readme/strip-deep-en-dark.svg">
    <source media="(prefers-color-scheme: light)" srcset="../assets/readme/strip-deep-en-light.svg">
    <img src="../assets/readme/strip-deep-en-dark.svg" alt="セクションバナー: 内部の仕組み - ホットモジュール、検証済みメモリ、スラング辞書" width="840">
  </picture>
</p>

## 内部の仕組み

### UI丸ごと変えられるホットロードモジュール

> **アプリを再起動せずに、新しいツールもフックも独自UIもその場で差し込める。**

独自ツール、ライフサイクルフック、自動レビュー工程、あるいはデスクトップ操作（スクリーンショット取得、マウス操作、キーボード入力を備える `Computer Use`）が欲しいときも、モジュールをFlectenに入れて実行時にONにするだけ。再起動は不要で、プロンプトキャッシュも壊れません。モジュールから**カスタムUI全体**を差し替えることもできるため、フォークを抱えずにFlecten自身をチーム仕様へ作り替えられます。

---

### 引用で裏付けされた誠実なメモリ（創作ゼロ）

> **一度直せば、このプロジェクトの次のチャットから本当に覚えている。裏で勝手な設定を捏造するボットはいない。**

一般的な「AIメモリ」はチャット終了ごとに裏で要約ボットを走らせるため、少しずつ妄想ルールが混ざり、先週の好みを平気で裏切ります。Flectenは真逆の設計を採っています:

- **裏で勝手に書くメモリボットはゼロ:** メモリへ書き込むのはメインエージェントのみ。あなたが明示的に頼んだか、継続的な方針を示したときだけ記録し、雑談から推測して捏造しません。
- **バイト単位で検証する原文引用:** 保存されるすべての事実には、今回または過去のセッションであなたが実際に打った原文の一致が必要です。自分の言葉で裏付けられない記憶は、保存層がその場で却下します。
- **ルール腐敗を防ぐクリーンな上書き:** DB、テストフレームワーク、フォーマット方針を変えたら、矛盾する古いルールを延々と積み上げず新しい項目へきれいに置き換えます。
- **シークレット遮断と完全な透明性:** APIキー、トークン、認証情報は永続化前に検出してブロック。保存されたルールは設定画面で人間がそのまま読み、検索し、いつでも編集・削除できます。

---

### 遅延0 msのスラング＆配列ミス補正辞書

> **速く打つ、スラングを使う、キーボード配列を間違える。トークンを1つも消費する前に0 msで直す。**

開発者は `fix auth flow` や `make it pop` のような短い言い回しを投げますし、配列切替を忘れて `ghbdtn` や `rfr ltkf?` を送ることもあります。Flectenには英語・ロシア語・ウクライナ語の開発スラングを収めた**114語の組み込みエンジニア辞書**と、キーボード配列ミス (`EN <-> RU/UK`) をAPI送信前に **0 ms** で直す機構が標準搭載されています。チームの社内略語やプロジェクト固有の用語も並べて登録できるため、余計な説明ターンを使わずに1回目で意図が通じます。

---

## 他のハーネスで気に入っている機能（もちろん全部入り）

当たり前の機能に長文の宣伝はいりません。チェックリストだけで十分です:

| | | | |
| :--- | :--- | :--- | :--- |
| **MCP** (`stdio`, `HTTP`, `OAuth`) | **Skills** | **ライフサイクルフック** | **並列サブエージェント** |
| **アクセスモード＆権限ルール** | **OSサンドボックス** (`bwrap` / `Seatbelt` / Win) | **LSPシンボル＆診断** | **Git差分＆PRコンテキスト** |
| **画像＆Vision入力** | **音声入力** (Whisper / Groq) | **ライブ背景翻訳** | **Computer Use** |
| **バックグラウンドジョブ＆端末** | **Web検索＆取得** | **カスタムSlashコマンド** | **インライン `@file` メンション** |
| **推論エフォート段階設定** | **トークン＆USD予算管理** | **セッション検索＆エクスポート** | **メッセージキュー＆途中指示** |
| **マルチプロジェクト切替** | **モジュールマーケットプレイス** | **7言語UI対応** | **署名付き差分自動アップデート** |

---

## 自己修復エラーハンドリング

> **APIが揺らいでも、作業を途中で落とさず裏で静かに立て直す。**

プロバイダは詰まり、JSONの途中でストリームを切り、レート制限を回し、出力上限にぶつかります。Flectenはそうした揺らぎをバックグラウンドで静かに吸収します:

- **自動ストリーム復旧:** 空応答、途中で切れた引数、推論のみの切断を検知し、タスクを途中で壊す代わりにバックオフ付きでクリーンに再試行します。
- **適応型フェイルオーバーとクールダウン:** 障害やレート制限時はフォールバックモデルへ順次切り替え、不調なエンドポイントを自動で隔離。予算カウンタは正常ターンだけでリセットされます。
- **自己修復パッチ適用:** あいまい行マッチングにより、ちょっとした空白やインデントのズレを自動で吸収し、些細な差でパッチ全体を弾きません。
- **コンテキストウィンドウ保護:** 巨大ファイル、バイナリダンプ、肥大化したツール出力を各境界できれいに制限し、暴走ログ1本でコンテキストが溢れるのを防ぎます。

---

## クイックスタート

### 方法1: デスクトップアプリをインストール（推奨）

お使いのOS向けインストーラを [GitHub Releases](https://github.com/AnnenkovLabs/flecten/releases) からダウンロードしてください:
- **Windows:** `.exe` インストーラ
- **Linux:** `.AppImage` または `.deb`
- **macOS:** `.dmg`

### 方法2: ソースから実行・ビルド

**[Bun](https://bun.sh) 1.4.4+** が必要です:

```bash
git clone https://github.com/AnnenkovLabs/flecten.git
cd flecten
bun install
bun run app:dev
```

<details>
<summary>Liquid Harness からの移行ですか？</summary>

既存の `~/.liquidharness`、`.liquidharness/`、`liquid.config.json` は初回起動時に自動検出され、安全に `.flecten/` と `flecten.config.json` へ移行されます。

</details>

---

## ドキュメント

| ガイド | 内容 |
| :--- | :--- |
| [Twin](../TWIN.md) | 3D美意識クローン、10ツール履歴インポート、バックグラウンド監視と割り込み |
| [TalkerとWorker](../TALKER-WORKER.md) | デュアルエージェント分離、ライブ軌道修正、フェーズ承認 |
| [メモリ](../MEMORY.md) | 引用検証付きの永続メモリとシークレット保護 |
| [辞書](../DICTIONARY.md) | 遅延ゼロのスラング・用語集とキーボード配列修復 |
| [モジュール](../MODULES.md) | ホットロードプラグイン、カスタムツール、UI丸ごと差し替え |
| [Computer Use](../COMPUTER-USE.md) | 画面・マウス・キーボード自動化モジュール |
| [音声](../VOICE.md) | ローカルWhisperとGroqによるプッシュ・トゥ・トーク音声入力 |
| [プロバイダ保護](../PROVIDER-PROTECTION.md) | 適応型セーフティとエンドポイントのクールダウン規則 |
| [アーキテクチャ](../ARCHITECTURE.md) | システム境界、レイヤー構成、セキュリティモデル |

<div align="center">

<br>

<img src="../assets/readme/twin-ready.png" width="54" alt="にこやかに待機する3DキャラクターTwinのレンダー">

ライセンス **[AGPL-3.0](../../LICENSE)** · 開発 [AnnenkovLabs](https://github.com/AnnenkovLabs/flecten) · [変更履歴](../../CHANGELOG.md)

</div>

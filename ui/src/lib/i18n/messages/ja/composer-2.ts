// Plain interface copy. Keep runtime values as numeric parts.
export default {
  "Could not save your draft. Keep this window open and free up storage, then try again.":
    "下書きを保存できませんでした。このウィンドウを開いたまま空き容量を確保し、もう一度お試しください。",
  "Stop voice input": "音声入力を停止",
  "Agent actions": "エージェントの操作",
  "Waiting for the current step to finish. Click again to stop immediately":
    "現在のステップが完了するのを待っています。もう一度押すとすぐに中断します",
  "Stop after the current response or command": "現在の回答またはコマンドの完了後に停止",
  "Queue: send when the current run finishes": "キュー: 現在の実行が完了してから送信",
  "Guide now: send at the next safe point": "軌道修正: 実行を止めずに現在のツール完了後に渡す",
  "Stopping after the current step. Click again to stop it immediately.":
    "現在のステップが完了したら停止します。もう一度押すとすぐに中断します。",
  "Message is too long (maximum {0} characters).": [
    "メッセージが長すぎます（最大 ",
    0,
    " 文字）。",
  ],
  "Too many image references. Keep at most {0} in this message.": [
    "画像の参照が多すぎます。このメッセージ内の参照は",
    0,
    "件以下にしてください。",
  ],
  "Invalid image reference. Remove it and attach the image again.":
    "画像の参照が無効です。削除して画像を添付し直してください。",
  "Clipboard image format is not supported.": "クリップボードの画像形式はサポートされていません。",
  Difficulty: "難易度",
  "The usual way of working": "いつもどおりの進め方",
  "Digs down to the real cause and fixes it there": "本当の原因を突き止め、そこから直します",
  "Shortest path to a correct result, no extra steps":
    "余計な手順を省き、最短で正しい結果に到達します",
  "Adds its own small touches that make the result feel polished":
    "仕上がりを高める小さな工夫を自分で考えて加えます",
  "Builds it, then tries hard to break it and fixes what fails":
    "作ったあと本気で壊しにかかり、壊れた箇所を直します",
  "Keeps going while the result can still get noticeably better":
    "結果が目に見えて良くなる限り続けます",
  "{0} tokens": [0, " トークン"],
  "Time and spend so far": "これまでの時間と費用",
  "Fresh look": "新しい視点",
  "A fresh look found the result unfinished": "新しい視点では、まだ完成していないと判断されました",
  "The fresh look did not take place": "新しい視点での確認は行われませんでした",
  "The recording is kept.": "録音は保存されています。",
  "Discard recording": "録音を破棄",
} as const;

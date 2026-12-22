// Compaction row and context meter. Keep runtime values as numeric parts.
export default {
  "Will compact before the next step": "次のステップの前に圧縮します",
  "Compacting the chat": "チャットを圧縮しています",
  "Compacting…": "圧縮中…",
  "Chat compacted": "チャットを圧縮しました",
  "Could not compact the chat": "チャットを圧縮できませんでした",
  "Compaction stopped. The history is unchanged": "圧縮を停止しました。履歴は変わっていません",
  "Compaction was interrupted. The history is unchanged":
    "圧縮が中断されました。履歴は変わっていません",
  "The chat got too long for the model": "モデルに対してチャットが長くなりすぎました",
  "The agent asked for it": "エージェントの要求です",
  "Focus: {0}": ["重点: ", 0],
  "You can still read the messages above. The agent now works from this summary and the latest messages.":
    "上のメッセージは引き続き読めます。エージェントは今後、この要約と直近のメッセージをもとに作業します。",
  "The summary model failed, so a simpler summary was made.":
    "要約モデルが失敗したため、簡易な要約を作成しました。",
  "The chat is still short": "チャットはまだ短いです",
  "The summary would not have been shorter": "要約しても短くなりませんでした",
  "The model could not write the summary": "モデルが要約を作成できませんでした",
  "Summaries failed several times in a row": "要約が何度も続けて失敗しました",
  "The model's context window is too small": "モデルのコンテキストウィンドウが小さすぎます",
  "A hook blocked it": "フックによりブロックされました",
  "Older tool output was cut instead of summarized": "要約の代わりに古いツール出力を切り詰めました",
  "Try again": "再試行",
  "It compacts on its own when the chat gets too long for the model.":
    "チャットがモデルに対して長くなりすぎると自動的に圧縮されます。",
} as const;

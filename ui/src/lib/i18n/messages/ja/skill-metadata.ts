export default {
  "Not now": "後で",
  "Help agents find the right skill": "エージェントが適切なスキルを見つけられるようにする",
  "Flecten can describe when each of your skills helps and how it differs from similar ones, so the right one reaches the agent by itself. It usually takes about two minutes.":
    "各スキルが役立つ場面と、似たスキルとの違いを Flecten が記述し、適切なスキルが自動でエージェントに届くようにします。通常は約 2 分で完了します。",
  "Skills without metadata: {0}. Their text is sent to the model you choose.": [
    "メタデータのないスキル: ",
    0,
    "。スキルの本文は選択したモデルに送信されます。",
  ],
  "Write metadata": "メタデータを作成",
  "Write again": "作り直す",
  "Writing skill metadata": "スキルのメタデータを作成中",
  "You can close this window and keep working.": "このウィンドウを閉じて作業を続けられます。",
  "{0} of {1} skills": ["スキル ", 0, " / ", 1, ""],
  "Skill metadata is ready": "スキルのメタデータが完成しました",
  "Agents now receive matching skills more accurately. New and edited skills will need metadata too.":
    "エージェントに適切なスキルがより正確に届くようになりました。新しいスキルや編集したスキルにもメタデータが必要です。",
  "Some skill metadata was not written": "一部のスキルのメタデータを作成できませんでした",
  "Not written: {0}": ["未作成: ", 0, ""],
  "Used {0} tokens": ["使用トークン: ", 0, ""],
  "Metadata model": "メタデータ用モデル",
  "Skills added to the context": "スキルをコンテキストに追加しました",
  "Automatic skill selection": "スキルの自動選択",
  "Pick skills in the background": "バックグラウンドでスキルを選ぶ",
  "When you send a message, a separate request picks matching skills and adds them to the agent's context. The chat's cache is not affected.":
    "メッセージを送信すると、別のリクエストが適切なスキルを選び、エージェントのコンテキストに追加します。チャットのキャッシュには影響しません。",
  "Skill selection model": "スキル選択モデル",
  "Use the fast chat model": "高速なチャットモデルを使用",
  "Skill metadata": "スキルのメタデータ",
  "Ready: {0}. Without metadata: {1}. Agents see when to use a skill instead of its description; skill files do not change.":
    [
      "完了: ",
      0,
      "。メタデータなし: ",
      1,
      "。エージェントには説明の代わりに使うべき場面が表示されます。スキルのファイルは変更されません。",
    ],
} as const;

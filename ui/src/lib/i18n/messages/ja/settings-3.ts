// Plain interface copy. Keep runtime values as numeric parts.
export default {
  "Speech recognition provider": "音声認識プロバイダー",
  "Audio is sent to the selected provider.":
    "OpenAI 互換の /audio/transcriptions エンドポイントが必要です。",
  "Current provider": "現在のプロバイダー",
  "Speech recognition model": "音声認識モデル",
  "Speech language": "音声の言語",
  "On this computer": "このコンピューター上",
  "{0}: from your system and keyboard layouts": [0, ": システムとキーボード配列から判定"],
  "Flecten will check this computer and recommend a model. The recognition engine takes about 23 MB.":
    "Flecten がこのコンピューターを確認し、モデルをおすすめします。認識エンジンのサイズは約 23 MB です。",
  "Pick a model": "モデルを選ぶ",
  "Recommended model": "おすすめ",
  "{0}% errors in your languages": ["お使いの言語での誤り ", 0, "%"],
  "Errors: share of wrong words on the public FLEURS recordings.":
    "誤り: 公開音声データ FLEURS で認識を間違えた単語の割合。",
  "Doesn't know: {0}": ["非対応: ", 0],
  "Slow on this computer": "このコンピューターでは低速",
  "Not enough memory": "メモリ不足",
  Download: "ダウンロード",
  "Download {0}": [0, " をダウンロード"],
  Downloaded: "ダウンロード済み",
  "Download paused. It continues from the same place.":
    "ダウンロードを一時停止しました。同じ位置から再開します。",
  "Preparing the model…": "モデルを準備中…",
  "Installing the engine…": "エンジンをインストール中…",
  "Checking this computer…": "このコンピューターを確認中…",
  "Could not get the engine status.": "エンジンの状態を取得できませんでした。",
  "Could not set up the local engine.": "ローカルエンジンを準備できませんでした。",
  "Choose folders to load skills from. Your selection is saved in the current configuration.":
    "SKILL.md パッケージを検索するフォルダを選択します。",
  "Takes effect after saving, with no restart needed. Active tasks use the new set on their next run.":
    "保存後、次の実行から反映されます。",
  "All sources are disabled. No skills will be loaded after saving.":
    "すべての読み込み元が無効です。保存すると、スキルは読み込まれなくなります。",
  "The saved set of skills is shown below. Save your changes to update the list.":
    "以下は保存済みのスキル一覧です。変更を保存すると一覧が更新されます。",
  "Loaded skills": "読み込み済みのスキル",
  "Reload skills": "スキルを再読み込み",
  "Source: {0}. Trust: {1}.": ["読み込み元: ", 0, "。信頼状態: ", 1, "。"],
  "Trust skill": "スキルを信頼",
  "Allow instructions to be loaded. Tool restrictions still apply.":
    "指示の読み込みを許可します。ツールの制限は維持されます。",
  "Trust skill {0}": ["スキル「", 0, "」を信頼"],
  "No additional files.": "追加のファイルはありません。",
  " (showing the start of the file)": "（ファイルの冒頭のみ表示）",
  "Close preview": "プレビューを閉じる",
  "No skills.": "スキルはありません。",
  "Skill issues: {0}": ["スキルの問題: ", 0],
  "Request from server {0}": ["サーバーからのリクエスト: ", 0],
  "Authorization for {0}": ["認証: ", 0],
  "The server is asking to open a page. Check the address before opening it.":
    "サーバーがページを開くよう求めています。開く前にアドレスを確認してください。",
  "Open page": "ページを開く",
  Select: "選択してください",
  "Allow MCP server authorization in the browser?":
    "ブラウザーでのMCPサーバーの認証を許可しますか？",
  "Requested permissions: {0}. Tokens will be saved in secure storage.": [
    "要求された権限: ",
    0,
    "。トークンは安全なストレージに保存されます。",
  ],
  Send: "送信",
  "Allow and open": "許可して開く",
  "Arguments, one per line": "引数（1行に1つ）",
  Disabled: "無効",
  "Not connected": "未接続",
  Authorization: "認証",
  "No entries.": "記録はありません。",
  "Add server": "サーバーを追加",
  "Attach resource: {0}": ["リソースを添付：", 0],
  "Prompt: {0}": ["プロンプト：", 0],
  "Add to message": "メッセージに追加",
  "Context added to the message draft. Close settings to review and send it.":
    "メッセージの下書きにコンテキストを追加しました。設定を閉じて、内容を確認してから送信してください。",
  Tool: "ツール",
  "Spoken answers": "回答の読み上げ",
  "Speech synthesis": "音声合成",
  "Speech synthesis provider": "音声合成プロバイダー",
  "The reply text is sent to the selected provider.":
    "回答のテキストは選択したプロバイダーに送信されます。",
  "Speech synthesis model": "音声合成モデル",
  Voice: "声",
  "Female {0}": ["女性 ", 0, ""],
  "Male {0}": ["男性 ", 0, ""],
  "Voice engine": "音声エンジン",
  "Speaking speed": "話す速さ",
  "Specify a voice.": "声を指定してください。",
  "The install downloads about 400 MB. After that, speech is made on this computer.":
    "インストール時に約400 MBをダウンロードします。以降、音声はこのコンピューターで生成されます。",
} as const;

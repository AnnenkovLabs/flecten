// Plain interface copy. Keep runtime values as numeric parts.
export default {
  "Speech recognition provider": "音声認識プロバイダー",
  "Audio is sent to the selected provider.":
    "OpenAI 互換の /audio/transcriptions エンドポイントが必要です。",
  "Current provider": "現在のプロバイダー",
  "Speech recognition model": "音声認識モデル",
  "Speech language": "音声の言語",
  Russian: "ロシア語",
  Ukrainian: "ウクライナ語",
  "Installing the engine and downloading the model. This may take a few minutes…":
    "エンジンのインストールとモデルのダウンロード中です。数分かかる場合があります…",
  "Checking the local installation…": "ローカルのインストール状況を確認中…",
  "Could not get the engine status.": "エンジンの状態を取得できませんでした。",
  "Could not set up the local engine.": "ローカルエンジンを準備できませんでした。",
  "Installation canceled. Downloaded models are kept.":
    "インストールをキャンセルしました。ダウンロード済みのモデルは保持されます。",
  "Local model": "ローカルモデル",
  "Local faster-whisper model": "faster-whisperのローカルモデル",
  Processing: "処理デバイス",
  "Speech recognition processing": "音声認識の処理デバイス",
  CPU: "CPU",
  "NVIDIA GPU": "NVIDIA GPU",
  "Vosk language and model": "Voskの言語とモデル",
  "Local Vosk model": "Voskのローカルモデル",
  "After installation, audio is processed on this computer.":
    "セットアップ後はオフラインで動作し、音声は外部に送信されません。",
  "Check installation": "インストール状況を確認",
  "Install engine and model": "エンジンとモデルをインストール",
  "NVIDIA requires CUDA 12 and cuDNN 9.": "NVIDIA GPUにはCUDA 12とcuDNN 9が必要です。",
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
} as const;

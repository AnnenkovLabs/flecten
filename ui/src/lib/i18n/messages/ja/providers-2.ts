// Plain interface copy. Keep runtime values as numeric parts.
export default {
  Never: "しない",
  On: "有効",
  Off: "無効",
  Keep: "保持する",
  Clear: "消去する",
  "Hide from selection": "選択肢に表示しない",
  Capabilities: "機能",
  Test: "動作確認",
  "Tested: {0}": ["確認済み：", 0],
  text: "テキスト",
  tools: "ツール",
  reasoning: "推論",
  "not tested": "未確認",
  "Testing…": "確認中…",
  "Text {0}, tools {1}, reasoning {2}.": ["テキスト：", 0, "、ツール：", 1, "、推論：", 2, "。"],
  "Add provider": "プロバイダーを追加",
  "Choose a service from the catalog or connect your own server.":
    "カタログからサービスを選ぶか、独自のサーバーに接続してください。",
  "How to add": "追加方法",
  "From catalog": "カタログから",
  "Custom server": "独自のサーバー",
  "Search the provider catalog": "カタログ内のプロバイダーを検索",
  "Loading model catalog…": "モデルカタログを読み込み中…",
  "No results found.": "見つかりませんでした。",
  "Change your search or switch to the “Custom server” tab.":
    "検索内容を変えるか、「独自のサーバー」タブに切り替えてください。",
  "API URL": "APIアドレス",
  "Base URL, usually ending in /v1.": "ベースアドレスです。通常は /v1 で終わります。",
  "API key": "APIキー",
  "optional for a local server": "ローカルサーバーでは省略可",
  "Scanning API…": "APIを確認中…",
  "Connect and find models": "接続してモデルを検索",
  "Check connection before adding": "追加前に接続を確認する",
  "Turn off if your provider blocks checks. Add models manually after adding the provider.":
    "プロバイダーが接続確認をブロックする場合はオフにしてください。追加後にモデルを手動で追加してください。",
  "Add without checking": "確認せずに追加",
  "The app will get the model list from the API and fill in context limits and capabilities from the catalog.":
    "APIからモデル一覧を取得し、カタログからコンテキストと対応機能の情報を補います。",
  "Provider added without checking. Add models manually in the Models tab.":
    "接続を確認せずにプロバイダーを追加しました。「モデル」タブでモデルを手動で追加してください。",
  "Auto-filled from the model catalog. Override when a proxy or custom endpoint differs.":
    "モデルカタログから自動入力されます。プロキシや独自サーバーで仕様が異なる場合に変更してください。",
} as const;

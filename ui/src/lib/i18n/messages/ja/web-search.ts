export default {
  "AI answer": "AI 回答",
  "AI search": "AI 検索",
  "API key for {0}": [0, " の API キー"],
  "Active search provider": "有効な検索プロバイダー",
  Agentic: "エージェント",
  "Any ready": "利用可能なもの",
  Basic: "ベーシック",
  "Built-in": "内蔵",
  "Choose between a cited answer or raw search source links.":
    "出典付き回答と検索ソースリンク一覧のいずれかを選びます。",
  "Classic web search": "通常の Web 検索",
  Configure: "設定",
  Deep: "詳細",
  "Deep search": "詳細検索",
  "Default depth when the agent does not override depth per query.":
    "エージェントがクエリごとに指定しない場合の既定の検索深度。",
  "Default number of results returned by {0} when the agent omits maxResults.": [
    "エージェントが maxResults を省略したときに ",
    0,
    " が返す既定の件数。",
  ],
  "Default results": "デフォルト結果数",
  "Delete the saved key for “{0}”?": ["「", 0, "」の保存済みキーを削除しますか？"],
  "Domain filters": "ドメインフィルター",
  Engines: "エンジン",
  "Env key": "環境変数",
  "Extra snippets": "追加スニペット",
  Fallback: "フォールバック",
  Fast: "高速",
  Freshness: "期間",
  "HTTP method": "HTTP メソッド",
  "Include AI answer": "AI 要約を含める",
  "Include Tavily's synthesized answer alongside source links.":
    "ソースリンクに加えて Tavily の統合回答を含めます。",
  "Include answer box": "アンサーボックスを含める",
  "Include featured answer boxes from search results when present.":
    "検索結果に強調スニペットの回答ボックスがある場合に一緒に返します。",
  "Include page Markdown": "ページの Markdown を含める",
  "Include page text": "ページの全文を含める",
  "Increase maximum excerpt length per result for deeper reading.":
    "深い読み取りのために結果ごとの最大抜粋長を増やします。",
  "Kagi mode": "Kagi モード",
  "Longer excerpts": "長めの抜粋",
  "Maximum wait per search request before fallback.":
    "フォールバックするまでの検索リクエストの最大待機時間。",
  "Model providers": "モデル",
  Moderate: "標準",
  "New key": "新しいキー",
  "No key needed": "キー不要",
  "Not configured": "未設定",
  "One-shot": "ワンショット",
  "One-shot runs a single fast pass; Agentic performs multi-step retrieval.":
    "ワンショットは高速な単発検索、エージェントは複数ステップの検索を行います。",
  "Optional comma-separated engine names enabled on this SearXNG instance.":
    "この SearXNG インスタンスで有効にするエンジン名（任意、カンマ区切り）。",
  "Optional key": "任意キー",
  "Optional key. Works without a key or with a higher-rate key.":
    "キーは任意です。キーなしでも動作し、指定すると上限が上がります。",
  "Output mode": "出力モード",
  "Page excerpts": "ページ抜粋",
  "Parallel mode": "Parallel モード",
  "Perplexity mode": "Perplexity モード",
  Proprietary: "独自データ",
  "Provider options": "プロバイダー設定",
  "Provider type": "プロバイダー種別",
  "Query parameter": "クエリパラメーター",
  Reliability: "信頼性",
  "Request additional surrounding snippets from each page.":
    "各ページから前後の追加スニペットを取得します。",
  "Request full extracted page text instead of short highlights.":
    "短いハイライトではなく抽出したページ本文全体を取得します。",
  "Restrict Valyu results to the open web, proprietary corpora, or both.":
    "Valyu の検索対象をオープン Web、独自データ、または両方に制限します。",
  "Retrieval strategy used by Exa for queries on this backend.":
    "Exa がこのバックエンドでクエリを実行する際の検索戦略。",
  "Return page body excerpts formatted as Markdown alongside links.":
    "リンクと合わせて Markdown 形式の本文抜粋を返します。",
  "Safe search": "セーフサーチ",
  "Safe search filtering sent to {0}.": [0, " に送信するセーフサーチ設定。"],
  "Search API": "Search API",
  "Search API returns ranked web links; Sonar AI synthesizes an answer.":
    "Search API は Web リンクを返し、Sonar AI は統合回答を生成します。",
  "Search depth": "検索深度",
  "Search engine": "検索エンジン",
  "Search engine ID (cx)": "検索エンジン ID (cx)",
  "Search mode": "検索モード",
  "Search options": "検索オプション",
  "Search provider sections": "検索プロバイダーセクション",
  "Search results": "検索結果",
  "Search timeout": "検索タイムアウト",
  "Search web providers": "検索プロバイダーを検索",
  "Sonar AI": "Sonar AI",
  "Sonar model used when Sonar AI mode is selected.":
    "Sonar AI モード選択時に使用する Sonar モデル。",
  "Source scope": "ソース範囲",
  "Sourced answer": "出典付き回答",
  Standard: "標準",
  Strict: "厳格",
  "Test query, e.g. latest TypeScript release": "テストクエリ（例: latest TypeScript release）",
  "Test search": "検索テスト",
  "Test search query": "テスト検索クエリ",
  "Upstream engine queried through SerpApi.": "SerpApi 経由で照会する検索エンジン。",
  "Used by web_search across chats. Freshness, region, and domain filters are chosen automatically by the agent.":
    "チャット全体で web_search が使用します。期間・地域・ドメイン制限はエージェントが自動判断します。",
  Web: "Web",
  "Web search": "Web 検索",
  "Web search returns ranked links; FastGPT returns a synthesized summary.":
    "Web 検索はリンクを返し、FastGPT は統合サマリーを返します。",
  "Web search settings": "Web 検索設定",
  "Where to route search if the active provider fails or lacks credentials.":
    "有効なプロバイダーが失敗または認証情報不足のときのフォールバック先。",
} as const;

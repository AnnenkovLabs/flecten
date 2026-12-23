// Plain interface copy. Keep runtime values as numeric parts.
export default {
  "This project is already open in another Flecten window. Close it and send the message again, or open a different project.":
    "このプロジェクトは別のFlectenウィンドウで開かれています。そのウィンドウを閉じてメッセージを再送信するか、別のプロジェクトを開いてください。",
  "The core returned an invalid response.": "エージェントプロセスから無効な応答が返されました。",
  "The provider is not configured. Open Settings and check the key.":
    "プロバイダーが設定されていません。設定を開いてキーを確認してください。",
  "Connection to the core was lost. Start the task again.":
    "エージェントプロセスとの接続が切れました。「続行」をクリックしてください。",
  "The core is only available in the app.": "Flecten デスクトップアプリが必要です。",
  "The provider reached its limit.": "プロバイダーの利用上限に達しました。",
  "The provider rate-limited requests.": "プロバイダーによりリクエスト頻度が制限されました。",
  "The subscription's 5-hour limit has been reached.":
    "サブスクリプションの5時間あたりの利用上限に達しました。",
  "The subscription's weekly limit has been reached.":
    "サブスクリプションの週間利用上限に達しました。",
  "Your provider account has run out of funds. Add funds or use a different key.":
    "プロバイダーのアカウント残高がなくなりました。チャージするか、キーを変更してください。",
  "at {0}": [0, "に"],
  "{0} at {1}": [0, " ", 1, "に"],
  "{0} Resets {1}.": [0, " リセット：", 1, "。"],
  "The run stopped with an error. See the reason below.":
    "エラーにより実行が停止しました。原因は以下のとおりです。",
  "Rate limit": "リクエスト上限",
  "5-hour limit": "5時間の利用上限",
  "Weekly limit": "週間利用上限",
  "No connection to provider": "プロバイダーに接続できません",
  "Provider error": "プロバイダーのエラー",
  "Compacting context and retrying": "コンテキストを圧縮して再試行中",
  "Retrying request": "リクエストを再試行中",
  "the primary model hit its rate limit": "メインモデルのリクエスト上限に達しました",
  "the primary model ran out of quota": "メインモデルの利用枠を使い切りました",
  "the primary model's provider returned an error":
    "メインモデルのプロバイダーがエラーを返しました",
  "no connection to the primary model": "メインモデルに接続できません",
  "the primary model did not respond in time": "メインモデルの応答がタイムアウトしました",
  "the proxy blocked the request to the primary model":
    "プロキシがメインモデルへのリクエストをブロックしました",
  "the primary model failed recently, so the request went straight to the next model":
    "メインモデルで最近エラーが発生したため、次のモデルに直接リクエストしました",
  "the primary model did not respond": "メインモデルから応答がありませんでした",
  "sending again": "再送信中",
  "retrying in {0} s": [0, "秒後に再試行"],
  "resuming automatically in {0} min, {1}": [0, "分後に自動で再開、", 1],
  "resuming automatically {0}": [0, "に自動で再開"],
  "The task is still running. Stop it first": "タスクはまだ実行中です。先に停止してください",
  "Task moved to trash": "タスクをゴミ箱に移動しました",
  "The server did not return a new task": "新しいタスクを作成できませんでした",
  "Task copied": "タスクをコピーしました",
  project: "プロジェクト",
  you: "あなた",
  "Could not open task: {0}": ["タスクを開けませんでした：", 0],
  "Message was not queued: {0}": ["メッセージをキューに追加できませんでした：", 0],
  "The core is only available in the app. Open the Electron window.":
    "Flecten デスクトップアプリが必要です。",
  "Could not stop: {0}": ["停止できませんでした：", 0],
  task: "タスク",
  "Could not open the task. Select it again. {0}": [
    "タスクを開けませんでした。もう一度選択してください。",
    0,
  ],
  "“{0}” is waiting for permission: {1}": ["「", 0, "」が許可を待っています：", 1],
  "“{0}”: background command finished": ["「", 0, "」：バックグラウンドコマンドが終了しました"],
  "The core cannot start. Check Settings and restart the app.":
    "エージェントプロセスを起動できません。設定を確認して Flecten を再起動してください。",
  "The core stopped during the run. Restarting":
    "実行中にエージェントプロセスが終了しました。再起動中…",
  "Restarting core": "エージェントを再起動中…",
  ", waiting for you: {0}": ["、操作待ち：", 0],
  "Resuming interrupted tasks: {0}{1}": ["中断したタスクを再開中：", 0, 1],
  "Interrupted tasks: {0}. Open a task and click Continue": [
    "中断したタスク：",
    0,
    "件。タスクを開いて「続行」を押してください",
  ],
  "Collapse calls": "呼び出しを折りたたむ",
  "Show each call": "各呼び出しを表示",
  "Hide details": "詳細を非表示",
  "Show details": "詳細を表示",
  "Cancel call: the process will stop and the model will be notified of the cancellation":
    "このツール呼び出しと子プロセスを停止",
  "Cancel: {0}": ["キャンセル: ", 0],
  action: "件の操作",
  actions: "件の操作",
  thinking: "思考中",
  thought: "思考時間",
  "Hide actions": "操作を非表示",
  "Show actions": "操作を表示",
  Worked: "作業時間",
  "Background commands and run budget": "バックグラウンドコマンドと実行予算",
  "Stop background command {0}": ["バックグラウンドコマンド ", 0, " を停止"],
  "Limit reached": "上限に達しました",
  "Near limit": "上限が近づいています",
  "Scroll down, new messages: {0}": ["下へ移動、新着メッセージ: ", 0, "件"],
  "Scroll to latest message": "一番下の最新メッセージへ",
  "Task progress": "タスクの進行状況",
  "Scroll down": "下へ",
  "Search conversation": "会話内を検索",
  "Previous match": "前の検索結果",
  "Next match": "次の検索結果",
  "Close search": "検索を閉じる",
  times: "回",
  " {0} s": [" ", 0, "秒"],
  "Out of credits": "残高不足",
  "Authentication failed": "認証に失敗しました",
  "Your API key was rejected or is missing. Check the key in Providers.":
    "APIキーが拒否されたか未設定です。プロバイダー設定でキーを確認してください。",
  "Access denied": "アクセスが拒否されました",
  "This key does not have permission for the selected model or endpoint.":
    "このキーには選択したモデルまたはエンドポイントへの権限がありません。",
  "Model not found": "モデルが見つかりません",
  "The provider could not find this model or endpoint. Choose another model in Providers.":
    "プロバイダーでこのモデルまたはエンドポイントが見つかりませんでした。プロバイダー設定で別のモデルを選んでください。",
  "Blocked by safety policy": "安全ポリシーによりブロックされました",
  "The provider's safety filter blocked this request. Rephrase your prompt and try again.":
    "プロバイダーの安全フィルターがこのリクエストをブロックしました。表現を変えて再試行してください。",
  "Context window is full": "コンテキストウィンドウがいっぱいです",
  "The conversation still exceeds the model limit after split compaction. Compact history or start a new task.":
    "分割圧縮後も会話がモデルの上限を超えています。履歴を圧縮するか新しいタスクを開始してください。",
  "Invalid request": "無効なリクエスト",
  "The provider rejected the request parameters. Check your model settings or attachments.":
    "プロバイダーがリクエストパラメータを拒否しました。モデル設定や添付ファイルを確認してください。",
  "Usage limit reached": "利用上限に達しました",
  "Open Providers": "プロバイダーを開く",
  "Compact context": "コンテキストを圧縮",
} as const;

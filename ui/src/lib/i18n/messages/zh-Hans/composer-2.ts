// Plain interface copy. Keep runtime values as numeric parts.
export default {
  "Could not save your draft. Keep this window open and free up storage, then try again.":
    "无法保存草稿。请保持此窗口打开，释放存储空间后重试。",
  "Stop voice input": "停止语音输入",
  "Agent actions": "AI 助手操作",
  "Waiting for the current step to finish. Click again to stop immediately":
    "正在等待当前步骤完成。再次点击可立即中断",
  "Stop after the current response or command": "在当前回答或命令完成后停止",
  "Queue: send when the current run finishes": "排队：当前运行结束后发送",
  "Guide now: send at the next safe point": "即时引导：在当前工具调用结束后立即送达，不中断运行",
  "Stopping after the current step. Click again to stop it immediately.":
    "将在当前步骤完成后停止。再次点击将立即中断。",
  "Message is too long (maximum {0} characters).": ["消息过长（最多 ", 0, " 个字符）。"],
  "Too many image references. Keep at most {0} in this message.": [
    "图片引用过多。请将本条消息中的引用数量减少至 ",
    0,
    " 个以内。",
  ],
  "Invalid image reference. Remove it and attach the image again.":
    "图片引用无效。请将其移除后重新附加图片。",
  "Clipboard image format is not supported.": "不支持剪贴板中的图片格式。",
  Difficulty: "难度",
  "The usual way of working": "常规工作方式",
  "Digs down to the real cause and fixes it there": "追查真正的原因，并从根源修复",
  "Shortest path to a correct result, no extra steps": "以最短路径得到正确结果，不做多余步骤",
  "Adds its own small touches that make the result feel polished": "主动加入让成品更精致的小细节",
  "Builds it, then tries hard to break it and fixes what fails":
    "完成后全力尝试弄坏它，并修复出问题的地方",
  "Keeps going while the result can still get noticeably better": "只要结果还能明显变好就继续",
  "{0} tokens": [0, " 个 token"],
  "Time and spend so far": "目前的用时和花费",
  "Fresh look": "全新视角",
  "A fresh look found the result unfinished": "全新视角认为结果尚未完成",
  "The fresh look did not take place": "全新视角检查未能进行",
  "The recording is kept.": "录音已保留。",
  "Discard recording": "丢弃录音",
} as const;

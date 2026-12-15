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
} as const;

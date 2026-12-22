// Compaction row and context meter. Keep runtime values as numeric parts.
export default {
  "Will compact before the next step": "将在下一步之前压缩",
  "Compacting the chat": "正在压缩对话",
  "Compacting…": "正在压缩…",
  "Chat compacted": "对话已压缩",
  "Could not compact the chat": "无法压缩对话",
  "Compaction stopped. The history is unchanged": "已停止压缩，历史记录未改变",
  "Compaction was interrupted. The history is unchanged": "压缩被中断，历史记录未改变",
  "The chat got too long for the model": "对话对模型来说太长了",
  "The agent asked for it": "由智能体发起",
  "Focus: {0}": ["重点：", 0],
  "You can still read the messages above. The agent now works from this summary and the latest messages.":
    "上面的消息仍可阅读。智能体现在依据这份摘要和最近的消息继续工作。",
  "The summary model failed, so a simpler summary was made.":
    "摘要模型失败，因此生成了更简单的摘要。",
  "The chat is still short": "对话还很短",
  "The summary would not have been shorter": "摘要并不会更短",
  "The model could not write the summary": "模型未能写出摘要",
  "Summaries failed several times in a row": "摘要连续多次失败",
  "The model's context window is too small": "模型的上下文窗口太小",
  "A hook blocked it": "被钩子阻止",
  "Older tool output was cut instead of summarized": "未做摘要，而是截去了较早的工具输出",
  "Try again": "重试",
  "It compacts on its own when the chat gets too long for the model.":
    "当对话对模型来说太长时，会自动压缩。",
} as const;

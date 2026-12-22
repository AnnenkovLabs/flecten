// Compaction row and context meter. Keep runtime values as numeric parts.
export default {
  "Will compact before the next step": "Will compact before the next step",
  "Compacting the chat": "Compacting the chat",
  "Compacting…": "Compacting…",
  "Chat compacted": "Chat compacted",
  "Could not compact the chat": "Could not compact the chat",
  "Compaction stopped. The history is unchanged": "Compaction stopped. The history is unchanged",
  "Compaction was interrupted. The history is unchanged":
    "Compaction was interrupted. The history is unchanged",
  "The chat got too long for the model": "The chat got too long for the model",
  "The agent asked for it": "The agent asked for it",
  "Focus: {0}": ["Focus: ", 0],
  "You can still read the messages above. The agent now works from this summary and the latest messages.":
    "You can still read the messages above. The agent now works from this summary and the latest messages.",
  "The summary model failed, so a simpler summary was made.":
    "The summary model failed, so a simpler summary was made.",
  "The chat is still short": "The chat is still short",
  "The summary would not have been shorter": "The summary would not have been shorter",
  "The model could not write the summary": "The model could not write the summary",
  "Summaries failed several times in a row": "Summaries failed several times in a row",
  "The model's context window is too small": "The model's context window is too small",
  "A hook blocked it": "A hook blocked it",
  "Older tool output was cut instead of summarized":
    "Older tool output was cut instead of summarized",
  "Try again": "Try again",
  "It compacts on its own when the chat gets too long for the model.":
    "It compacts on its own when the chat gets too long for the model.",
} as const;

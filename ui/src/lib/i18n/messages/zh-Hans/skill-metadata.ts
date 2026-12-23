export default {
  "Not now": "暂不",
  "Help agents find the right skill": "帮助智能体找到合适的技能",
  "Flecten can describe when each of your skills helps and how it differs from similar ones, so the right one reaches the agent by itself. It usually takes about two minutes.":
    "Flecten 可以描述每个技能适用的场景以及与相似技能的区别，让合适的技能自动送达智能体。通常需要大约两分钟。",
  "Skills without metadata: {0}. Their text is sent to the model you choose.": [
    "缺少元数据的技能：",
    0,
    "。技能文本会发送给您选择的模型。",
  ],
  "Write metadata": "编写元数据",
  "Write again": "重新编写",
  "Writing skill metadata": "正在编写技能元数据",
  "You can close this window and keep working.": "您可以关闭此窗口并继续工作。",
  "{0} of {1} skills": ["技能 ", 0, " / ", 1, ""],
  "Skill metadata is ready": "技能元数据已就绪",
  "Agents now receive matching skills more accurately. New and edited skills will need metadata too.":
    "智能体现在能更准确地获得匹配的技能。新增和修改过的技能也需要元数据。",
  "Some skill metadata was not written": "部分技能元数据未写入",
  "Not written: {0}": ["未写入：", 0, ""],
  "Used {0} tokens": ["已用 token：", 0, ""],
  "Metadata model": "元数据模型",
  "Skills added to the context": "已将技能加入上下文",
  "Automatic skill selection": "自动选择技能",
  "Pick skills in the background": "在后台选择技能",
  "When you send a message, a separate request picks matching skills and adds them to the agent's context. The chat's cache is not affected.":
    "发送消息时，一个独立请求会选出匹配的技能并加入智能体的上下文，不影响对话缓存。",
  "Skill selection model": "技能选择模型",
  "Use the fast chat model": "使用快速对话模型",
  "Skill metadata": "技能元数据",
  "Ready: {0}. Without metadata: {1}. Agents see when to use a skill instead of its description; skill files do not change.":
    [
      "已就绪：",
      0,
      "。缺少元数据：",
      1,
      "。智能体看到的是何时使用该技能，而不是它的描述；技能文件不会改变。",
    ],
} as const;

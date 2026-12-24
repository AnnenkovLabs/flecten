// Plain interface copy. Keep runtime values as numeric parts.
export default {
  Never: "从不",
  On: "开启",
  Off: "关闭",
  Keep: "保留",
  Clear: "清除",
  "Hide from selection": "在选择列表中隐藏",
  Capabilities: "能力",
  Test: "验证",
  "Tested: {0}": ["已验证：", 0],
  text: "文本",
  tools: "工具",
  reasoning: "推理",
  "not tested": "未验证",
  "Testing…": "正在验证…",
  "Text {0}, tools {1}, reasoning {2}.": ["文本 ", 0, "，工具 ", 1, "，推理 ", 2, "。"],
  "Add provider": "添加服务商",
  "Choose a service from the catalog or connect your own server.":
    "从目录中选择现有服务，或连接自己的服务器。",
  "How to add": "添加方式",
  "From catalog": "从目录添加",
  "Custom server": "自定义服务器",
  "Search the provider catalog": "在目录中搜索服务商",
  "Loading model catalog…": "正在加载模型目录…",
  "No results found.": "未找到结果。",
  "Change your search or switch to the “Custom server” tab.":
    "请更改搜索内容，或切换到“自定义服务器”选项卡。",
  "API URL": "API 地址",
  "Base URL, usually ending in /v1.": "基础地址，通常以 /v1 结尾。",
  "API key": "API 密钥",
  "optional for a local server": "本地服务器可不填",
  "Scanning API…": "正在扫描 API…",
  "Connect and find models": "连接并查找模型",
  "Check connection before adding": "添加前检查连接",
  "Turn off if your provider blocks checks. Add models manually after adding the provider.":
    "如果服务商阻止连接检查，请关闭此选项。添加服务商后，请手动添加模型。",
  "Add without checking": "跳过检查并添加",
  "The app will get the model list from the API and fill in context limits and capabilities from the catalog.":
    "系统会从 API 获取模型列表，并从目录补充上下文和能力信息。",
  "Provider added without checking. Add models manually in the Models tab.":
    "已添加提供商，未进行检查。请在“模型”选项卡中手动添加模型。",
  "Auto-filled from the model catalog. Override when a proxy or custom endpoint differs.":
    "根据模型目录自动填写。若代理或自定义端点行为不同，可手动覆盖。",
} as const;

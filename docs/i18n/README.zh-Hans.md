<div align="center">

<picture>
  <source media="(prefers-color-scheme: dark)" srcset="../assets/readme/hero-en-dark.svg">
  <source media="(prefers-color-scheme: light)" srcset="../assets/readme/hero-en-light.svg">
  <img src="../assets/readme/hero-en-dark.svg" alt="Flecten: 跟得上你思考节奏的桌面编程 Harness。带 Prism F 标志并支持深浅色主题的矢量横幅。" width="840">
</picture>

<p>
  <a href="../../CHANGELOG.md"><img src="https://img.shields.io/badge/%E7%89%88%E6%9C%AC-0.2.3%20Beta-b7a1e8?style=flat-square" alt="版本: 0.2.3 Beta"></a>
  <a href="../../LICENSE"><img src="https://img.shields.io/badge/%E5%8D%8F%E8%AE%AE-AGPL--3.0-7c65b8?style=flat-square" alt="协议: AGPL-3.0"></a>
  <img src="https://img.shields.io/badge/%E5%B9%B3%E5%8F%B0-Win%20%C2%B7%20Linux%20%C2%B7%20macOS-242428?style=flat-square" alt="平台: Windows, Linux, macOS">
  <a href="../../README.md"><img src="https://img.shields.io/badge/lang-English-a6c19f?style=flat-square" alt="Read in English"></a>
</p>

<p>
  <a href="../../README.md">English</a> · <a href="README.ru.md">Русский</a> · <a href="README.uk.md">Українська</a> · <a href="README.es.md">Español</a> · <a href="README.pt-BR.md">Português (Brasil)</a> · <a href="README.ja.md">日本語</a> · <strong>简体中文</strong>
</p>

<p><strong>Talker 陪你聊，Worker 替你干活。</strong><br>
像跟真人搭档一样实时对话，Agent 在后台改代码、跑测试、交差：回答里直接跑交互式界面，有脾气的 3D 分身替你把关审美与标准，代码搜索第一轮就精准命中目标函数。</p>

<br>

<img src="../assets/desktop.png" alt="Flecten 桌面工作区截图：顶部 Agent/IDE 切换栏，左侧包含 Twin、Dictionary、Modules 和 atlas 项目的导航栏，结账流程审计任务，Twin 验收条 ('Twin accepted the result: Clean, direct, no fluff.', Corrections 0/4)，回复内嵌的交互式 HTML 卡片显示 4 个指标块 (2 Blockers, 2 files Scope, -62% Steps, 12/12 Tests)、带 Cart.tsx 与 api.ts:11 链接的可排序表格，以及位于输入框上方可直接回传模型的动作按钮 (Apply both, GuestFlow only, Open in IDE)。" width="880">

<br><br>

<picture>
  <source media="(prefers-color-scheme: dark)" srcset="../assets/readme/glance-en-dark.svg">
  <source media="(prefers-color-scheme: light)" srcset="../assets/readme/glance-en-light.svg">
  <img src="../assets/readme/glance-en-dark.svg" alt="Flecten 一图速览信息图：5 项核心指标 (Talker 回复低于 1 秒、AST + BM25 搜索 25-40 ms、新鲜 token 减少 3.52x、Twin 导入 10 款工具历史、0 条杜撰记忆) 与 4 大能力支柱 (对话与界面、速度与搜索、品味与记忆、工作流与安全)。" width="840">
</picture>

</div>

<details>
<summary>主横幅、桌面截图与核心指标的纯文本概览（无障碍版本）</summary>

- **主横幅:** `Flecten` - *跟得上你思考节奏的桌面编程 Harness。*
- **工作区截图 (`docs/assets/desktop.png`):** 深色原生桌面界面，顶部为 `Agent | IDE` 模式切换，左侧导航包含 `New task`、`Search tasks`、`Twin`、`Dictionary`、`Modules` 及项目 `atlas`，任务标签页包含 `Conversation`、`Changes`、`History`、`Terminal`、`Worker activity 2`、`Side by side`。标题栏下方，毛茸茸的 3D 角色 Twin 确认 `Twin accepted the result: Clean, direct, no fluff.` (`Corrections: 0 / 4`)。回复内嵌一张交互式 HTML 卡片，展示 4 块指标 (`2 Blockers`, `2 files Scope`, `-62% Steps`, `12 / 12 Tests`)、一张可排序表格 (`Cart.tsx` / `Signup gate` / `High` 与 `api.ts:11` / `Retry key` / `High`) 以及带 `Next step (clicks go straight to the model)` 标签的操作按钮 (`Apply both`, `GuestFlow only`, `Open in IDE`)。
- **核心指标 (`docs/assets/readme/glance-en-dark.svg`):**
  - `< 1 s` Talker 回复 | `25-40 ms` AST + BM25 搜索 | `3.52x` 更少新鲜 token | `10 款工具` 导入 Twin | `0` 条杜撰记忆
  - **对话与界面:** 交互式 HTML 回答、秒回 Talker、对话分支、内置 IDE
  - **速度与搜索:** 后台 Worker、AST + BM25 搜索、函数级读取、干净终端输出
  - **品味与记忆:** 3D 分身 Twin（10 款工具）、原话校验记忆、114 词黑话词典
  - **工作流与安全:** 10 秒接通服务商、文件与终端命令撤回、热加载模块、故障自愈重试

</details>

| | | |
| :--- | :--- | :--- |
| **[交互式 HTML 回答](#交互式-html-回答)**<br>别只盯着字看，直接在回答里点。可排序表格、标签页和按钮会把你的选择直接传回给 Agent。 | **[Talker 与 Worker](#talker-与-worker)**<br>Talker 陪你聊，Worker 替你干活。后台并行改代码跑测试，聊天框依然亚秒级响应、随时可插话。 | **[Twin（3D 数字分身）](#twin)**<br>让你的审美自动上线。从 10 款 AI 工具里学你的标准，遇到敷衍代码直接用你的口吻叫停。 |
| **[精准搜索与极致速度](#精准搜索与极致速度)**<br>第一轮就摸到目标函数，不用瞎翻五轮。AST + BM25 搜索、函数边界读取、约 90% 提示词缓存命中。 | **[为日常工作流而生](#为日常工作流而生)**<br>顺手且一切可逆。10 秒连上模型服务商、经典 ChatGPT 式分支、**连终端命令都能撤回**、自带完整 IDE。 | **[底层机制](#底层机制)**<br>不停机扩展，也不用反复啰嗦。热加载模块、零杜撰的项目记忆、114 词开发黑话与错位输入词典。 |

<br>

<p align="center">
  <picture>
    <source media="(prefers-color-scheme: dark)" srcset="../assets/readme/strip-html-en-dark.svg">
    <source media="(prefers-color-scheme: light)" srcset="../assets/readme/strip-html-en-light.svg">
    <img src="../assets/readme/strip-html-en-dark.svg" alt="章节横幅：交互式 HTML - 在回答里点一下，Agent 立刻执行" width="840">
  </picture>
</p>

## 交互式 HTML 回答

> **别再啃一整面 Markdown 文字墙了。在回答里直接点，Agent 马上照办。**

大多数编程 Harness 只会吐出一大坨 Markdown，逼着你手动复制文件路径，或者再敲一句 `"好，按方案 2 改"`。在 Flecten 里，模型可以直接在回复中渲染真正的**交互式小应用**：支持排序和筛选的表格、对比标签页、滑块、复选框、图表，以及连着你项目的操作按钮。

这可不是只看不动的花架子，而是**你和模型之间真正的双向闭环**：

- **在报告里点选，直接推进任务：** 勾选要保留的修复项、拨动开关或点下卡片里的动作按钮，你的真实选择会直接回传给 Agent，按你挑好的路线执行，不用再解释一遍。
- **四种聪明的回传节奏：** 卡片可以安静等到你发下一条消息再一并提交、点按钮立刻触发、首次点选后马上响应，或者给你几秒倒计时再继续。
- **只认真实的人类点击：** 每次交互都在浏览器边界校验是否为真实用户手势。报告里的脚本绝不可能伪造点击或替你点下同意。
- **从表格直跳代码行：** 任何表格里的文件与行号链接，点一下就能在 Flecten 内置 IDE 中精准定位到那一行，或者直达对应的设置面板。
- **零信任离线沙箱：** 每张交互卡片都彻底隔离运行，无网络权限、无父窗口权限、无本地磁盘权限。模型还在打字时实时预览就会流式铺开，输出 token 比臃肿的面板方案足足省了 `-65%`。

<p align="center">
  <picture>
    <source media="(prefers-color-scheme: dark)" srcset="../assets/readme/flow-html-en-dark.svg">
    <source media="(prefers-color-scheme: light)" srcset="../assets/readme/flow-html-en-light.svg">
    <img src="../assets/readme/flow-html-en-dark.svg" alt="双向交互式 HTML 闭环四步示意图：1. RENDER 渲染带表格、标签页、图表与代码行链接的离线 HTML/CSS/JS 卡片；2. YOU CLICK 仅受理真实手势（按钮、勾选、开关，如 'Apply both fixes'，拦截脚本伪造点击）；3. 4 DELIVERY MODES 四种回传模式（随下条消息、点提交按钮、首次点击、倒计时后）；4. MODEL ACTS 带着你的选择唤醒并应用修改，校验完成。" width="840">
  </picture>
</p>

<details>
<summary>示意图文本版：双向交互式 HTML 闭环</summary>

```text
[1 · RENDER]                [2 · YOU CLICK]               [3 · 4 DELIVERY MODES]       [4 · MODEL ACTS]
离线 HTML 卡片        --->  只认真实手势            --->  - 随下一条消息回传     --->  带着你的选择继续
表格、标签页、图表          按钮、勾选、开关              - 点提交按钮立刻发           直接应用修复或
与精准代码行链接            (拦截脚本模拟点击)            - 首次点击后触发             进入下一步
HTML · CSS · JS             CTA: [Apply both fixes]       - 倒计时结束后发送           状态: 已验证完成
```

</details>

---

## Talker 与 Worker

> **Talker 陪你聊，Worker 替你干活。**

在单循环 Harness 里，你随口想问个小问题，都得干等前面十分钟的重构跑完。要么硬等所有工具调用结束、祈祷模型还记得你最开始说了啥，要么点 Stop 把干了一半的活全扔掉。

Flecten 把工作一分为二，就像技术负责人搭档专注写代码的工程师：

- **Talker 始终陪着你 (`< 1 s`)：** 把你口语化的需求整理成清晰无歧义的任务单和精确上下文，问题随问随答，把干净的进度更新和交互式 HTML 总结渲染出来，绝不锁死输入框。
- **Worker 在后台埋头干活：** 读文件、打补丁、拉起并行子 Agent、跑测试，一边把实时动作卡片往上推，一边让 Talker 腾出手陪你聊天。
- **中途变卦不用重启：** 干到一半改主意了？直接敲一句补充。Talker 会把它翻译成精准的纠偏指令发给正在跑的 Worker，既不中断会话，也不打坏提示词缓存。
- **绝不糊弄的阶段压缩：** 到了自然里程碑，Worker 会把冗长的工具轨迹压缩成锚定真实检查结果的精炼摘要。没验证通过的活，永远别想悄悄把自己标成已完成。

<p align="center">
  <picture>
    <source media="(prefers-color-scheme: dark)" srcset="../assets/readme/flow-talker-worker-en-dark.svg">
    <source media="(prefers-color-scheme: light)" srcset="../assets/readme/flow-talker-worker-en-light.svg">
    <img src="../assets/readme/flow-talker-worker-en-dark.svg" alt="双泳道并行架构图：上泳道 YOU + TALKER（低于 1 秒、清爽对话）从口语需求转为精炼任务单与原话引用，支持中途无停顿纠偏并输出交互式 HTML 回复；下泳道 WORKER IN BACKGROUND（并行、不卡对话）负责并行读写、向上推送实时动作卡片、动态调整方向并做带检查结果的阶段压缩。" width="840">
  </picture>
</p>

<details>
<summary>示意图文本版：Talker 与 Worker 并行流程</summary>

```text
泳道 1 · 你 + TALKER (< 1 s · 清爽对话)
  大白话提需求        --->  精炼任务单 + 原话引用  --->  中途纠偏、零中断      --->  交互式 HTML 回复
                                    |                              |                           ^
                                    v                              v                           |
泳道 2 · 后台 WORKER (并行 · 永不卡死聊天框)
  并行读文件改代码    --->  实时动作卡片往上推     --->  跑着跑着平滑转向      --->  阶段压缩 + 真实校验
```

</details>

---

## Twin

> **你不用像老鹰一样死盯 Agent。Twin 会用你的口吻揪出烂活，而模型会以为那是你本人发火了。**

<img src="../assets/readme/twin-furious.png" align="right" width="175" alt="发飙模式下的 Twin 3D 渲染图：圆滚滚的淡紫色毛绒吉祥物，皱着眉头、黑亮眼睛、粉红脸颊、一脸不爽">

**项目记忆管的是客观事实；Twin 管的是你的主观品味、直觉反应，以及让你瞬间血压飙升的雷区。** 像“这页面挤成一团，一股廉价 AI 塑料味”、“别跟我念免责声明了，直接改”、“两行小改动别给我整成架构博物馆”这种感觉，根本写不进干巴巴的规范文档里。Twin 会从你本机 **10 款 AI 编程工具** 的历史记录里学会这些直觉：Claude Code、Codex、Cursor、OpenCode、Oh-My-Pi、Gemini CLI、Kilo Code、DeepSeek CLI、Command Code，以及 Flecten 自己。

Flecten 先在本地扫描最多 **50,000 条去重消息**，提炼出最多 **200 条鲜活规则**，每条都带着你的原话引用和情绪强度（`like`、`delight`，或者原汁原味的 `anger`）。哪些记录参与学习由你决定，Twin 也可以按项目独立开关。Agent 干活时，Twin 在一旁静静观察，丝毫不拖慢节奏；一旦踩中你的雷点，它就会顶着一个会跳动的毛绒 3D 气泡，**用你的口吻直接闯进对话打断它**。最绝的是：**模型完全不知道这话是 Twin 写的。** 在 Agent 眼里，就是真实用户当场踩下了急刹车，于是它立刻丢掉敷衍的自动驾驶模式，老老实实改到位。

<br clear="all">

<p align="center">
  <img src="../assets/readme/twin-quote-en.png" alt="淡紫色毛绒 3D 聊天气泡渲染图，标着 'Twin · the agent thinks this came straight from you'，内含一句直接叫停廉价 AI 模板化排版、要求推倒重做的原话。" width="680">
</p>

<br>

<p align="center">
  <img src="../assets/twin-bargein.png" alt="Flecten 实战对话截图，任务为 'Refactor checkout into a one-screen guest flow - no login wall.'：运行 1.1 秒（6 次操作、1 个文件 +0 -1）后，Your Twin 顶着淡紫色毛绒 3D 气泡半路杀入，怒斥模型在 GuestFlow.tsx 里偷塞注册弹窗和密码步骤，要求删掉并跑 bun test；顶部状态栏确认 Twin 随后验收了修改结果 ('Clean, direct, zero login walls.')。" width="860">
</p>

<br>

<p align="center">
  <img src="../assets/twin.png" alt="Flecten Twin 控制界面截图：'Twin is on' 开关、Sources 与 Your character 标签页，左侧为微笑的淡紫色毛绒 3D Twin 卡片 ('Ready to work with you', 'Your standards, applied automatically', 情绪徽章 Anger, Like, Delight)，右侧列出自动扫描到的本机 AI 工具历史 (DeepSeek Harness 12, OpenCode, Hermes Agent, Command Code 22, Flecten 2)、训练模型 (Claude Opus 4.7)、推理深度以及 Train Twin 和 Scan sources 按钮。" width="860">
</p>

<details>
<summary>Twin 截图与实战打断文字记录</summary>

- **毛绒 3D 气泡原话 (`docs/assets/readme/twin-quote-en.png`):**
  > **Twin · Agent 以为这是你本人发的:**
  > "Wait, did you even look at this?! It looks like generic AI slop: buttons crammed together, zero breathing room, and filler copy everywhere. Tear this plastic mess down and make it actually feel sharp!"
- **任务中实时打断 (`docs/assets/twin-bargein.png`):**
  - **任务:** `Refactor checkout into a one-screen guest flow - no login wall.`
  - **Worker 步骤:** `Worked 1.1 sec · 6 actions · 1 file +0 -1`
  - **你的 Twin（淡紫色毛绒 3D 气泡）:** 斥责模型无视“单屏游客结账、零登录墙、不要密码框”的要求，仍在 `GuestFlow.tsx` 的 Pay 按钮前偷塞注册弹窗，勒令立刻删掉弹窗和密码步骤，只保留邮箱、银行卡和 Pay，并执行 `bun test`。
  - **结果栏:** `Twin accepted the result: Clean, direct, zero login walls.` (`Corrections: 0 / 4`)
- **Twin 配置界面 (`docs/assets/twin.png`):** 展示微笑的淡紫色 3D 角色卡 (`Your standards, applied automatically`，情绪标签 `Anger`、`Like`、`Delight`)、项目级 `Twin is on` 开关、自动识别的本地会话来源 (`DeepSeek Harness`、`OpenCode`、`Hermes Agent`、`Command Code`、`Flecten`)、`Training model` 与 `Reasoning level` 选择器、`Train Twin` 和 `Scan sources` 按钮，以及说明发送内容的 `What is sent to the model?` 折叠栏。

</details>

<br>

<p align="center">
  <picture>
    <source media="(prefers-color-scheme: dark)" srcset="../assets/readme/strip-search-en-dark.svg">
    <source media="(prefers-color-scheme: light)" srcset="../assets/readme/strip-search-en-light.svg">
    <img src="../assets/readme/strip-search-en-dark.svg" alt="章节横幅：精准搜索与极致速度 - 第一轮直接命中目标函数" width="840">
  </picture>
</p>

## 精准搜索与极致速度

> **第一轮就把目标函数递到 Agent 手里，而不是白烧五轮去翻测试文件和更新日志。**

普通 Agent 前五轮往往全浪费在测试文件、CHANGELOG 和重名文件里瞎摸，半天碰不到真正的业务函数。Flecten 把搜索和上下文管理当成低延迟系统代码来做，让 Agent 第一轮就落到准确代码块上，同时牢牢保住提示词缓存。

- **按语义拆解复合命名：** 无论代码里混用驼峰、下划线、连字符还是缩写，搜索都能把标识符拆成语义片段；遇到精确符号、多词代码提问或高速字面 grep 时还会自动切换策略。
- **把真正的代码定义顶到最前面：** 函数、类、Hook、类型定义直接浮到顶部，测试套件、夹具数据、构建产物、锁文件和陈旧文档统统压到后面。
- **搜索结果里直接展开前 3 个函数体：** 排名前三的命中项会当场展开完整函数体。绝大多数情况下，Agent 连补读文件那一步都能省掉，第一轮直接动手改（搜索仅耗时 `25-40 ms`，零多余往返）。
- **按函数边界读取与共享阅读账本：** 打开文件会自动对齐到完整函数边界，不会把一段逻辑拦腰截断。并行子 Agent 和后台 Worker 共用一份文件状态账本，代码没动过就返回紧凑提示（`304 unchanged`，或者只给上次读完后的变化），绝不花冤枉钱反复重读同一段代码。
- **干净的终端输出与高热缓存：** 刷屏转圈动画、ANSI 乱码和重复进度条在进模型前就被裁掉；动态变化的状态放在只追加（append-only）边界之后，让每轮约 `~90%` 的输入稳稳命中缓存。

<p align="center">
  <picture>
    <source media="(prefers-color-scheme: dark)" srcset="../assets/readme/flow-search-en-dark.svg">
    <source media="(prefers-color-scheme: light)" srcset="../assets/readme/flow-search-en-light.svg">
    <img src="../assets/readme/flow-search-en-dark.svg" alt="搜索对比图：普通搜索在 tests/checkout.spec.ts、tests/e2e/flow.spec.ts、docs/CHANGELOG.md 和 fixtures/cart.json 里返回 184 条噪音结果（白费 4-6 轮），而 FLECTEN AST + BM25 在 25-40 ms 内完成复合词拆解、把真实代码定义排在测试和文档前面，并在搜索结果里直接展开前排函数体，第一轮即可直接修改。" width="840">
  </picture>
</p>

<details>
<summary>示意图文本版：普通搜索 vs Flecten AST + BM25</summary>

```text
普通搜索 (184 条噪音结果)                       FLECTEN AST + BM25 (25-40 ms)
  tests/checkout.spec.ts  (测试命中)              1. 按语义拆解复合命名
  tests/e2e/flow.spec.ts  (Mock 行)               2. 真实代码定义排在测试与文档之上
  docs/CHANGELOG.md       (发布记录)              3. 搜索结果直接展开核心函数体
  fixtures/cart.json      (样例数据)
-> 在噪音里白耗 4-6 轮                          -> 目标函数排第 1 -> 第 1 轮直接开改
```

</details>

### 真实跑下来能省多少

| 指标 | 之前（常见 Harness） | 之后（Flecten） | 收益 |
| :--- | :--- | :--- | :--- |
| **未命中缓存的新鲜 Token** | 反复灌入重复文件、前缀频繁失效 | 共享阅读账本 + append-only 缓存边界 | **Token 减少 `3.52x`** |
| **多文件修改速度** | 每轮改一个文件、串行苦等工具 | 并行工具批处理 + 搜索内联函数命中 | **最高提速 `4.33x`** *(真实运行 · v0.1.5)* |
| **定位代码耗时** | 在测试和文档里兜转 4-6 轮 | AST + BM25 结构排序 + 前 3 函数体展开 | **`25-40 ms` · 第 1 轮命中** |
| **提示词缓存命中率** | 动态插入每轮都打碎前缀 | 稳定系统提示 + 词典 + 动态边界隔离 | **约 `~90%` 输入命中缓存** *(理论 / 实测)* |
| **交互报告体积** | 跨多轮的冗长状态文字墙 | 紧凑语义标签在沙箱内还原 | **总结 Token `-65%`** |

<br>

<p align="center">
  <picture>
    <source media="(prefers-color-scheme: dark)" srcset="../assets/readme/strip-workspace-en-dark.svg">
    <source media="(prefers-color-scheme: light)" srcset="../assets/readme/strip-workspace-en-light.svg">
    <img src="../assets/readme/strip-workspace-en-dark.svg" alt="章节横幅：日常工作流 - 服务商、对话分支、内置 IDE" width="840">
  </picture>
</p>

## 为日常工作流而生

### 10 秒接通任意模型服务商

> **选服务商、贴密钥、直接开写。不用翻箱倒柜改配置。**

再也不用手动折腾脆弱的配置文件。直接从内置实时目录里挑选几十家主流服务商（模型能力与价格自动配齐），连接本机自动发现的本地服务（Ollama、LM Studio、vLLM、LocalAI），或者粘贴任意自定义接口。公司内网网关禁掉了模型列表拉取？关掉自动发现，点两下就能手动填好模型。

<p align="center">
  <img src="../assets/providers.png" alt="Flecten 添加服务商弹窗截图：From catalog 与 Custom server 标签页、实时搜索框，以及目录条目 (302.AI 含 127 个模型、50X 含 1 个模型、Abacus 含 108 个模型、AbliteratedLLM 含 15 个模型、above.dev 含 10 个模型、Adaption 含 7 个模型)，展示接口地址、OpenAI Chat 协议标签、API Key 环境变量名和一键添加按钮。" width="840">
</p>

---

### 经典 ChatGPT 式消息分支

> **两个想法并排试，谁都不用扔。**

**想收回上一句指令，或者把两种方案拉出来正面对比？** 像经典 ChatGPT 那样直接编辑任意一条历史消息，拉出一条干净的新分支。随时用 `< 1 / 2 >` 在不同版本之间来回切换，之前的运行结果不会丢，连输入框里没发出去的草稿也原封不动留着。

<p align="center">
  <img src="../assets/branching.png" alt="Flecten 对话分支截图：任务 'Use Redis sessions for cart caching.' 的用户消息被编辑到分支 2/2 ('Keep cart state stateless in signed cookies instead - no Redis dependency.')，Agent 在 164 ms 内回复已切换为无状态签名 Cookie 且 /undo 就绪。" width="800">
</p>

---

### 文件能撤回，连终端命令也能撤回

<img src="../assets/readme/twin-pleading.png" align="right" width="125" alt="委屈求情模式的 Twin 3D 渲染图：圆滚滚的淡紫色毛绒吉祥物含着泪花，表现撤回一条翻车命令前的瞬间">

**绝大多数编程 Agent 只能撤回自己改文件工具做的修改。一旦终端命令装了一堆包、跑了脚手架、格式化了二十个文件或者挪动了目录，烂摊子只能靠你自己收拾。** Flecten 彻底脱离 Git，同时追踪**文件修改和 Shell 命令**带来的工作区变动。

影子快照会如实记下命令在磁盘上动过的所有东西，不制造多余 Git 提交，也不用伺候脏分支。输入 `/undo` 或 `/redo` 就能整步干净回滚，背后还有热快照缓存撑腰，时光倒流几乎零等待。

<br clear="all">

<p align="center">
  <picture>
    <source media="(prefers-color-scheme: dark)" srcset="../assets/readme/flow-timemachine-en-dark.svg">
    <source media="(prefers-color-scheme: light)" srcset="../assets/readme/flow-timemachine-en-light.svg">
    <img src="../assets/readme/flow-timemachine-en-dark.svg" alt="双面板时光机示意图：左面板为对话分支（经典 ChatGPT 式），展示 v1 'Use Redis cart' 与 v2 'Stateless cookie cart' 通过 2/2 自由切换并保护未发草稿；右面板为文件+命令撤回（无需 Git），展示 Edit file、Run bash cmd 与 Patch 3 files 通过 /undo 连同 Shell 副作用一起经由热快照缓存干净回滚。" width="840">
  </picture>
</p>

<details>
<summary>示意图文本版：对话分支与文件 + 命令撤回</summary>

```text
对话分支 (经典 ChatGPT 体验)                    文件 + 命令撤回 (不依赖 Git)
  v1 · Use Redis cart                             [Edit file] -> [Run bash cmd] -> [Patch 3 files]
  v2 · Stateless cookie cart  < 2 / 2 >           /undo 同时回滚文件改动与 Shell 副作用
  随时切换分支，未发草稿原样保留                  热快照缓存瞬间恢复状态
```

</details>

---

### 一键切入完整内置 IDE

> **从聊天到代码、Diff 和终端只要点一下，告别不停 Alt+Tab。**

为了改三行代码或者看一眼 Diff，没必要在窗口间切来切去。点一下顶部正中的 **IDE**（或者点交互式 HTML 回答里的任意代码链接），立刻进入清爽工作区：高速文件树、语法高亮编辑器、针对每次 Agent 修改的内联分栏 Diff、逐行评审批注、实时终端，以及稳稳停靠在右侧的 Agent 对话栏。

<p align="center">
  <img src="../assets/ide.png" alt="Flecten 内置 IDE 截图：顶部带 Agent/IDE 切换的三栏布局，左侧文件树显示 atlas/src/checkout/api.ts 与 GuestFlow.tsx，中间为支持 Ctrl+P 快速跳转的 TypeScript JSX 代码编辑器（第 17 行第 10 列），右侧停靠 Agent 面板并展示结账审计交互式 HTML 卡片与输入框。" width="860">
</p>

<br>

<p align="center">
  <picture>
    <source media="(prefers-color-scheme: dark)" srcset="../assets/readme/strip-deep-en-dark.svg">
    <source media="(prefers-color-scheme: light)" srcset="../assets/readme/strip-deep-en-light.svg">
    <img src="../assets/readme/strip-deep-en-dark.svg" alt="章节横幅：底层机制 - 热加载模块、原话校验记忆、黑话词典" width="840">
  </picture>
</p>

## 底层机制

### 连界面都能重塑的热加载模块

> **不重启应用，直接插拔新工具、生命周期钩子，甚至换掉一整套自定义界面。**

想要自定义工具、生命周期钩子、自动代码审查流程，甚至桌面自动化（带截屏、鼠标点击和键盘输入的 `Computer Use`）？把模块放进 Flecten，运行时直接打开开关即可生效，无需重启应用，提示词缓存也毫发无伤。模块甚至可以接管**整套自定义 UI 界面**，让团队和开发者不必维护源码分支，就能直接给 Flecten 换壳和深度定制。

---

### 原话校验的诚实记忆（零杜撰）

> **纠正 Agent 一次，项目后续的对话就会真的记住教训，绝没有后台机器人替你胡编乱造。**

大多数“AI 记忆”都会在每次聊天后跑个吵闹的后台总结机器人，跑着跑着就冒出一堆幻觉规则，还和上周定好的习惯打架。Flecten 走的是截然相反的工程路线：

- **没有后台记忆机器人：** 只有主 Agent 能写记忆，而且严格限定在你明确要求或表达长期偏好时才会写入。随口闲聊绝不会被瞎猜成规则。
- **逐字节核对原话引用：** 每条存入的事实都必须对应你在本次或历史会话里亲手敲过的原话。只要模型拿不出你的原话作证，存储层当场拒收。
- **新规平滑顶替，不养规则垃圾堆：** 换了数据库、测试框架或代码格式？新约定会干净地取代旧的冲突项，不会把自相矛盾的规则越叠越高。
- **拦截密钥且完全透明：** API Key、Token 和凭证在落盘前就会被拦下。所有记忆条目都在设置里清清楚楚展示，随时可搜、可改、可删。

---

### 零延迟黑话与错位键盘词典

> **手速快、飙黑话、忘了切输入法都没关系。在花掉第一个 Token 之前，Flecten 用 0 ms 替你修好。**

每个程序员都会随手敲出 `fix auth flow`、`make it pop`，或者忘了切键盘布局直接发出一串 `ghbdtn`、`rfr ltkf?`。Flecten 内置了精选的 **114 词工程黑话词典**，覆盖英文、俄文和乌克兰文开发行话，外加 **0 ms** 实时修复错位键盘布局（`EN <-> RU/UK`），在任何 Token 发往 API 之前就把话理顺。你的团队还能顺手加上项目缩写和内部术语，让模型第一遍就精准听懂，少走冤枉路。

---

## 其他 Harness 里你喜欢的功能（没错，这里也全都有）

基础标配不写软文，直接上清单：

| | | | |
| :--- | :--- | :--- | :--- |
| **MCP** (`stdio`, `HTTP`, `OAuth`) | **Skills 技能** | **生命周期 Hooks** | **并行子 Agent** |
| **访问模式与权限规则** | **操作系统沙箱** (`bwrap` / `Seatbelt` / Win) | **LSP 符号与诊断** | **Git Diff 与 PR 上下文** |
| **图片与视觉输入** | **语音输入** (Whisper / Groq) | **后台实时翻译** | **Computer Use** |
| **后台任务与终端** | **网页搜索与抓取** | **自定义 Slash 命令** | **行内 `@file` 引用** |
| **推理深度调节** | **Token 与美元预算上限** | **会话搜索与导出** | **消息队列与中途纠偏** |
| **多项目快速切换** | **模块市场** | **7 种界面语言** | **签名增量自动更新** |

---

## 故障自愈错误处理

> **接口抽风时，Flecten 会在后台悄悄兜底，绝不把你的任务半路撂挑子。**

服务商卡死、JSON 输出到一半断流、触发限流或撞上输出上限，都是家常便饭。Flecten 会在后台把这些坑默默抹平：

- **流式中断自动恢复：** 识别空返回、被腰斩的工具参数和只剩思考过程的断流，按退避策略干净重试，不让任务半途报废。
- **自适应容灾与冷却：** 遇上服务宕机或限流时自动切换备用模型，将异常接口暂时隔离冷却，且只在正常回合才重置预算统计。
- **编辑补丁自修复：** 模糊行匹配会自动吸收轻微的空格或缩进偏差，不会因为一点排版毛刺就把整个补丁打回重来。
- **上下文窗口硬保护：** 超大文件、二进制转储和暴走的工具输出都会在边界被稳稳截断，一条失控日志永远撑不爆你的上下文。

---

## 快速开始

### 方式一：安装桌面客户端（推荐）

前往 [GitHub Releases](https://github.com/AnnenkovLabs/flecten/releases) 下载对应系统的安装包：
- **Windows:** `.exe` 安装程序
- **Linux:** `.AppImage` 或 `.deb`
- **macOS:** `.dmg`

### 方式二：从源码运行或构建

需要 **[Bun](https://bun.sh) 1.4.4+**：

```bash
git clone https://github.com/AnnenkovLabs/flecten.git
cd flecten
bun install
bun run app:dev
```

<details>
<summary>从 Liquid Harness 升级？</summary>

首次启动会自动识别原有的 `~/.liquidharness`、`.liquidharness/` 和 `liquid.config.json` 项目数据，并安全迁移至 `.flecten/` 与 `flecten.config.json`。

</details>

---

## 文档导航

| 指南 | 主题 |
| :--- | :--- |
| [Twin](../TWIN.md) | 3D 品味分身、10 款工具历史导入、后台观察与实时打断 |
| [Talker 与 Worker](../TALKER-WORKER.md) | 双 Agent 分工、实时纠偏、阶段验收机制 |
| [记忆](../MEMORY.md) | 原话校验的持久记忆与密钥拦截保护 |
| [词典](../DICTIONARY.md) | 零延迟黑话、术语表与错位键盘修复 |
| [模块](../MODULES.md) | 热加载插件、自定义工具与整套 UI 替换 |
| [Computer Use](../COMPUTER-USE.md) | 屏幕、鼠标与键盘桌面自动化模块 |
| [语音](../VOICE.md) | 本地 Whisper 与 Groq 按键语音听写 |
| [服务商保护](../PROVIDER-PROTECTION.md) | 自适应保护与异常接口冷却规则 |
| [系统架构](../ARCHITECTURE.md) | 系统边界、分层结构与安全模型 |

<div align="center">

<br>

<img src="../assets/readme/twin-ready.png" width="54" alt="面带微笑、随时待命的 Twin 3D 渲染图">

基于 **[AGPL-3.0](../../LICENSE)** 开源 · 出品 [AnnenkovLabs](https://github.com/AnnenkovLabs/flecten) · [更新日志](../../CHANGELOG.md)

</div>

export default {
  "Module request queue is full. Wait for a pending request to finish.":
    "模块请求队列已满。请等待待处理请求完成。",
  "Project service": "项目服务",
  "Native module code runs with the permissions of the agent process.":
    "模块的原生代码以代理进程的权限运行。",
  "Project services start when this module and project are trusted.":
    "信任模块和项目后，项目服务将启动。",
  "Session services start when the agent activates this module.":
    "代理激活模块时，会话服务将启动。",
  "Use module interface": "使用模块界面",
  "Stop using module interface": "停用模块界面",
  "Native interface restored. Press Ctrl+Shift+F12 to resume module interfaces.":
    "已恢复原生界面。按 Ctrl+Shift+F12 可恢复模块界面。",
  "Module interfaces resumed.": "模块界面已恢复。",
  "Interface changes can replace the entire app. Ctrl+Shift+F12 restores the native interface.":
    "模块可以替换整个应用界面。按 Ctrl+Shift+F12 恢复原生界面。",

  Modules: "模块",
  "Module folder": "模块文件夹",
  "On demand": "按需启用",
  "Could not load modules": "无法加载模块",
  "Could not update module": "无法更新模块",
  "Could not load module surface": "无法打开模块界面",
  "Loading module surface…": "正在加载模块界面…",
  "The agent activates tools, instructions, hooks and workspace surfaces for the current task. Other modules stay out of context.":
    "智能体根据当前任务启用工具、指令、钩子和工作区界面。其他模块不会占用上下文。",
  "Add a package containing .flecten-module/module.json, then review and trust its version.":
    "添加包含 .flecten-module/module.json 的软件包，然后检查内容并信任该版本。",
  "Reload local changes automatically": "自动重新加载本地更改",
  "Development reload trusts future edits in this folder. Active chats apply them between agent turns.":
    "开发模式会信任此文件夹中的后续修改。活动对话将在智能体的两轮操作之间应用更改。",
  "No modules installed. Add a module folder to get started.":
    "尚未安装模块。添加模块文件夹以开始使用。",
  "Module installed. Turn it on to activate.": "模块已安装。打开开关即可启用。",
  "Drop a local module folder from your computer.": "请从电脑拖放本地模块文件夹。",
  "Install a custom module": "安装自定义模块",
  "Drop module folder to install": "松开以安装模块文件夹",
  "Choose a folder containing .flecten-module/module.json, or drop it here. New modules start turned off.":
    "选择包含 .flecten-module/module.json 的文件夹，或将其拖放到此处。新安装的模块默认关闭。",
  "Choose folder": "选择文件夹",
  "Or enter a folder path": "或手动输入路径",
  Install: "安装",
  "Enable module {0}": ["启用模块 ", 0],
  "Open folder": "打开文件夹",
  "Installing copies the package into this project in the off state. Turn it on whenever you are ready.":
    "安装会将软件包以关闭状态复制到此项目中。准备好后打开开关即可使用。",
  "Missing dependencies from this catalog are installed together.":
    "此目录中缺失的依赖项会一并安装。",
} as const;

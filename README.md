# KM0 Studio

**在一个聊天窗口里调度本机的 Codex 和 Claude Code。** 你描述任务，主模型判断难度，从你启用的智能体和模型中选择执行者，再复核结果。涉及代码修改时，你可以先在副本里跑测试，看完差异再决定是否写入项目。

[Studio 预览版源码](https://github.com/WERvEX/KM0/tree/studio/preview-16) · [使用指南](https://github.com/WERvEX/KM0/blob/studio/preview-16/docs/STUDIO.md) · [下载经典版 1.2.2](https://github.com/WERvEX/KM0/releases/tag/v1.2.2)

![KM0 Studio 打开 CartKit 项目，首页提供检查变更、探索项目和管理智能体三个入口](docs/screenshots/studio/workspace.png)

> **版本说明**　Studio 是面向 Windows 和 Linux x64 的 2.0 开发预览版，使用 Rust、Tauri 2 和 React。默认分支 `master` 和现有安装包仍是经典版。两版可以共存，经典版的自动更新不会安装 Studio。

## 一次修改是怎么完成的

假设你接手了一个购物车项目。测试报错了，你还不清楚折扣在哪里计算。

### 先问清楚，再动代码

> 请梳理项目入口和主要模块，说明它们如何协作。

主模型可以直接回答，也可以把问题交给更合适的配置。在这个例子里，Codex 负责规划和复核，Claude Code 对照计价函数与测试用例，发现折扣超过商品总额时会返回负数。任务栏显示当前执行者和耗时，切换对话后也能回到正在运行的任务。

![任务时间线显示 Codex 分析问题、Claude Code 核对计价规则，再由 Codex 复核](docs/screenshots/studio/routing.png)

### 看过差异和测试结果，再决定是否写入

> 折扣超过商品总额时，应付金额应为零。

点击「修改文件」，选择 `cart.py`，开启「原生编辑」并保留自动调度。执行者在临时副本中修改文件，主模型根据实际差异复核。这里的修复只改了一行，三项单元测试都在副本里通过了。此时原项目仍未改动。

![cart.py 的单行差异、副本测试结果，以及确认写入、放弃和暂存按钮](docs/screenshots/studio/tested.png)

- **测试失败**时，可以授权原智能体根据失败日志返工一次，再检查新版差异。
- **稍后再审**时，可以把提案暂存到本机。恢复时会核对原文件，避免覆盖期间的修改。暂存文件包含明文源码。
- **写入后**，可以在当前窗口撤销最近一次写入。若文件又被修改，KM0 会停止恢复。

以上截图来自 Linux 桌面版。演示使用示例项目和模拟智能体回复，差异由 KM0 生成，测试由 Python `unittest` 实际执行。

## 谁来做，由你配置

| 你的选择 | KM0 如何处理 |
| --- | --- |
| 自动调度 | 主模型参考任务类型、配置专长和本项目的历史反馈选择执行者。展开「分派依据」可查看候选项和评分。 |
| 指定智能体 | 直接使用所选配置。只读问答可以续接 Codex 或 Claude Code 的原生会话。 |
| 双人协作 | 启用后，主模型可以让两位智能体分别分析问题，再综合复核。 |
| API 兜底 | 默认关闭。本机问答失败后，可手动确认将本轮问题发送给配置好的本机 OpenAI 兼容网关。 |

初始分可以留空，也可以参考 [ModelDial](https://modeldial.com/) 或自己的经验手动填写。KM0 会区分问答和原生编辑，按项目记录你的明确评价。测试通过、放弃提案和执行耗时都不会自动变成好评或差评。

**KM0 可以独立使用。** 需要拆分多文件任务、并行执行和恢复失败子任务时，可选用 [KM0 Runner](https://github.com/WERvEX/KM0-runner)。需要跨会话检索项目记忆时，可选用 [TerraceMem](https://github.com/WERvEX/TerraceMem)。两个扩展分别启用，默认都不连接。

## 从源码启动 Studio

准备 Git、Node.js 22.12+、pnpm 10.28.0、稳定版 Rust 和 [Tauri 2 平台依赖](https://v2.tauri.app/start/prerequisites/)。要调用模型，请先在本机安装并登录 Codex CLI 或 Claude Code。

```sh
git clone --branch studio/preview-16 https://github.com/WERvEX/KM0.git KM0-Studio
cd KM0-Studio
pnpm install --frozen-lockfile
pnpm studio:desktop
```

启动后在侧栏点击「打开项目」，选择可信的 Git 项目。输入 `/status` 可先检查本地 Git 状态，无需模型。再进入「智能体 → 检查本机工具」，添加要使用的模型并选定主模型。

只想看看交互时，安装前端依赖后运行 `pnpm studio` 即可打开网页演示。网页使用模拟数据，真实 CLI 调度和文件写入需要桌面版。

## 使用边界

- **本机调度**沿用各 CLI 的登录、网络和计费设置。提示词、文件内容或日志可能发送到模型服务。请勿选择含密钥或敏感数据的文件。
- **编辑范围**限于你选中的 1 至 8 个 Git 已跟踪文件，支持可写、非隐藏的 UTF-8 文本。单文件上限 64 KiB，总计上限 192 KiB。
- **临时副本**只隔开常规文件修改。CLI 和项目测试仍可能访问本机资源或联网，请仅在可信环境中运行。

[完整配置与故障排查](https://github.com/WERvEX/KM0/blob/studio/preview-16/docs/STUDIO.md) · [经典版使用说明](https://github.com/WERvEX/KM0/blob/v1.2.2/README.md) · [Apache License 2.0](LICENSE)

# 手动验收：Claude Code、Claude Desktop 和 Codex 配合完成一个项目

自动测试用冒充的 `claude`、`codex` 和脚本化的 MCP 客户端；这份清单在一台真实的电脑上，用真实的 Claude Code、Claude Desktop 和 Codex 走一遍同样的流程。每一步后面写了应该看到什么。

## 准备

- [ ] 安装 Claude Code（`npm install -g @anthropic-ai/claude-code`），登录，或者准备一个 Anthropic API Key。终端里 `claude --version` 能输出版本号。
- [ ] 安装 Claude Desktop 并登录。
- [ ] （可选）安装 Codex（0.100.0 或更新版本）并登录，终端里 `codex --version` 能输出版本号。
- [ ] 准备一个小的 git 仓库：至少有一次提交，最好带一个能跑的测试命令（比如 `npm test`）。

## KM0 的设置

1. [ ] “设置 → 执行”选“直接交给 Agent”，保存。Claude Code（及已安装的 Codex）一行显示绿色对勾和版本号；确认“并行任务数”、内联 EARS 验收门和自动解决合并冲突开关符合预期。
2. [ ] 同一页“Claude Desktop”下，点“复制”配置片段；在 Claude Desktop 的“设置 → 开发者 → 编辑配置”里合并进 `claude_desktop_config.json`，重启 Claude Desktop。Claude Desktop 的工具列表里能看到 km0 的 7 个工具（`km0_next_task` 等）。
3. [ ] “设置 → Agent”里勾选 Claude Desktop（以及需要测试的 Codex）并保存。
4. [ ] 用 API Key 测试时：“设置 → 模型”里给 Claude Code 服务商填 Key。用订阅登录测试时不填。

## 规划、并行执行与验收

5. [ ] 新建一个完整通道的任务，关联准备阶段准备的仓库，讨论完拆解任务，至少 4 个任务：两个互不依赖的并行任务（例如任务 1 和任务 2），以及依赖它们的下游任务。
6. [ ] 在路由表里展开一个任务，“组合”选 Claude Desktop 的一项；如果安装了 Codex，把另一个任务分给 Codex。表里各任务的 Agent 显示对应名称。
7. [ ] 点“执行”。预检里：
   - Claude Code 显示版本号，以及“密钥通过环境变量”或“使用 Claude Code 自己的登录”；
   - 若有 Codex 任务，Codex 显示版本号；
   - 有一条“1 个任务会等待 Claude Desktop 领取”。
8. [ ] 开始执行。没有依赖的任务按“并行任务数”并发启动，“最近的输出”里能看到各任务调用的工具（`→ Edit …`）。有测试命令的先跑测试；开启内联 EARS 验收门时，下游解锁前会先评审上游改动，不通过时触发原位修复（`KM0_REPAIR`）或跨 Agent 沿升级链重做。
9. [ ] 交给 Claude Desktop 的任务显示“等待领取”和提示。在 Claude Desktop 里新开对话，说“做 KM0 的任务”：
   - 它调用 `km0_next_task`，KM0 里这个任务变成“执行中”；
   - 工作区的 `km0/upstream.md` 包含上游任务的交接说明；
   - 它用 `km0_read_file`、`km0_write_file` 修改，用 `km0_run_tests` 跑测试，最后 `km0_report`；
   - 让它读 `../`、`.git/config` 或 `.git./config`，工具应当拒绝；另一个会话不能读取或回报已由当前会话领取的任务。
10. [ ] 若多个并行分支合并冲突，确认 KM0 自动调度协调 Agent 解决冲突并校验无残留冲突标记后提交合并（若无法解决则中止合并并标为冲突/阻塞）。
11. [ ] 全部结束后显示“已结束”，KM0 把各叶子分支集成为 `km0/<run_id>/final`（如配置了仓库级测试命令则在该分支上验证），结果自动导入。在运行面板里可查看 `final` 差异，并测试一键合并或检出 `km0/<run_id>/final`。
12. [ ] 在仓库里检查：
    - `git branch --list 'km0/*'` 列出每个任务的分支及 `km0/<run_id>/final`；
    - 后面任务的分支包含前面任务的改动；
    - 未手动合并或检出前，当前分支和工作区没有变化（`git status` 干净）。

## 停止和异常

13. [ ] 再执行一次，在等待 Claude Desktop 领取时点“停止”。这个任务和后面的任务标为“已取消”；在 Claude Desktop 里再调用 `km0_next_task`，回答没有等待领取的任务。
14. [ ] 再执行一次，Claude Code 或 Codex 执行中点“停止”。对应子进程结束（任务管理器或 `ps` 里看不到它），任务标为“已取消”。在运行目录创建 `STOP` 文件也应触发同样的优雅停止。
15. [ ] 执行中关闭 KM0 窗口，KM0 先用自己的对话框询问；选“停止并退出”后，没有残留的 `claude` / `codex` 进程。
16. [ ] （Windows）在 Windows 上把第 7–15 步走一遍。

## 记录

把每一步的结果、用的 Claude Code / Claude Desktop / Codex 版本、操作系统和发现的问题，记在这份清单所在 PR 的评论里，或者新开一个 issue。

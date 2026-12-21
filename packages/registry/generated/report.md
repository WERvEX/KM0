# 模型能力先验：构建报告

由 `pnpm --filter @km0/registry build` 生成，不要手改。数据来自各榜单的快照（`data/raw/`），同一份快照总能生成同样的结果。

- 生成时间：2026-12-21T10:26:09Z；最新的榜单数据：2026-12-18
- 模型 349 个：有编码类榜单成绩 171 个，只有综合指数 0 个，没有任何成绩 178 个（按价位估计）
- 观测 483 条；不在 OpenRouter 目录里、只用于连接各榜单尺度的模型 14 个

## 数据来源

| 来源 | 最新条目 | 条目 | 未匹配 | 衡量什么 |
| --- | --- | --- | --- | --- |
| [OpenRouter models (with Artificial Analysis and Design Arena)](https://openrouter.ai/api/v1/models) | 2026-12-18 | 225 | 0 | Model catalog, prices and context windows; Artificial Analysis intelligence, coding, engineering and agentic indices; Design Arena ratings for websites, UI components and web apps (frontend). |
| [Terminal-Bench 4.1](https://www.tbench.ai/) | 2026-12-18 | 74 | 8 | Long tasks in a terminal: building, configuring, debugging systems (deployment and configuration). Rows name the agent, so it also measures agents. |
| [SWE-Bench Pro V2](https://labs.scale.com/leaderboard/swe_bench_pro_public_v2) | 2026-11-06 | 36 | 4 | Long, multi-file changes in professional codebases (backend). The hard subset separates strong models; rows name the agent. |
| [SWE-rebench](https://swe-rebench.com/) | 2026-11-01 | 127 | 19 | Fresh GitHub issues collected after each model's release, in one harness (backend, debugging); its TypeScript tasks inform frontend. |
| [SWE-bench Verified and Multilingual](https://www.swebench.com/) | 2026-02-26 | 133 | 75 | Fixing real GitHub issues (backend, debugging). Verified anchors KM0's ability scale and, through its human time estimates, the difficulty of tasks. |
| [Aider Polyglot](https://raw.githubusercontent.com/Aider-AI/aider/main/aider/website/_data/polyglot_leaderboard.yml) | 2025-10-03 | 69 | 33 | Small coding exercises in six languages, edited through Aider (general coding; older models only). |

## 先验的评估

只用公开数据。留出：每个榜单的成绩分五份轮流隐藏、重新拟合后预测；新模型：2026-08-18 之后发布的 46 个模型只保留 Artificial Analysis 综合指数，其余成绩全部预测。90% 区间覆盖率应在 90% 左右；为此给能力的标准差额外加上 0.00（逻辑尺度）。

- 留出：436 条，覆盖率 92%，平均 |z| 0.72
- 新模型：121 条，覆盖率 57%，平均 |z| 1.56

Terminal-Bench 和 SWE-Bench Pro 的成绩几乎都来自新模型：把新模型的成绩隐藏后，这两列剩下的成绩很少，线性关系估得不准，所以它们在“新模型”一栏的误差和覆盖率偏悲观。正式构建时这些成绩都参与拟合。

| 榜单列 | 留出条数 | 留出误差（RMSE） | 留出覆盖率 | 新模型误差 | 新模型覆盖率 | 排序一致性 τ |
| --- | --- | --- | --- | --- | --- | --- |
| aa_engineering | 51 | 3.4 百分点 | 96% | 16.2 百分点 | 72% | 0.95 |
| aa_intelligence | 47 | 3.2 指数点 | 98% | — | — | 0.98 |
| aider_polyglot | 21 | 15.2 百分点 | 95% | — | — | 0.74 |
| design_arena_frontend | 97 | 104.2 Elo | 96% | 182.1 Elo | 65% | 0.59 |
| swe_pro | 16 | 4.4 百分点 | 94% | 11.1 百分点 | 67% | 0.64 |
| swe_pro_hard | 16 | 20.3 百分点 | 69% | 31.6 百分点 | 67% | 0.56 |
| swe_rebench | 72 | 11.3 百分点 | 89% | 23.2 百分点 | 29% | 0.91 |
| swe_rebench_ts | 20 | 9.0 百分点 | 100% | 18.0 百分点 | 86% | 0.73 |
| swebench_multilingual | 13 | 14.1 百分点 | 85% | — | — | 0.62 |
| swebench_verified | 37 | 13.6 百分点 | 92% | — | — | 0.83 |
| terminal_bench | 46 | 14.1 百分点 | 87% | 41.4 百分点 | 17% | 0.64 |

## 各榜单列的线性关系

y = α + β ·（能力 + 能力偏差 + Agent 修正），以 SWE-bench Verified 的逻辑分数为锚（α=0、β=1）。

| 榜单列 | 条数 | α | β | 残差 σ |
| --- | --- | --- | --- | --- |
| aa_engineering | 51 | -1.09 | 1.43 | 0.20 |
| aa_intelligence | 47 | -1.54 | 1.82 | 0.22 |
| aider_polyglot | 25 | 0.59 | 1.77 | 0.63 |
| design_arena_frontend | 127 | -0.58 | 1.55 | 0.54 |
| swe_pro | 16 | 1.43 | 2.54 | 0.49 |
| swe_pro_hard | 16 | -0.32 | 2.69 | 0.68 |
| swe_rebench | 78 | -0.67 | 1.61 | 0.32 |
| swe_rebench_ts | 20 | -0.49 | 1.80 | 0.51 |
| swebench_multilingual | 13 | 0.22 | 1.08 | 0.37 |
| swebench_verified | 37 | 0.00 | 1.00 | 0.52 |
| terminal_bench | 53 | -2.96 | 3.11 | 0.50 |

## Agent 修正

以 Rasch 难度尺度表示（加在模型能力上）。所有本家 Agent 共享的效应为 0.25 ± 0.28；没有成绩的本家 Agent 用它。

| Agent | 本家厂商 | 本家模型 | 其他模型 | 依据的成绩 |
| --- | --- | --- | --- | --- |
| Claude Code | anthropic | 0.39 ± 0.09 | 0.42 ± 0.12 | 23 |
| Codex | openai | 0.15 ± 0.08 | 0.00 ± 0.68 | 18 |
| Cursor | cursor | 0.25 ± 0.73 | 0.00 ± 0.68 | 0 |
| Pi | — | 0.00 ± 0.68 | 0.00 ± 0.68 | 0 |
| DSH | deepseek | 0.25 ± 0.73 | 0.00 ± 0.68 | 0 |
| ZCode | z-ai | 0.25 ± 0.73 | 0.00 ± 0.68 | 0 |
| Generic | — | 0.00 ± 0.68 | 0.00 ± 0.68 | 0 |
| Grok Build | x-ai | 0.14 ± 0.17 | 0.00 ± 0.68 | 3 |
| Muse Code | meta | 0.32 ± 0.15 | 0.00 ± 0.68 | 4 |
| Antigravity CLI | google | 0.03 ± 0.13 | 0.00 ± 0.68 | 6 |

## 任务难度

SWE-bench Verified 中 38 次 mini-SWE-agent 运行的逐题结果拟合 Rasch 模型。能力尺度到 Rasch 尺度的换算：Rasch 能力 = -0.23 + 1.94 × logit(Verified 解决率)，残差 0.19。KM0 的路由分数按下表对应到难度段。

| 难度段 | KM0 分数 | 难度均值 | 难度标准差 | 题目数 |
| --- | --- | --- | --- | --- |
| lt15m | ≤ 2 | -1.18 | 2.28 | 194 |
| 15m-1h | ≤ 5 | 0.30 | 2.64 | 261 |
| 1h-4h | ≤ 7 | 2.79 | 2.36 | 42 |
| gt4h | ≥ 8 | 3.88 | 2.52 | 3 |

| 参考补丁改动的文件数 | 难度均值 | 题目数 |
| --- | --- | --- |
| 1 | -0.46 | 429 |
| 2 | 2.21 | 49 |
| 3-5 | 3.15 | 20 |
| 6+ | 3.28 | 2 |

没有任何成绩的模型按价位估计：能力 ≈ 0.05 + 0.43 × log10(输出单价，美元/百万 token)，残差 0.51（171 个模型拟合，逻辑尺度）。

## 能力最高的模型：综合编码能力

| 模型 | 能力 | 标准差 | 依据 | 输出单价 |
| --- | --- | --- | --- | --- |
| anthropic/claude-fable-5.2 | 2.06 | 0.23 | 6 条成绩 | $40 |
| openai/gpt-6.3-astra | 2.00 | 0.23 | 6 条成绩 | $40 |
| google/gemini-4-argon | 1.97 | 0.29 | 4 条成绩 | $20 |
| google/gemini-4-neon | 1.96 | 0.23 | 6 条成绩 | $15 |
| openai/gpt-6.2-astra | 1.96 | 0.25 | 4 条成绩 | $40 |
| anthropic/claude-opus-5 | 1.77 | 0.26 | 6 条成绩 | $25 |
| google/gemini-4-carbon | 1.69 | 0.24 | 4 条成绩 | $20 |
| anthropic/claude-opus-5.5 | 1.67 | 0.23 | 6 条成绩 | $20 |
| google/gemini-helium | 1.67 | 0.24 | 3 条成绩 | $7.5 |
| openai/gpt-6.2-sol | 1.63 | 0.23 | 5 条成绩 | $10 |
| anthropic/claude-fable-5.1 | 1.57 | 0.29 | 4 条成绩 | $50 |
| google/gemini-4-hydrogen | 1.45 | 0.24 | 4 条成绩 | $7.5 |
| openai/gpt-6.1-sol | 1.39 | 0.26 | 4 条成绩 | $10 |
| anthropic/claude-sonnet-5.5 | 1.37 | 0.23 | 6 条成绩 | $10 |
| openai/gpt-6-astra | 1.32 | 0.30 | 3 条成绩 | $50 |
| openai/gpt-6-sol | 1.27 | 0.36 | 1 条成绩 | $10 |
| anthropic/claude-fable-5 | 1.26 | 0.28 | 4 条成绩 | $50 |
| openai/gpt-6.1-terra | 1.24 | 0.24 | 3 条成绩 | $5 |
| minimax/minimax-m3.1-flash | 1.21 | 0.40 | 2 条成绩 | $0.6 |
| x-ai/grok-4.5 | 1.16 | 0.28 | 4 条成绩 | $6 |
| openai/gpt-5.5 | 1.13 | 0.38 | 2 条成绩 | $30 |
| meta/muse-wonder | 1.09 | 0.23 | 6 条成绩 | $20 |
| minimax/minimax-m4 | 1.07 | 0.26 | 2 条成绩 | $3.1 |
| openai/gpt-5.6-sol | 1.03 | 0.27 | 5 条成绩 | $30 |
| moonshotai/kimi-k3 | 1.03 | 0.69 | 1 条成绩 | $15.9 |
| moonshotai/kimi-k3:tee | 1.03 | 0.69 | 1 条成绩 | $9.5 |
| meta/muse-spark-open | 1.02 | 0.37 | 3 条成绩 | $4.25 |
| qwen/qwen3.5-397b-a17b | 0.99 | 0.38 | 2 条成绩 | $3 |
| qwen/qwen4-max | 0.98 | 0.24 | 3 条成绩 | $4.275 |
| moonshotai/kimi-k3.1-pro | 0.95 | 0.23 | 6 条成绩 | $8.991 |

## 能力最高的模型：前端

| 模型 | 能力 | 标准差 | 依据 | 输出单价 |
| --- | --- | --- | --- | --- |
| openai/gpt-6.3-astra | 1.83 | 0.49 | 6 条成绩 | $40 |
| openai/gpt-6.2-astra | 1.79 | 0.62 | 4 条成绩 | $40 |
| google/gemini-helium | 1.67 | 1.38 | 3 条成绩 | $7.5 |
| openai/gpt-6.2-sol | 1.60 | 0.61 | 5 条成绩 | $10 |
| anthropic/claude-fable-5.2 | 1.59 | 0.49 | 6 条成绩 | $40 |
| meta/muse-wonder | 1.51 | 0.65 | 6 条成绩 | $20 |
| google/gemini-4-neon | 1.46 | 0.49 | 6 条成绩 | $15 |
| anthropic/claude-opus-5 | 1.43 | 0.51 | 6 条成绩 | $25 |
| google/gemini-4-carbon | 1.41 | 0.65 | 4 条成绩 | $20 |
| mistralai/mistral-5-flash | 1.39 | 0.66 | 3 条成绩 | $0.24 |
| anthropic/claude-sonnet-5.5 | 1.36 | 0.65 | 6 条成绩 | $10 |
| openai/gpt-6-astra | 1.32 | 1.39 | 3 条成绩 | $50 |
| anthropic/claude-opus-5.5 | 1.31 | 0.49 | 6 条成绩 | $20 |
| anthropic/claude-fable-5 | 1.27 | 0.52 | 4 条成绩 | $50 |
| openai/gpt-6-sol | 1.27 | 1.41 | 1 条成绩 | $10 |

## 能力最高的模型：部署与配置

| 模型 | 能力 | 标准差 | 依据 | 输出单价 |
| --- | --- | --- | --- | --- |
| google/gemini-4-carbon | 1.94 | 0.39 | 4 条成绩 | $20 |
| openai/gpt-6.3-astra | 1.93 | 0.38 | 6 条成绩 | $40 |
| google/gemini-4-neon | 1.87 | 0.38 | 6 条成绩 | $15 |
| google/gemini-helium | 1.84 | 0.39 | 3 条成绩 | $7.5 |
| openai/gpt-6.2-astra | 1.77 | 0.40 | 4 条成绩 | $40 |
| openai/gpt-6.2-sol | 1.74 | 0.38 | 5 条成绩 | $10 |
| google/gemini-4-argon | 1.73 | 0.42 | 4 条成绩 | $20 |
| google/gemini-4-hydrogen | 1.73 | 0.39 | 4 条成绩 | $7.5 |
| openai/gpt-6.1-sol | 1.71 | 0.40 | 4 条成绩 | $10 |
| openai/gpt-6-astra | 1.70 | 0.43 | 3 条成绩 | $50 |
| anthropic/claude-fable-5.2 | 1.65 | 0.38 | 6 条成绩 | $40 |
| anthropic/claude-opus-5.5 | 1.63 | 0.38 | 6 条成绩 | $20 |
| anthropic/claude-sonnet-5.5 | 1.56 | 0.38 | 6 条成绩 | $10 |
| openai/gpt-6.1-terra | 1.52 | 0.39 | 3 条成绩 | $5 |
| qwen/qwen4-max | 1.46 | 0.39 | 3 条成绩 | $4.275 |

## 待处理的名字

下列名字没有对上。确实是同一个模型或 Agent 的，写进 `data/aliases.json` 或 `data/agents.json`；目录里没有的旧模型可以不管，出现在两个以上来源的会作为“只用于连接尺度”的模型参与拟合。

| 名字 | 问题 | 来源 | 次数 | 候选 |
| --- | --- | --- | --- | --- |
| `Kimi K3` | 对应多个模型 | terminal-bench, swe-bench-pro | 3 | moonshotai/kimi-k3, moonshotai/kimi-k3:tee |
| `GLM-5.1` | 对应多个模型 | swe-rebench | 2 | z-ai/glm-5.1, z-ai/glm-5.1:tee |
| `GLM-5.3-Flash` | 对应多个模型 | terminal-bench | 2 | z-ai/glm-5.3-flash, z-ai/glm-5.3-flash:tee |
| `Inkling 2 Small` | 对应多个模型 | swe-bench-pro | 2 | thinkingmachines/inkling-2-small, thinkingmachines/inkling-2-small:tee |
| `Qwen3.6-27B` | 对应多个模型 | swe-rebench | 2 | qwen/qwen3.6-27b, qwen/qwen3.6-27b:tee |
| `Qwen4-35B-A3B [xhigh]` | 对应多个模型 | swe-rebench | 2 | qwen/qwen4-35b-a3b, qwen/qwen4-35b-a3b:tee |
| `DeepSeek V4.1 Flash 1017` | 对应多个模型 | terminal-bench | 1 | deepseek/deepseek-v4.1-flash-1017, deepseek/deepseek-v4.1-flash-1017:tee |
| `DeepSeek V4.1 Flash 1214` | 对应多个模型 | terminal-bench | 1 | deepseek/deepseek-v4.1-flash-1214, deepseek/deepseek-v4.1-flash-1214:tee |
| `Gemma 4 31B` | 对应多个模型 | swe-rebench | 1 | google/gemma-4-31b-it, google/gemma-4-31b-it:tee |
| `Inkling Small 2` | 对应多个模型 | terminal-bench | 1 | thinkingmachines/inkling-2-small, thinkingmachines/inkling-2-small:tee |
| `Qwen3.5-27B` | 对应多个模型 | swe-rebench | 1 | qwen/qwen3.5-27b, qwen/qwen3.5-27b:tee |
| `SWE-agent` | 未知的 Agent | swebench | 8 | — |
| `EPAM AI/Run Developer Agent` | 未知的 Agent | swebench | 6 | — |
| `OpenHands` | 未知的 Agent | swebench | 6 | — |
| `RAG baseline` | 未知的 Agent | swebench | 4 | — |
| `Tools` | 未知的 Agent | swebench | 3 | — |
| `Agentless-1.5` | 未知的 Agent | swebench | 2 | — |
| `EntroPO + R2E` | 未知的 Agent | swebench | 2 | — |
| `live-SWE-agent` | 未知的 Agent | swebench | 2 | — |
| `Skywork-SWE-32B` | 未知的 Agent | swebench | 2 | — |
| `Sonar Foundation Agent` | 未知的 Agent | swebench | 2 | — |
| `SWE-Fixer` | 未知的 Agent | swebench | 2 | — |
| `Undisclosed` | 未知的 Agent | swebench | 2 | — |
| `Agentless Lite` | 未知的 Agent | swebench | 1 | — |
| `Agentless Mini` | 未知的 Agent | swebench | 1 | — |
| `AgentScope` | 未知的 Agent | swebench | 1 | — |
| `Aime-coder v1` | 未知的 Agent | swebench | 1 | — |
| `Amazon Nova Premier 1.0` | 未知的 Agent | swebench | 1 | — |
| `AppMap Navie` | 未知的 Agent | swebench | 1 | — |
| `Artemis Agent v2` | 未知的 Agent | swebench | 1 | — |
| `AutoCodeRover` | 未知的 Agent | swebench | 1 | — |
| `AutoCodeRover-v2.0` | 未知的 Agent | swebench | 1 | — |
| `AutoCodeRover-v2.1` | 未知的 Agent | swebench | 1 | — |
| `Bloop` | 未知的 Agent | swebench | 1 | — |
| `CodeShellAgent` | 未知的 Agent | swebench | 1 | — |
| `CodeStory Midwit Agent` | 未知的 Agent | swebench | 1 | — |
| `CodeSweep - SWE-agent` | 未知的 Agent | swebench | 1 | — |
| `DeepSWE-Preview` | 未知的 Agent | swebench | 1 | — |
| `devlo` | 未知的 Agent | swebench | 1 | — |
| `Engine Labs` | 未知的 Agent | swebench | 1 | — |
| `FrogBoss-32B-2510` | 未知的 Agent | swebench | 1 | — |
| `FrogMini-14B-2510` | 未知的 Agent | swebench | 1 | — |
| `GitHub Copilot` | 未知的 Agent | terminal-bench | 1 | — |
| `Harness AI` | 未知的 Agent | swebench | 1 | — |
| `Learn-by-interact` | 未知的 Agent | swebench | 1 | — |
| `Lingxi v1.5` | 未知的 Agent | swebench | 1 | — |
| `Lingxi-v1.5` | 未知的 Agent | swebench | 1 | — |
| `MASAI` | 未知的 Agent | swebench | 1 | — |
| `MCTS-Refine-7B` | 未知的 Agent | swebench | 1 | — |
| `Moatless Tools` | 未知的 Agent | swebench | 1 | — |
| `PatchPilot-v1.1` | 未知的 Agent | swebench | 1 | — |
| `Prometheus-v1.2` | 未知的 Agent | swebench | 1 | — |
| `Prometheus-v1.2.1` | 未知的 Agent | swebench | 1 | — |
| `R2E-Gym` | 未知的 Agent | swebench | 1 | — |
| `SWE-Exp` | 未知的 Agent | swebench | 1 | — |
| `W&B Programmer O1 crosscheck5` | 未知的 Agent | swebench | 1 | — |
| `gemini-2.0-flash` | 没有对应的模型 | swe-rebench, swebench | 2 | — |
| `gemini-2.5-flash` | 没有对应的模型 | swe-rebench, swebench | 2 | — |
| `gemini-2.5-pro` | 没有对应的模型 | swe-rebench, swebench | 2 | — |
| `gemini-3-pro-preview` | 没有对应的模型 | swebench | 2 | — |
| `GLM-4.5` | 没有对应的模型 | swe-rebench, swebench | 2 | — |
| `Kimi K2` | 没有对应的模型 | swe-rebench, aider-polyglot | 2 | — |
| `MiMo V2.5 Pro` | 没有对应的模型 | swe-rebench | 2 | — |
| `Amazon Ergo 1.0` | 没有对应的模型 | terminal-bench | 1 | — |
| `chatgpt-4o-latest (2025-02-15)` | 没有对应的模型 | aider-polyglot | 1 | — |
| `chatgpt-4o-latest (2025-03-29)` | 没有对应的模型 | aider-polyglot | 1 | — |
| `Claude Sonnet 3.5` | 没有对应的模型 | swe-rebench | 1 | — |
| `Claude Sonnet 4` | 没有对应的模型 | swe-rebench | 1 | — |
| `claude-3-5-haiku-20241022` | 没有对应的模型 | aider-polyglot | 1 | — |
| `claude-3-5-sonnet-20241022` | 没有对应的模型 | aider-polyglot | 1 | — |
| `claude-3-7-sonnet-20250219` | 没有对应的模型 | swebench | 1 | — |
| `claude-3-7-sonnet-20250219 (32k thinking tokens)` | 没有对应的模型 | aider-polyglot | 1 | — |
| `claude-3-7-sonnet-20250219 (no thinking)` | 没有对应的模型 | aider-polyglot | 1 | — |
| `claude-4-opus-20250514` | 没有对应的模型 | swebench | 1 | — |
| `claude-4-sonnet-20250514` | 没有对应的模型 | swebench | 1 | — |
| `claude-opus-4-20250514 (32k thinking)` | 没有对应的模型 | aider-polyglot | 1 | — |
| `claude-opus-4-20250514 (no think)` | 没有对应的模型 | aider-polyglot | 1 | — |
| `claude-sonnet-4-20250514 (32k thinking)` | 没有对应的模型 | aider-polyglot | 1 | — |
| `claude-sonnet-4-20250514 (no thinking)` | 没有对应的模型 | aider-polyglot | 1 | — |
| `Codestral 25.01` | 没有对应的模型 | aider-polyglot | 1 | — |
| `command-a-03-2025-quality` | 没有对应的模型 | aider-polyglot | 1 | — |
| `DeepSeek Chat V2.5` | 没有对应的模型 | aider-polyglot | 1 | — |
| `DeepSeek R1` | 没有对应的模型 | aider-polyglot | 1 | — |
| `DeepSeek R1 + claude-3-5-sonnet-20241022` | 没有对应的模型 | aider-polyglot | 1 | — |
| `Devstral-2-123B-Instruct-2512` | 没有对应的模型 | swe-rebench | 1 | — |
| `devstral-2512` | 没有对应的模型 | swebench | 1 | — |
| `Devstral-Small-2-24B-Instruct-2512` | 没有对应的模型 | swe-rebench | 1 | — |
| `devstral-small-2512` | 没有对应的模型 | swebench | 1 | — |
| `Gemini 2.0 Pro exp-02-05` | 没有对应的模型 | aider-polyglot | 1 | — |
| `Gemini 2.5 Pro Preview 03-25` | 没有对应的模型 | aider-polyglot | 1 | — |
| `Gemini 3 Pro Preview` | 没有对应的模型 | swe-rebench | 1 | — |
| `gemini-2.0-flash-exp` | 没有对应的模型 | aider-polyglot | 1 | — |
| `gemini-2.0-flash-thinking-exp-01-21` | 没有对应的模型 | aider-polyglot | 1 | — |
| `gemini-2.5-flash-preview-04-17 (default)` | 没有对应的模型 | aider-polyglot | 1 | — |
| `gemini-2.5-flash-preview-05-20 (24k think)` | 没有对应的模型 | aider-polyglot | 1 | — |
| `gemini-2.5-flash-preview-05-20 (no think)` | 没有对应的模型 | aider-polyglot | 1 | — |
| `gemini-3-pro` | 没有对应的模型 | swebench | 1 | — |
| `gemini-exp-1206` | 没有对应的模型 | aider-polyglot | 1 | — |
| `gpt-4.5-preview` | 没有对应的模型 | aider-polyglot | 1 | — |
| `gpt-5-codex` | 没有对应的模型 | swe-rebench | 1 | — |
| `Grok 3 Beta` | 没有对应的模型 | aider-polyglot | 1 | — |
| `Grok 3 Mini Beta (high)` | 没有对应的模型 | aider-polyglot | 1 | — |
| `Grok 3 Mini Beta (low)` | 没有对应的模型 | aider-polyglot | 1 | — |
| `Grok 4` | 没有对应的模型 | swe-rebench | 1 | — |
| `Grok Code Fast 1` | 没有对应的模型 | swe-rebench | 1 | — |
| `grok-4 (high)` | 没有对应的模型 | aider-polyglot | 1 | — |
| `horizon-alpha` | 没有对应的模型 | swe-rebench | 1 | — |
| `horizon-beta` | 没有对应的模型 | swe-rebench | 1 | — |
| `Kimi K2 Instruct 0905` | 没有对应的模型 | swe-rebench | 1 | — |
| `Kimi K2 Thinking` | 没有对应的模型 | swe-rebench | 1 | — |
| `Kimi-K2-Instruct` | 没有对应的模型 | swebench | 1 | — |
| `Kimi-K2-Thinking` | 没有对应的模型 | swebench | 1 | — |
| `MiniMax M2` | 没有对应的模型 | swe-rebench | 1 | — |
| `MiniMax M2.1` | 没有对应的模型 | swe-rebench | 1 | — |
| `minimax-m2` | 没有对应的模型 | swebench | 1 | — |
| `o1-2024-12-17 (high)` | 没有对应的模型 | aider-polyglot | 1 | — |
| `o1-mini-2024-09-12` | 没有对应的模型 | aider-polyglot | 1 | — |
| `o3` | 没有对应的模型 | aider-polyglot | 1 | — |
| `o3 (high)` | 没有对应的模型 | aider-polyglot | 1 | — |
| `o3 (high) + gpt-4.1` | 没有对应的模型 | aider-polyglot | 1 | — |
| `o3-2025-04-16` | 没有对应的模型 | swe-rebench | 1 | — |
| `o3-20250416` | 没有对应的模型 | swebench | 1 | — |
| `o3-mini (high)` | 没有对应的模型 | aider-polyglot | 1 | — |
| `o3-mini (medium)` | 没有对应的模型 | aider-polyglot | 1 | — |
| `o3-pro (high)` | 没有对应的模型 | aider-polyglot | 1 | — |
| `o4-mini (high)` | 没有对应的模型 | aider-polyglot | 1 | — |
| `o4-mini-2025-04-16` | 没有对应的模型 | swe-rebench | 1 | — |
| `o4-mini-20250416` | 没有对应的模型 | swebench | 1 | — |
| `openhands-lm-32b-v0.1` | 没有对应的模型 | aider-polyglot | 1 | — |
| `Optimus Alpha` | 没有对应的模型 | aider-polyglot | 1 | — |
| `Quasar Alpha` | 没有对应的模型 | aider-polyglot | 1 | — |
| `qwen-max-2025-01-25` | 没有对应的模型 | aider-polyglot | 1 | — |
| `Qwen3 235B A22B diff, no think, Alibaba API` | 没有对应的模型 | aider-polyglot | 1 | — |
| `Qwen3-235B-A22B` | 没有对应的模型 | swe-rebench | 1 | — |
| `QwQ-32B` | 没有对应的模型 | aider-polyglot | 1 | — |
| `QwQ-32B + Qwen 2.5 Coder Instruct` | 没有对应的模型 | aider-polyglot | 1 | — |
| `Step-3.5-Flash` | 没有对应的模型 | swe-rebench | 1 | — |
| `yi-lightning` | 没有对应的模型 | aider-polyglot | 1 | — |

只用于连接尺度的模型：

- `unlisted/2.0 flash gemini`
- `unlisted/2.5 flash gemini`
- `unlisted/2.5 gemini pro`
- `unlisted/3 gemini pro`
- `unlisted/3.5 sonnet`
- `unlisted/3.7 sonnet`
- `unlisted/4 grok`
- `unlisted/4 opus`
- `unlisted/4 sonnet`
- `unlisted/4.5 glm`
- `unlisted/k2 kimi`
- `unlisted/m2 minimax`
- `unlisted/mini o4`
- `unlisted/o3`

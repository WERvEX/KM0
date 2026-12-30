import { isTauri } from "@tauri-apps/api/core";
import {
  ArrowUp,
  ArrowUpRight,
  Boxes,
  Check,
  ChevronDown,
  ChevronRight,
  Circle,
  CircleCheck,
  CircleDashed,
  FileCode2,
  Folder,
  GitBranch,
  Layers,
  ListChecks,
  MessagesSquare,
  PanelLeft,
  Plus,
  Puzzle,
  Route,
  ShieldCheck,
  SquarePen,
  X,
  Zap,
} from "lucide-react";
import { useCallback, useEffect, useRef, useState } from "react";
import { createRoot } from "react-dom/client";
import { Mark } from "./Mark";
import "./style.css";

type Status = "running" | "pending" | "accepted" | "stopped";
type Turn = { id: string; text: string; agent: string; mode: string; status: Status };
type Chat = { id: string; title: string; turns: Turn[] };
const example: Chat = {
  id: "demo",
  title: "优化搜索体验",
  turns: [
    {
      id: "search",
      text: "优化搜索框的输入体验，减少不必要的请求，保留原有交互。",
      agent: "Codex",
      mode: "自动调度",
      status: "pending",
    },
  ],
};
const labels = { running: "模拟执行中", pending: "待验收", accepted: "已验收", stopped: "已停止" };
const integrations = ["KM0 Runner", "TerraceMem"];
const agents = ["Codex", "Claude Code"];
const modes = ["自动调度", "仅规划", "只读问答"];
function load() {
  const initial = { chats: [example], enabled: [] as string[], addons: [] as string[] };
  try {
    return (JSON.parse(localStorage.getItem("km0:studio:1") || "null") as typeof initial | null) ?? initial;
  } catch {
    return initial;
  }
}
function App() {
  const [state, set] = useState(load);
  const { chats, enabled, addons } = state;
  const [id, select] = useState(chats[0]?.id ?? "");
  const [panel, show] = useState("");
  const [wide, toggle] = useState(window.innerWidth > 760);
  const [draft, write] = useState("");
  const [mode, change] = useState(modes[0] as string);
  const [agent, pick] = useState("");
  const [saved, save] = useState(true);
  const input = useRef<HTMLTextAreaElement>(null);
  const feed = useRef<HTMLDivElement>(null);
  const dialog = useRef<HTMLDialogElement>(null);
  const chat = chats.find((c) => c.id === id);
  const all = chats.flatMap((c) => c.turns.map((t) => ({ ...t, chat: c.id })));
  const pending = all.filter((t) => t.status === "pending").length;
  const running = all.find((t) => t.status === "running");
  const update = useCallback((key: string, status: Status) => {
    set((s) => ({
      ...s,
      chats: s.chats.map((c) => ({ ...c, turns: c.turns.map((t) => (t.id === key ? { ...t, status } : t)) })),
    }));
  }, []);
  useEffect(() => {
    try {
      localStorage.setItem("km0:studio:1", JSON.stringify(state));
    } catch {
      save(false);
    }
  }, [state]);
  const active = running?.id;
  useEffect(() => {
    if (!active) return;
    const timeout = setTimeout(() => update(active, "pending"), 1800);
    return () => clearTimeout(timeout);
  }, [active, update]);
  useEffect(() => {
    if (panel) dialog.current?.showModal();
    else dialog.current?.close();
  }, [panel]);
  const last = chat?.turns.at(-1)?.id;
  useEffect(() => {
    if (last && feed.current) feed.current.scrollTop = feed.current.scrollHeight;
  }, [last]);
  function open(key: string) {
    select(key);
    show("");
    write("");
    if (window.innerWidth <= 760) toggle(false);
    input.current?.focus();
  }
  function send() {
    const text = draft.trim();
    if (!text || running) return;
    if (!enabled.length) {
      show("智能体");
      return;
    }
    const chosen = agent && enabled.includes(agent) ? agent : enabled[0];
    if (!chosen) return;
    const t: Turn = {
      id: crypto.getRandomValues(new Uint32Array(4)).join("-"),
      text,
      agent: chosen,
      mode,
      status: "running",
    };
    if (chat) set({ ...state, chats: chats.map((c) => (c === chat ? { ...c, turns: [...c.turns, t] } : c)) });
    else {
      set({ ...state, chats: [{ id: t.id, title: text.slice(0, 22), turns: [t] }, ...chats] });
      select(t.id);
    }
    write("");
  }
  function switchItem(key: "enabled" | "addons", item: string) {
    const list = state[key];
    set({ ...state, [key]: list.includes(item) ? list.filter((x) => x !== item) : [...list, item] });
    if (item === agent) pick("");
  }
  return (
    <div className={wide ? "layout wide" : "layout"}>
      {wide && (
        <>
          <button type="button" className="shade" aria-label="收起菜单" onClick={() => toggle(false)} />
          <aside>
            <div className="brand">
              <Mark /> KM0 <small>Studio</small>
            </div>
            <button type="button" className="new" onClick={() => open("")}>
              <SquarePen />
              新建对话
              <Plus className="end" />
            </button>
            <button type="button" onClick={() => show("任务")}>
              <ListChecks />
              任务{pending > 0 && <b className="count">{pending}</b>}
            </button>
            <button type="button" onClick={() => show("智能体")}>
              <Boxes />
              智能体
            </button>
            <button type="button" onClick={() => show("扩展与记忆")}>
              <Puzzle />
              扩展与记忆
            </button>
            <div className="section">工作区</div>
            <div className="project">
              <Folder /> Workspace <ChevronDown className="end" />
            </div>
            <nav>
              {chats.map((c) => (
                <button type="button" key={c.id} className={c === chat ? "chosen" : ""} onClick={() => open(c.id)}>
                  <span>{c.title}</span>
                  {c.turns.some((t) => t.status === "pending") && <i />}
                </button>
              ))}
            </nav>
            <button className="bottom" type="button" onClick={() => show("扩展与记忆")}>
              <Layers />
              {addons.length ? addons.join(" + ") : "独立模式"}
              <ChevronRight className="end" />
            </button>
          </aside>
        </>
      )}
      <main>
        <header>
          <button type="button" aria-label="侧边栏" onClick={() => toggle(!wide)}>
            <PanelLeft />
          </button>
          <span>{chat?.title || "新建对话"}</span>
          <button type="button" className="pill" onClick={() => show("演示说明")}>
            交互原型
          </button>
        </header>
        <div className="scroll" ref={feed}>
          <article>
            {!chat && (
              <div className="empty">
                <Mark />
                <h1>想一起完成什么？</h1>
                <p>在此演练任务分配和验收，内容只保存在本机浏览器。</p>
                {["梳理项目目录和入口", "为搜索逻辑补充边界测试", "对比两种缓存方案"].map((s) => (
                  <button
                    type="button"
                    key={s}
                    onClick={() => {
                      write(s);
                      input.current?.focus();
                    }}
                  >
                    {s}
                    <ArrowUpRight />
                  </button>
                ))}
              </div>
            )}
            {chat?.turns.map((t) => (
              <section key={t.id}>
                <div className="bubble">{t.text}</div>
                <div className="identity">
                  <Mark /> KM0 <small>{t.id === "search" ? "示例对话" : "本地演练"}</small>
                </div>
                <div className="answer">
                  <p>
                    {t.id === "search"
                      ? "我会把连续输入合并成一次请求。先检查搜索组件，再补上快速输入和清空搜索框的测试。"
                      : t.mode === "仅规划"
                        ? "模拟计划已生成，等待你检查步骤。"
                        : t.mode === "只读问答"
                          ? "只读模式会保留当前文件。此原型仅演示问答的分发过程。"
                          : "以下是一次本地调度演练，不会调用模型或修改文件。"}
                  </p>
                  <details open className="plan">
                    <summary>
                      <ListChecks />
                      任务进度 <small>{labels[t.status]}</small>
                      <ChevronDown />
                    </summary>
                    {[
                      "分析需求与影响范围",
                      t.mode === "仅规划"
                        ? "拟定实施步骤"
                        : t.mode === "只读问答"
                          ? "整理回答"
                          : t.id === "search"
                            ? "为搜索输入添加 300 ms 防抖"
                            : "处理任务",
                      t.id === "search" ? "验证快速输入与清空行为" : "复核结果",
                    ].map((label, i) => {
                      const Icon =
                        i === 0 || t.status === "accepted" || t.status === "pending"
                          ? CircleCheck
                          : t.status === "running" && i === 1
                            ? CircleDashed
                            : Circle;
                      return (
                        <div className="step" key={label}>
                          <Icon className={Icon === CircleDashed ? "spin" : ""} />
                          {label}
                          <small>{i === 1 ? t.agent : "KM0"}</small>
                        </div>
                      );
                    })}
                  </details>
                  {t.id === "search" && (
                    <details className="diff">
                      <summary>
                        <FileCode2 />
                        SearchBox.tsx <strong>+4</strong>
                        <em>−1</em>
                        <ChevronDown />
                      </summary>
                      <pre>
                        <del>- search(query)</del>
                        {"\n"}+ const timer = setTimeout(() =&gt; {"{"}
                        {"\n"}+ search(query){"\n"}+ {"}"}, 300){"\n"}+ return () =&gt; clearTimeout(timer)
                      </pre>
                    </details>
                  )}
                  {t.status === "pending" ? (
                    <div className="actions">
                      <button className="primary" type="button" onClick={() => update(t.id, "accepted")}>
                        <Check />
                        验收通过
                      </button>
                      <button
                        type="button"
                        onClick={() => {
                          write(`请重新检查：${t.text}`);
                          input.current?.focus();
                        }}
                      >
                        提出修改
                      </button>
                    </div>
                  ) : t.status === "running" ? (
                    <button type="button" onClick={() => update(t.id, "stopped")}>
                      停止演练
                    </button>
                  ) : (
                    <p className="result">
                      <ShieldCheck />
                      {labels[t.status]}
                    </p>
                  )}
                </div>
              </section>
            ))}
          </article>
        </div>
        <footer>
          <div className="composer">
            <textarea
              ref={input}
              aria-label="消息"
              placeholder="描述任务，或继续追问…"
              value={draft}
              onChange={(e) => write(e.target.value)}
              onKeyDown={(e) => {
                if (e.key === "Enter" && !e.shiftKey && !e.nativeEvent.isComposing) {
                  e.preventDefault();
                  send();
                }
              }}
            />
            <div className="bar">
              <label>
                <Route />
                <select aria-label="调度模式" value={mode} onChange={(e) => change(e.target.value)}>
                  {modes.map((m) => (
                    <option key={m}>{m}</option>
                  ))}
                </select>
              </label>
              {enabled.length ? (
                <label>
                  <Zap />
                  <select aria-label="选择智能体" value={agent} onChange={(e) => pick(e.target.value)}>
                    <option value="">默认智能体</option>
                    {enabled.map((a) => (
                      <option key={a}>{a}</option>
                    ))}
                  </select>
                </label>
              ) : (
                <button type="button" onClick={() => show("智能体")}>
                  <Plus />
                  配置智能体
                </button>
              )}
              <button
                type="button"
                aria-label="发送"
                className="send primary"
                disabled={!draft.trim() || !!running}
                onClick={send}
              >
                <ArrowUp />
              </button>
            </div>
          </div>
          <div className="note">
            <GitBranch /> Workspace <span>{saved ? "仅模拟 · 不调用真实模型" : "无法保存 · 仅本次会话有效"}</span>
          </div>
        </footer>
      </main>
      <dialog ref={dialog} onCancel={() => show("")}>
        <header>
          {panel}
          <button type="button" aria-label="关闭" className="end" onClick={() => show("")}>
            <X />
          </button>
        </header>
        {panel === "任务" ? (
          all.map((t) => (
            <button className="row" type="button" key={t.id} onClick={() => open(t.chat)}>
              <MessagesSquare />
              <span>{t.text}</span>
              <small>{labels[t.status]}</small>
            </button>
          ))
        ) : panel === "演示说明" ? (
          <p>
            这里使用虚构的任务和变更，演练聊天、调度和验收。不会启动智能体、访问文件或发送网络请求。请勿输入敏感信息。
          </p>
        ) : (
          <>
            <p>
              {panel === "智能体"
                ? "演示专用。默认使用首个启用的智能体，可在输入框下方手动指定。"
                : "独立模式保留对话与任务记录。以下开关只预览组合方式，不连接外部服务。"}
            </p>
            {(panel === "智能体" ? agents : integrations).map((item) => {
              const key = panel === "智能体" ? "enabled" : "addons";
              return (
                <button
                  type="button"
                  key={item}
                  className="row"
                  role="switch"
                  aria-checked={state[key].includes(item)}
                  onClick={() => switchItem(key, item)}
                >
                  {item}
                  <span className="switch" />
                </button>
              );
            })}
            {panel === "扩展与记忆" && (
              <p>
                {addons.includes("TerraceMem") ? "记忆预览 · 项目偏好：保持原有交互。" : "长期记忆已关闭"}
                <br />
                {addons.includes("KM0 Runner") ? "执行预览 · 扩展调度" : "内置调度"}
              </p>
            )}
          </>
        )}
      </dialog>
    </div>
  );
}
const root = createRoot(document.getElementById("root") as HTMLElement);
if (isTauri()) {
  import("./Desktop").then(({ Desktop }) => root.render(<Desktop />));
} else root.render(<App />);

import { invoke } from "@tauri-apps/api/core";
import { useRef, useState } from "react";

type Client = { name: string; path: string | null };

export function Handoff({ draft, disabled, runner }: { draft: string; disabled: boolean; runner: boolean }) {
  const dialog = useRef<HTMLDialogElement>(null);
  const [clients, list] = useState<Client[]>([]);
  const [notice, report] = useState("");
  const [busy, lock] = useState(false);
  const [client, choose] = useState("OpenCode");
  const [model, setModel] = useState("");
  const [question, edit] = useState("");
  const [threads, save] = useState<Record<string, [string, string]>>({});
  const current = threads[client];
  async function request(action: "new" | "send" | "refresh") {
    lock(true);
    report("正在等待 " + client + "…");
    try {
      const result = await invoke<[string, string]>("bridge_turn", {
        client, model: model.trim(), prompt: question, action, session: current?.[0] ?? null,
      });
      save({ ...threads, [client]: result });
      if (action !== "refresh") edit("");
      report("");
    } catch (e) {
      report(String(e));
    } finally {
      lock(false);
    }
  }
  if (!navigator.userAgent.includes("Windows")) return null;

  async function inspect() {
    dialog.current?.showModal();
    edit(draft);
    report("");
    list([]);
    lock(true);
    try {
      list(await invoke<Client[]>("desktop_clients"));
      if (!model) {
        const ids = await invoke<string[]>("cached_codex_models").catch(() => []);
        setModel(ids[0] ?? "");
      }
    } catch (e) {
      report(String(e));
    } finally {
      lock(false);
    }
  }

  async function transfer({ name, path }: Client) {
    lock(true);
    report("");
    let copied = false;
    try {
      await navigator.clipboard.writeText(draft);
      copied = true;
      if (path) await invoke("open_client", { name, expected: path });
      report(`已复制。请在 ${name} 核对项目后粘贴并发送。`);
    } catch (e) {
      report(copied ? `已复制，请手动打开客户端。启动失败 ${e}` : `复制失败 ${e}`);
    } finally {
      lock(false);
    }
  }

  return (
    <>
      <button type="button" disabled={disabled || busy} onClick={inspect}>桌面交接</button>
      <dialog className="bridge-dialog" ref={dialog} aria-label="桌面交接" onCancel={(e) => { if (busy) e.preventDefault(); }}>
        <header>桌面交接<button type="button" disabled={busy} onClick={() => dialog.current?.close()}>关闭</button></header>
        <fieldset disabled={busy || disabled} onKeyDown={(e) => e.stopPropagation()}>
          <legend>直接对话 · 当前项目</legend>
          <select aria-label="客户端" value={client} onChange={(e) => { choose(e.target.value); report(""); }}>
            <option>OpenCode</option><option>Codex</option>
          </select>
          {client === "Codex" && <input aria-label="Codex 模型" placeholder="模型 ID" value={model} onChange={(e) => setModel(e.target.value)} />}
          <p>{client === "Codex" ? "只读 App Server，发送前请核对模型。" : "使用 OpenCode 默认模型和权限，可能直接修改当前项目，未经 KM0 副本审阅。"} 请求可能计费。</p>
          <textarea aria-label="直接对话内容" value={question} onChange={(e) => edit(e.target.value)} placeholder="输入问题或追问" />
          <button type="button" disabled={!question.trim()} onClick={() => request("new")}>新建并发送</button>
          {current && <>
            <button type="button" disabled={!question.trim()} onClick={() => request("send")}>继续发送</button>
            <button type="button" onClick={() => request("refresh")}>刷新最新回复</button>
            <small>{current[0]}</small>
            <pre>{current[1]}</pre>
          </>}
        </fieldset>
        <p role="status">{notice}</p>
        <details><summary>手动交接 · 复制主输入框草稿</summary>
        {!draft.trim() && <p>请先在输入框填写任务。</p>}
        {clients.map((c) => (
          <div key={c.name} className="handoff-client">
            <strong>{c.name}</strong>
            <button type="button" disabled={disabled || busy || !draft.trim()} onClick={() => transfer(c)}>
              {c.path ? "复制并打开" : "仅复制"}
            </button>
            <small>{c.path ?? "未定位启动文件，请手动切换"}</small>
          </div>
        ))}
        </details>
        <p>KM0 Runner · {runner ? "已配置调度入口" : "未配置调度入口"}</p>
      </dialog>
    </>
  );
}

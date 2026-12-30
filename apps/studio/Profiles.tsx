import { invoke } from "@tauri-apps/api/core";
import { Plus, Trash2 } from "lucide-react";
import { useState } from "react";

import { importScores, type Profile } from "./scores";

type Config = { primary: string; profiles: Record<string, Profile> };
export type Settings = {
  profile_error?: string | null;
  fallback: string | null;
  fallback_error: string | null;
  runner: boolean;
  memory: boolean;
  destination: string | null;
  checks: { id: string; label: string }[];
  project: string;
  external: boolean;
  config: Config | null;
};
type ToolInfo = { name: "git" | "codex" | "claude"; executable: string | null; entry: string | null; hint: string };
function Diagnostics() {
  const [tools, show] = useState<ToolInfo[]>([]);
  const [checking, check] = useState(false);
  const [error, fail] = useState("");
  async function refresh() {
    check(true);
    fail("");
    show([]);
    try {
      show(await invoke<ToolInfo[]>("doctor"));
    } catch (e) {
      fail(String(e));
    } finally {
      check(false);
    }
  }
  return (
    <section className="tool-check" aria-label="本机工具检查">
      <button type="button" disabled={checking} onClick={refresh}>
        {checking ? "检查中…" : tools.length ? "重新检查" : "检查本机工具"}
      </button>
      <div aria-live="polite">
        {error}
        {tools.map((tool) => (
          <div key={tool.name}>
            <strong>{{ git: "Git", codex: "Codex", claude: "Claude Code" }[tool.name]}</strong>
            {tool.executable ? (
              <details>
                <summary>已找到 · {tool.entry ? "Node.js 入口" : "查看路径"}</summary>
                <code>{tool.executable}</code>
                {tool.entry && <code>{tool.entry}</code>}
              </details>
            ) : (
              <span>未找到 · {tool.hint}</span>
            )}
          </div>
        ))}
        {tools.length > 0 && (
          <p>
            优先检查 PATH，Windows 也会查找 Codex 桌面版附带的唯一 CLI。不启动工具或验证登录。若终端能找到而这里找不到，请从该终端启动
            Studio，或更新系统 PATH 后重新登录桌面。
          </p>
        )}
      </div>
    </section>
  );
}
export function Profiles({ settings, onSave }: { settings: Settings; onSave: (s: Settings) => void }) {
  const [repair, allowRepair] = useState(false);
  const [models, setModels] = useState<string[]>([]);
  const [modelStatus, setModelStatus] = useState("");
  const [snapshot, paste] = useState("");
  const [notice, notify] = useState("");
  const [profiles, set] = useState(() => Object.entries(settings.config?.profiles ?? {}));
  const [primary, select] = useState(settings.config?.primary ?? "");
  const [error, fail] = useState("");
  const [busy, lock] = useState(false);
  const enabled = profiles.filter(([, p]) => p.enabled);
  const lead = enabled.find(([id]) => id === primary)?.[0] ?? enabled[0]?.[0] ?? "";
  function patch(id: string, fields: Partial<Profile>) {
    set(profiles.map(([key, p]) => [key, key === id ? { ...p, ...fields } : p]));
  }
  async function readVersion(id: string, p: Profile) {
    lock(true);
    fail("");
    try {
      const version = await invoke<string>("harness_version", { name: p.agent });
      if (version !== p.harness_version)
        patch(id, { harness_version: version, prior: undefined, prior_source: undefined });
      notify(`${p.agent} · ${version}，保存后生效`);
    } catch (e) {
      fail(String(e));
    } finally {
      lock(false);
    }
  }
  async function save() {
    if (
      profiles.some(([, p]) => p.prior !== undefined && (!Number.isInteger(p.prior) || p.prior < 0 || p.prior > 100))
    ) {
      fail("初始参考分需填写 0 至 100 的整数");
      return;
    }
    lock(true);
    try {
      const config = { primary: lead, profiles: Object.fromEntries(profiles) };
      onSave(await invoke<Settings>("configure", { config, repair }));
    } catch (e) {
      fail(String(e));
    } finally {
      lock(false);
    }
  }
  return (
    <>
      <p>只启用你已安装、已登录的本机 CLI。使用其现有账户和计费设置。模型 ID 请与 CLI 保持一致。</p>
      <Diagnostics />
      <button type="button" onClick={async () => {
        try {
          const ids = await invoke<string[]>("cached_codex_models");
          setModels(ids);
          setModelStatus(`已读取 ${ids.length} 个本机缓存项，点击 Codex 模型栏选择。实际权限以服务端为准。`);
        } catch (e) {
          setModels([]);
          setModelStatus(String(e));
        }
      }}>读取 Codex 模型缓存</button>
      <small role="status">{modelStatus}</small>
      <datalist id="codex-models">
        {models.map((id) => <option key={id} value={id} />)}
      </datalist>
      {settings.fallback && <p>问答失败后可手动使用 API 兜底 · {settings.fallback}</p>}
      {settings.fallback_error && <p role="alert">{settings.fallback_error}</p>}
      <details>
        <summary>从磁盘重新载入配置</summary>
        <p>放弃此面板未保存的更改，并使用磁盘上最新的智能体配置。</p>
        <button
          type="button"
          disabled={busy}
          onClick={async () => {
            lock(true);
            try {
              onSave(await invoke<Settings>("settings"));
            } catch (e) {
              fail(String(e));
            } finally {
              lock(false);
            }
          }}
        >
          确认重新载入
        </button>
      </details>
      {settings.profile_error && (
        <div className="native-notice">
          <p role="alert">{settings.profile_error}</p>
          {!settings.external && (
            <label>
              <input type="checkbox" checked={repair} disabled={busy} onChange={(e) => allowRepair(e.target.checked)} />
              保存时先在同目录保留原文件（profiles.invalid-时间戳.json），再用新配置重建。备份失败将停止保存。
            </label>
          )}
        </div>
      )}
      <fieldset disabled={busy || settings.external || (!!settings.profile_error && !repair)}>
        {!settings.external && (
          <details>
            <summary>导入模型评分快照</summary>
            <p>只替换 CLI、版本和模型 ID 完全一致的已启用配置的初始分。请核对来源和分值，保存后生效。</p>
            <textarea
              aria-label="评分快照 JSON"
              value={snapshot}
              maxLength={65536}
              placeholder='{"version":1,"source":"Lab","date":"2026-01-01","scores":[{"agent":"codex","model":"model-id","score":80}]}'
              onChange={(e) => {
                paste(e.target.value);
                notify("");
              }}
            />
            <button
              type="button"
              disabled={!snapshot.trim()}
              onClick={() => {
                try {
                  const { next, count } = importScores(snapshot, profiles);
                  set(next);
                  paste("");
                  notify(`已填入 ${count} 个配置，请核对并保存`);
                } catch (e) {
                  notify(e instanceof SyntaxError ? "无法解析快照 JSON" : String(e));
                }
              }}
            >
              填入初始分
            </button>
            <p role="status">{notice}</p>
          </details>
        )}
        {profiles.map(([id, p]) => (
          <div key={id} className="profile">
            <div className="bar">
              <select
                aria-label="本机工具"
                value={p.agent}
                onChange={(e) =>
                  patch(id, {
                    prior_source: undefined,
                    prior: undefined,
                    harness_version: undefined,
                    agent: e.target.value as Profile["agent"],
                  })
                }
              >
                <option value="codex">Codex</option>
                <option value="claude">Claude Code</option>
              </select>
              <label>
                <input type="checkbox" checked={p.enabled} onChange={(e) => patch(id, { enabled: e.target.checked })} />
                启用
              </label>
              <label>
                <input
                  type="radio"
                  name="lead"
                  disabled={!p.enabled}
                  checked={lead === id}
                  onChange={() => select(id)}
                />
                主模型
              </label>
              <button
                type="button"
                className="end"
                aria-label="移除配置"
                onClick={() => set(profiles.filter(([key]) => id !== key))}
              >
                <Trash2 />
              </button>
            </div>
            <details>
              <summary>CLI 版本 · {p.harness_version ?? "未记录"}</summary>
              <small>运行本机 {p.agent} --version。更改版本将清空初始分，按新版本单独统计。升级后请重新读取。</small>
              <button type="button" onClick={() => readVersion(id, p)}>
                读取版本
              </button>
              {p.harness_version && (
                <button
                  type="button"
                  onClick={() => patch(id, { harness_version: undefined, prior: undefined, prior_source: undefined })}
                >
                  取消版本区分
                </button>
              )}
            </details>
            <input
              type="text"
              aria-label="模型 ID"
              list={p.agent === "codex" ? "codex-models" : undefined}
              placeholder="模型 ID"
              value={p.model}
              onChange={(e) => patch(id, { prior_source: undefined, prior: undefined, model: e.target.value.trim() })}
            />
            <input
              type="text"
              aria-label="擅长领域"
              placeholder="擅长领域，例如 Rust、前端（可选）"
              value={p.strengths}
              onChange={(e) => patch(id, { strengths: e.target.value })}
            />
            <input
              type="number"
              min={0}
              max={100}
              step={1}
              aria-label="初始参考分"
              placeholder="初始参考分 0–100（可选，可参考 ModelDial）"
              value={p.prior ?? ""}
              onChange={(e) =>
                patch(id, {
                  prior_source: undefined,
                  prior: e.target.value === "" ? undefined : Number(e.target.value),
                })
              }
            />
            {p.prior_source && <small>{p.prior_source}</small>}
          </div>
        ))}
        {!settings.external && (
          <div className="bar">
            <button
              type="button"
              onClick={() =>
                set([
                  ...profiles,
                  [
                    crypto.getRandomValues(new Uint32Array(3)).join("-"),
                    { agent: "codex", model: "", strengths: "", enabled: false },
                  ],
                ])
              }
            >
              <Plus />
              添加配置
            </button>
            <button className="primary end" disabled={profiles.some(([, p]) => !p.model)} type="button" onClick={save}>
              保存配置
            </button>
          </div>
        )}
      </fieldset>
      {settings.external && <p>配置由 KM0_PROFILES 文件管理。</p>}
      {error && <p role="alert">{error}</p>}
    </>
  );
}

import { invoke } from "@tauri-apps/api/core";
import { useCallback, useEffect, useRef, useState } from "react";

const preference = "km0.studio.autoUpdateCheck";
type Info = [version: string, source: string | null, reason: string | null];
type Release = [version: string, notes: string];

function automatic() {
  try {
    return localStorage.getItem(preference) === "yes";
  } catch {
    return false;
  }
}

export function Updates({ blocked }: { blocked: boolean }) {
  const [info, show] = useState<Info>();
  const [release, offer] = useState<Release>();
  const [busy, lock] = useState(false);
  const [status, report] = useState("");
  const [ready, stage] = useState(false);
  const [confirm, ask] = useState(false);
  const [auto, toggle] = useState(automatic);
  const checked = useRef(false);
  const check = useCallback(async () => {
    checked.current = true;
    lock(true);
    report("正在检查…");
    stage(false);
    offer(undefined);
    ask(false);
    try {
      const next = await invoke<Release | null>("check_update");
      offer(next ?? undefined);
      report(next ? "发现新版本" : "已是最新版本");
    } catch (e) {
      report(String(e));
    } finally {
      lock(false);
    }
  }, []);
  useEffect(() => {
    let closed = false;
    let timer: number | undefined;
    invoke<Info>("update_info")
      .then((result) => {
        if (closed) return;
        show(result);
        if (result[1] && automatic())
          timer = window.setTimeout(() => {
            if (!checked.current && automatic()) void check();
          }, 8000);
      })
      .catch(() => report("无法读取版本信息"));
    return () => {
      closed = true;
      clearTimeout(timer);
    };
  }, [check]);
  async function proceed() {
    if (!release) return;
    if (ready && !confirm) {
      ask(true);
      return;
    }
    lock(true);
    report(ready ? "正在安装…" : "下载并验证签名中…");
    try {
      await invoke(ready ? "install_update" : "download_update", { version: release[0] });
      if (ready) {
        offer(undefined);
        report("已安装，请重新启动 Studio");
      } else {
        stage(true);
        report("已验证安装包签名和版本");
      }
    } catch (e) {
      report(String(e));
    } finally {
      lock(false);
      ask(false);
    }
  }
  return (
    <details className="studio-updates">
      <summary>
        Studio {info?.[0]} {release && ` · 可更新至 ${release[0]}`}
      </summary>
      {info?.[2] && <p>{info[2]}</p>}
      {info?.[1] && (
        <>
          <p>{info[1]}</p>
          <label>
            <input
              type="checkbox"
              checked={auto}
              onChange={(e) => {
                try {
                  localStorage.setItem(preference, e.target.checked ? "yes" : "no");
                  toggle(e.target.checked);
                } catch {
                  report("无法保存启动检查偏好");
                }
              }}
            />
            启动后检查更新
          </label>
          <button type="button" disabled={busy} onClick={check}>
            检查更新
          </button>
          {release && (
            <>
              <p>{release[1]}</p>
              {ready && blocked ? (
                <p>请先处理本窗口的草稿、任务、待审修改或保存问题。</p>
              ) : (
                confirm && <p>请关闭其他 Studio 窗口。安装后需手动重新打开，重启后无法撤销上次写入。</p>
              )}
              <button type="button" disabled={busy || (ready && blocked)} onClick={proceed}>
                {confirm ? "确认安装" : ready ? "安装更新" : "下载更新"}
              </button>
              {confirm && (
                <button type="button" disabled={busy} onClick={() => ask(false)}>
                  取消
                </button>
              )}
            </>
          )}
        </>
      )}
      <p role="status">{status}</p>
    </details>
  );
}

import { Channel, invoke } from "@tauri-apps/api/core";
import { useEffect, useLayoutEffect, useRef, useState } from "react";
import type { HistoryStore } from "./history";

type Props = {
  store: HistoryStore;
  risks: string[];
  running: boolean;
  working: boolean;
  stop: () => Promise<void>;
};
export function CloseGuard({ store, risks, running, working, stop }: Props) {
  const dialog = useRef<HTMLDialogElement>(null);
  const handler = useRef<() => void>(() => {});
  const [error, report] = useState("");
  const closing = useRef(false);
  async function finish() {
    if (closing.current) return;
    closing.current = true;
    try {
      await invoke("finish_close");
    } catch (e) {
      closing.current = false;
      report(String(e));
      dialog.current?.showModal();
    }
  }
  useLayoutEffect(() => {
    handler.current = () => {
      if (working || risks.length || store.writing || store.warning) {
        if (!dialog.current?.open) dialog.current?.showModal();
      } else void finish();
    };
  });
  useEffect(() => {
    const events = new Channel<null>();
    events.onmessage = () => handler.current();
    invoke("watch_close", { events }).catch((e) => report(String(e)));
  }, []);
  return (
    <>
      {error && (
        <div role="alert" className="native-notice">
          {error}
        </div>
      )}
      <dialog aria-label="关闭工作区" ref={dialog} className="close-guard">
        <h3>关闭工作区？</h3>
        {risks.length > 0 && (
          <>
            <p>关闭后以下内容将丢失</p>
            <ul>
              {risks.map((item) => (
                <li key={item}>{item}</li>
              ))}
            </ul>
          </>
        )}
        {store.warning && <p role="alert">部分对话可能未保存。请先保留需要的内容。</p>}
        {(working || store.writing > 0) && <p role="status">正在处理任务或保存记录，请等待完成。</p>}
        {error && <p role="alert">{error}</p>}
        <div className="bar">
          <button type="button" onClick={() => dialog.current?.close()}>
            返回工作区
          </button>
          {running ? (
            <button
              type="button"
              onClick={() => {
                dialog.current?.close();
                void stop();
              }}
            >
              停止任务并返回
            </button>
          ) : (
            <button type="button" disabled={working || store.writing > 0} onClick={finish}>
              确认关闭
            </button>
          )}
        </div>
      </dialog>
    </>
  );
}

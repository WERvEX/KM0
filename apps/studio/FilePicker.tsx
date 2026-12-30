import { invoke } from "@tauri-apps/api/core";
import { FolderOpen, Search, X } from "lucide-react";
import { useRef, useState } from "react";

export function FilePicker({
  limit,
  value,
  change,
  disabled,
}: {
  limit: number;
  value: string;
  change: (paths: string) => void;
  disabled: boolean;
}) {
  const dialog = useRef<HTMLDialogElement>(null);
  const [files, load] = useState<string[]>([]);
  const [query, search] = useState("");
  const [checked, select] = useState<string[]>([]);
  const [message, note] = useState("");
  async function show() {
    search("");
    select([
      ...new Set(
        value
          .split("\n")
          .map((x) => x.trim().replaceAll("\\", "/"))
          .filter(Boolean),
      ),
    ]);
    load([]);
    note("读取 Git 文件列表…");
    dialog.current?.showModal();
    try {
      const paths = await invoke<string[]>("project_files");
      load(paths);
      note(paths.length ? "" : "没有可选的已跟踪文件");
    } catch (e) {
      note(String(e));
    }
  }
  const matches = files.filter(
    (path) => !checked.includes(path) && path.toLowerCase().includes(query.toLowerCase().trim()),
  );
  return (
    <>
      <button type="button" disabled={disabled} onClick={show}>
        <FolderOpen />
        选文件
      </button>
      <dialog ref={dialog} className="picker" aria-label="选择项目文件">
        <header>
          选择文件{" "}
          <small>
            {checked.length} / {limit}
          </small>
          <button className="end" type="button" aria-label="关闭文件选择" onClick={() => dialog.current?.close()}>
            <X />
          </button>
        </header>
        <label>
          <Search />
          <input
            type="search"
            placeholder="按路径或文件名筛选"
            value={query}
            onChange={(e) => search(e.target.value)}
          />
        </label>
        <div className="choices">
          {[...checked, ...matches.slice(0, 100)].map((path) => (
            <label key={path}>
              <input
                type="checkbox"
                checked={checked.includes(path)}
                disabled={!checked.includes(path) && checked.length >= limit}
                onChange={(e) => select(e.target.checked ? [...checked, path] : checked.filter((x) => x !== path))}
              />
              {path}
            </label>
          ))}
          {message ||
            (!matches.length ? "没有更多匹配文件" : matches.length > 100 ? "显示前 100 项，请缩小搜索范围" : "")}
        </div>
        <small>仅列出 Git 跟踪的非隐藏路径。发送时检查文本格式与大小。</small>
        <div className="actions">
          <button type="button" onClick={() => select([])}>
            清空选择
          </button>
          <button
            type="button"
            className="primary end"
            disabled={checked.length > limit}
            onClick={() => {
              change(checked.join("\n"));
              dialog.current?.close();
            }}
          >
            确认选择
          </button>
        </div>
      </dialog>
    </>
  );
}

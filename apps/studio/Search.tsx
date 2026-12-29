import { ArrowUpRight, Search } from "lucide-react";
import { useEffect, useMemo, useRef, useState } from "react";
import type { Thread } from "./Desktop";

export function Highlight({ value, query }: { value: string; query?: string }) {
  if (!query) return value;
  const start = value.toLowerCase().indexOf(query.toLowerCase());
  if (start < 0) return value;
  return (
    <>
      {value.slice(0, start)}
      <mark>{value.slice(start, start + query.length)}</mark>
      {value.slice(start + query.length)}
    </>
  );
}

function matches(threads: Thread[], query: string) {
  const needle = query.toLowerCase();
  if (!needle) return [];
  return threads.flatMap((c) =>
    c.turns
      .flatMap((t, index) => {
        for (const value of [t.text, t.path, t.answer, t.error, t.critique, t.fallback]) {
          if (!value) continue;
          const at = value.toLowerCase().indexOf(needle);
          if (at < 0) continue;
          const start = Math.max(0, at - 9);
          return [
            {
              thread: c.id,
              title: c.turns[0]?.text,
              index,
              id: t.id,
              snippet: (start ? "…" : "") + value.slice(start, at + needle.length + 40),
            },
          ];
        }
        return [];
      })
      .reverse(),
  );
}

export function SearchBox({
  value,
  change,
  expand,
}: {
  value: string;
  change: (v: string) => void;
  expand: (open: boolean) => void;
}) {
  const ref = useRef<HTMLInputElement>(null);
  useEffect(() => {
    const shortcut = (e: KeyboardEvent) => {
      if (
        e.isComposing ||
        e.altKey ||
        e.shiftKey ||
        !(e.ctrlKey || e.metaKey) ||
        e.key.toLowerCase() !== "k" ||
        document.querySelector("dialog[open]")
      )
        return;
      e.preventDefault();
      expand(true);
      requestAnimationFrame(() => {
        ref.current?.focus();
        ref.current?.select();
      });
    };
    window.addEventListener("keydown", shortcut);
    return () => window.removeEventListener("keydown", shortcut);
  }, [expand]);
  return (
    <label className="filter">
      <Search />
      <input
        type="search"
        ref={ref}
        aria-label="搜索对话"
        aria-keyshortcuts="Control+k Meta+k"
        placeholder="搜索对话与文件"
        value={value}
        onChange={(e) => change(e.target.value)}
        onKeyDown={(e) => {
          if (e.nativeEvent.isComposing) return;
          if (e.key === "Escape") {
            e.preventDefault();
            change("");
          }
          if (value.trim() && (e.key === "Enter" || e.key === "ArrowDown")) {
            e.preventDefault();
            const hit = document.querySelector<HTMLButtonElement>(".search-hit");
            if (e.key === "Enter") hit?.click();
            else hit?.focus();
          }
        }}
      />
      {!value && <kbd>Ctrl K</kbd>}
    </label>
  );
}

export function SearchResults({
  threads,
  query,
  jump,
  selected,
}: {
  threads: Thread[];
  query: string;
  jump: (thread: string, id: string) => void;
  selected?: string;
}) {
  const [count, more] = useState(30);
  const hits = useMemo(() => matches(threads, query), [threads, query]);
  return (
    <>
      <small role="status" className="hit-count">
        {hits.length ? `找到 ${hits.length} 条记录` : "没有匹配的对话"}
      </small>
      {hits.slice(0, count).map((h) => (
        <button
          type="button"
          className={`search-hit ${selected === h.id ? "chosen" : ""}`}
          key={h.id}
          onClick={() => jump(h.thread, h.id)}
        >
          <span>
            <small>
              第 {h.index + 1} 轮 · {h.title?.slice(0, 40)}
            </small>
            <Highlight query={query} value={h.snippet} />
          </span>
          <ArrowUpRight />
        </button>
      ))}
      {hits.length > count && (
        <button type="button" onClick={() => more(count + 30)}>
          更多匹配
        </button>
      )}
    </>
  );
}

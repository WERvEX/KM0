import { ArrowDownRight, ChevronDown, ShieldCheck } from "lucide-react";
import { memo, useMemo, useRef, useState } from "react";

export const operations = { edit: "修改", create: "新增", mixed: "修改并新增", delete: "删除" };
export type Change = { operation: Exclude<keyof typeof operations, "mixed">; name: string; diff: string };

function describe(change: Change) {
  const lines = change.diff.split("\n").slice(2);
  if (lines.at(-1) === "") lines.pop();
  let added = 0;
  let removed = 0;
  for (const line of lines) {
    if (line.startsWith("+")) added++;
    if (line.startsWith("-")) removed++;
  }
  const path = change.name.toLowerCase();
  const verification =
    /(^|\/)(tests?|__tests__|specs?)(\/|$)|(^|\/)test_[^/]+$|[._-](test|spec)s?\.[^/]+$|(^|\/)(package\.json|cargo\.(toml|lock)|build\.rs|pyproject\.toml|pytest\.ini|tox\.ini|conftest\.py|(jest|vitest)\.config\.[^/]+)$/.test(
      path,
    );
  return { ...change, lines, added, removed, verification };
}

const pageSize = 300;
const FileDiff = memo(function FileDiff({ file, first }: { file: ReturnType<typeof describe>; first: boolean }) {
  const [open, toggle] = useState(first);
  const [offset, show] = useState(0);
  const body = useRef<HTMLPreElement>(null);
  function move(to: number) {
    show(to);
    if (body.current) body.current.scrollTop = 0;
  }
  return (
    <details data-file open={open} onToggle={(e) => toggle(e.currentTarget.open)}>
      <summary>
        <b className={file.operation === "delete" ? "failure" : ""}>{operations[file.operation]}</b>
        {file.name}
        <small>
          +{file.added} −{file.removed}
        </small>
        <ChevronDown />
      </summary>
      {open && (
        <>
          {file.lines.length > pageSize && (
            <div className="diff-pager">
              <button type="button" disabled={!offset} onClick={() => move(offset - pageSize)}>
                上一段
              </button>
              <span aria-live="polite">
                差异行 {offset + 1}–{Math.min(offset + pageSize, file.lines.length)} / {file.lines.length}
              </span>
              <button
                type="button"
                disabled={offset + pageSize >= file.lines.length}
                onClick={() => move(offset + pageSize)}
              >
                下一段
              </button>
            </div>
          )}
          {/* biome-ignore lint/a11y/noNoninteractiveTabindex: WebKit needs focus for keyboard scrolling in long diffs. */}
          <pre ref={body} tabIndex={0} title={`${file.name} 差异`}>
            {file.lines.slice(offset, offset + pageSize).map((line, index) => (
              <span
                // biome-ignore lint/suspicious/noArrayIndexKey: line numbers are immutable within a revision.
                key={offset + index}
                className={line.startsWith("+") ? "insert" : line.startsWith("-") ? "remove" : ""}
              >
                {line}
                {"\n"}
              </span>
            ))}
          </pre>
        </>
      )}
    </details>
  );
});

export const PatchReview = memo(function PatchReview({ changes }: { changes: Change[] }) {
  const list = useRef<HTMLDivElement>(null);
  const files = useMemo(() => changes.map(describe), [changes]);
  const sensitive = files.filter((f) => f.verification);
  const added = files.reduce((n, f) => n + f.added, 0);
  const removed = files.reduce((n, f) => n + f.removed, 0);
  function jump(index: number) {
    const target = list.current?.querySelectorAll<HTMLDetailsElement>("details[data-file]")[index];
    if (!target) return;
    target.open = true;
    target.querySelector("summary")?.focus({ preventScroll: true });
    target.scrollIntoView({ block: "nearest" });
  }
  return (
    <div ref={list}>
      {files.length > 1 && (
        <div className="change-map">
          <strong>
            {files.length} 个文件 · +{added} −{removed}
          </strong>
          <div className="diff-ratio" aria-hidden="true">
            <i style={{ width: `${(100 * added) / Math.max(1, added + removed)}%` }} />
          </div>
          <div>
            {files.map((f, i) => (
              <button type="button" key={f.name} onClick={() => jump(i)} aria-label={`查看 ${f.name} 差异`}>
                <ArrowDownRight />
                {f.name}
              </button>
            ))}
          </div>
        </div>
      )}
      {!!sensitive.length && (
        <div className="check-impact">
          <ShieldCheck />
          请先复核测试或构建文件的变更（{sensitive.map((f) => f.name).join("、")}），确认测试范围和断言仍符合预期。
        </div>
      )}
      {files.map((file, i) => (
        <FileDiff key={file.name} file={file} first={i === 0} />
      ))}
    </div>
  );
});

import { invoke } from "@tauri-apps/api/core";
import type { Thread } from "./Desktop";

export const freshId = () => crypto.getRandomValues(new Uint32Array(4)).join("-");
const conflict = "其他窗口已更改对话，冲突对话已暂停保存。请在该对话保留本窗口副本。";
type Row = { id: string; revision: number; body: string | null };
function decode(t: Thread, id: string) {
  if (
    !id ||
    typeof id !== "string" ||
    t.id !== id ||
    !Array.isArray(t.turns) ||
    (!t.turns.length && !(t.offset && t.offset > 0 && typeof t.title === "string")) ||
    t.turns.some((r) => typeof r.id !== "string" || typeof r.text !== "string" || !Array.isArray(r.steps))
  )
    throw Error("Invalid thread");
  return {
    ...t,
    turns: t.turns.map((r) =>
      r.answer || r.error
        ? r
        : {
            ...r,
            error: "暂无完成记录，可能仍在其他窗口运行",
            steps: r.steps.map((s) => (s.state === "running" ? { ...s, state: "failed" as const } : s)),
          },
    ),
  };
}
export class HistoryStore {
  list: Thread[] = [];
  warning = "";
  private revisions = new Map<string, number>();
  private cursor = 0;
  writing = 0;
  private pending = Promise.resolve();
  private generation = 0;
  private reading = false;
  private blocked = new Set<string>();
  private unsaved = new Set<string>();
  private unavailable = false;
  changed = () => {};

  static async open(project: string) {
    const store = new HistoryStore();
    try {
      let rows = await invoke<Row[] | null>("read_history", { since: 0, legacy: null });
      if (rows === null) {
        const key = `km0:native:1:${project}`;
        const raw = localStorage.getItem(key);
        const threads: Thread[] = JSON.parse(raw ?? "[]");
        const legacy = threads.map((t) => {
          decode(t, t.id);
          return { id: t.id, body: JSON.stringify(t) };
        });
        rows = await invoke<Row[]>("read_history", { since: 0, legacy });
        store.merge(rows);
        if (
          raw !== null &&
          localStorage.getItem(key) === raw &&
          rows.length === legacy.length &&
          rows.every((r, i) => r.body === legacy[i]?.body)
        )
          localStorage.removeItem(key);
      } else store.merge(rows);
    } catch {
      store.unavailable = true;
      store.warning = "无法读取原对话。本窗口暂停保存，避免覆盖已有记录。";
    }
    return store;
  }

  private merge(rows: Row[]) {
    const changes = rows.filter(
      (r) => !this.unsaved.has(r.id) && !this.blocked.has(r.id) && r.revision > (this.revisions.get(r.id) ?? 0),
    );
    const additions = changes.flatMap((r) => (r.body === null ? [] : [decode(JSON.parse(r.body), r.id)]));
    const ids = new Set(changes.map((r) => r.id));
    for (const r of changes) this.revisions.set(r.id, r.revision);
    if (changes.length) this.list = [...additions, ...this.list.filter((t) => !ids.has(t.id))];
    this.cursor = Math.max(this.cursor, rows[0]?.revision ?? 0);
    if (changes.length) this.changed();
  }

  async sync() {
    if (this.unavailable || this.reading) return;
    this.reading = true;
    const token = this.generation;
    try {
      await this.pending;
      const rows = await invoke<Row[]>("read_history", { since: this.cursor, legacy: null });
      if (token === this.generation) this.merge(rows);
    } catch {
      this.warning = "无法同步对话，请检查本地存储。";
      this.changed();
    } finally {
      this.reading = false;
    }
  }

  private slices(chats: Thread[]) {
    return chats.flatMap((c) => (c.offset ? [{ id: c.id, end: c.offset, revision: this.revisions.get(c.id) }] : []));
  }

  async older(chat: Thread, target?: number) {
    if (!chat.offset || this.blocked.has(chat.id)) return false;
    await this.pending;
    if (!this.list.includes(chat)) return false;
    const [slice] = this.slices([chat]);
    if (!slice) return false;
    const turns: Thread["turns"] = [];
    try {
      do {
        const page = JSON.parse(await invoke<string>("history_page", { slice }));
        if (!Array.isArray(page) || page.length !== Math.min(40, slice.end)) throw Error();
        turns.unshift(...page);
        slice.end -= page.length;
      } while (target !== undefined && slice.end > Math.max(0, target - 3));
      if (!this.list.includes(chat) || this.revisions.get(chat.id) !== slice.revision) return false;
      const loaded = decode({ ...chat, offset: slice.end, turns }, chat.id);
      loaded.turns.push(...chat.turns);
      this.list = this.list.map((t) => (t === chat ? loaded : t));
      this.changed();
      return true;
    } catch {
      this.warning = "无法读取更早记录，可能已在其他窗口更改。请同步后重试。";
      this.changed();
      return false;
    }
  }
  async search(chats: Thread[], query: string, limit: number) {
    await this.pending;
    return invoke<{ total: number; hits: { thread: string; id: string; index: number; snippet: string }[] }>(
      "history_lookup",
      { slices: this.slices(chats), query, limit },
    );
  }
  async evidence(chats: Thread[], current: string) {
    const slices = this.slices(chats);
    type Evidence = { turns: Thread["turns"]; context: { question: string; answer: string }[] };
    if (!slices.length) return {} as Record<string, Evidence>;
    return invoke<Record<string, Evidence>>("history_lookup", { slices, current });
  }

  private persist(id: string, next: Thread | null, commit = false) {
    this.generation++;
    this.writing++;
    let saved = false;
    const operation = this.pending.then(async () => {
      if (this.unavailable || this.blocked.has(id)) return;
      try {
        const revision = await invoke<number | null>("write_history", {
          id,
          expected: this.revisions.get(id) ?? 0,
          offset: next?.offset ?? 0,
          body: next ? JSON.stringify({ ...next, offset: undefined, title: undefined, protected: undefined }) : null,
        });
        if (revision === null) {
          this.blocked.add(id);
          this.warning = conflict;
        } else {
          this.unsaved.delete(id);
          this.revisions.set(id, revision);
          saved = true;
          if (commit)
            this.list = next ? this.list.map((t) => (t.id === id ? next : t)) : this.list.filter((t) => t.id !== id);
        }
      } catch {
        if (!commit) this.unsaved.add(id);
        this.warning = "无法保存对话，请检查本地存储空间。";
      }
      if (commit || !saved) this.changed();
    });
    this.pending = operation.finally(() => {
      this.writing--;
      if (!this.writing) this.changed();
    });
    return operation.then(() => saved);
  }

  conflicts(id: string) {
    return this.blocked.has(id);
  }

  async beforeDispatch(id: string) {
    await this.pending;
    return !this.unsaved.has(id) && !this.unavailable && !this.blocked.has(id) && this.revisions.has(id);
  }

  // A copy has no authority over the original's files, feedback or native session.
  async keepCopy(chat: Thread) {
    if (!this.blocked.has(chat.id) || !this.list.includes(chat)) return;
    const copy: Thread = {
      id: freshId(),
      turns: chat.turns.map(({ text, path, answer, error, critique, fallback, decision, operation }, index) => ({
        id: freshId(),
        text: index === 0 ? `[本地副本] ${text}` : text,
        path,
        answer,
        error,
        critique,
        fallback,
        decision,
        operation,
        steps: [],
      })),
    };
    if (!(await this.persist(copy.id, copy))) return;
    this.list = [copy, ...this.list];
    if (this.list.includes(chat)) {
      this.unsaved.delete(chat.id);
      this.blocked.delete(chat.id);
      // Re-read the authoritative version (including deletion) on next sync.
      this.cursor = 0;
      this.list = this.list.filter((t) => t !== chat);
      if (!this.blocked.size && this.warning === conflict) this.warning = "";
    }
    this.changed();
    return copy.id;
  }
  edit(transform: (list: Thread[]) => Thread[]) {
    const before = new Map(this.list.map((t) => [t.id, t]));
    this.list = transform(this.list);
    for (const t of this.list) if (before.get(t.id) !== t) void this.persist(t.id, t);
    this.changed();
  }
  organize(chat: Thread, action: "archive" | "restore" | "remove") {
    if (!this.list.includes(chat)) return Promise.resolve(false);
    return this.persist(chat.id, action === "remove" ? null : { ...chat, archived: action === "archive" }, true);
  }
}

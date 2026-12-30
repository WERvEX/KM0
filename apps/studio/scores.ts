import type { Thread } from "./Desktop";
export type Profile = {
  prior?: number;
  harness_version?: string;
  prior_source?: string;
  agent: "codex" | "claude";
  model: string;
  strengths: string;
  enabled: boolean;
};

export function importScores(
  raw: string,
  profiles: [string, Profile][],
  today = new Date().toISOString().slice(0, 10),
) {
  if (new TextEncoder().encode(raw).length > 65536) throw new Error("快照超过 64 KiB");
  const data = JSON.parse(raw);
  const { source, date, scores } = data ?? {};
  if (
    data?.version !== 1 ||
    typeof source !== "string" ||
    !source.trim() ||
    source.length > 100 ||
    /\p{C}/u.test(source) ||
    typeof date !== "string" ||
    !/^\d{4}-\d\d-\d\d$/.test(date) ||
    date > today ||
    !Number.isFinite(Date.parse(date)) ||
    new Date(date).toISOString().slice(0, 10) !== date ||
    !Array.isArray(scores) ||
    !scores.length ||
    scores.length > 500
  )
    throw new Error("请检查快照版本、来源、日期和评分列表");
  const values = new Map<string, number>();
  for (const row of scores) {
    const { agent, model, score, harness_version } = row ?? {};
    if (
      !["codex", "claude"].includes(agent) ||
      (harness_version !== undefined &&
        (typeof harness_version !== "string" ||
          harness_version.length > 64 ||
          !/^\d+\.\d+\.\d+(?:[-+][A-Za-z0-9.+-]*)?$/.test(harness_version))) ||
      typeof model !== "string" ||
      !model ||
      /\s/.test(model) ||
      !Number.isInteger(score) ||
      score < 0 ||
      score > 100
    )
      throw new Error("每条评分需指定 CLI、模型 ID 和 0–100 的整数");
    const key = JSON.stringify([agent, model, harness_version]);
    if (values.has(key)) throw new Error("快照中存在重复的 CLI、版本和模型组合");
    values.set(key, score);
  }
  let count = 0;
  const next = profiles.map(([id, p]): [string, Profile] => {
    const prior = values.get(JSON.stringify([p.agent, p.model, p.harness_version]));
    if (!p.enabled || prior === undefined) return [id, p];
    count++;
    return [id, { ...p, prior, prior_source: `${source.trim()} · ${date}` }];
  });
  if (!count) throw new Error("没有匹配的已启用配置，请核对 CLI、版本和模型 ID");
  return { next, count };
}

type RecordedTurn = Thread["turns"][number];
type VoteSource = Pick<RecordedTurn, "ratedAt" | "accepted" | "finishedAt" | "route">;

// Mirror routing::evidence. A revised rating and the latest execution can
// occupy different windows. Keep their union and preserve stable tie order.
export function recentVotes(threads: Thread[]) {
  const groups = new Map<string, VoteSource[]>();
  function include(item: VoteSource) {
    const r = item.route;
    const worker = r?.workers?.[0];
    if (!r?.lead || !worker || r.workers.length !== 1 || (item.accepted === undefined && r.elapsed_ms == null)) return;
    const key = JSON.stringify([r.kind, ...[r.lead, worker].map((i) => [i.id, i.agent, i.model, i.harness_version])]);
    let bucket = groups.get(key);
    if (!bucket) {
      bucket = [];
      groups.set(key, bucket);
    }
    bucket.push(item);
  }
  for (const c of threads)
    for (const turn of c.turns) {
      include(turn);
      if (turn.batch && turn.decision && !turn.error)
        for (const s of turn.steps) {
          if (s.credit && s.accepted !== undefined)
            include({ route: s.credit, accepted: s.accepted, ratedAt: s.ratedAt });
        }
    }
  const result: VoteSource[] = [];
  for (const bucket of groups.values()) {
    bucket.sort((a, b) => (a.ratedAt ?? 0) - (b.ratedAt ?? 0));
    const ratings = bucket.filter((v) => v.accepted !== undefined && !v.route?.failed).slice(-20);
    const calls = bucket
      .filter((v) => v.route?.elapsed_ms != null)
      .reverse()
      .sort((a, b) => (a.finishedAt ?? 0) - (b.finishedAt ?? 0))
      .slice(-20);
    const keep = new Set([...ratings, ...calls]);
    for (const item of bucket) if (keep.has(item)) result.push(item);
  }
  return result.map(({ route, accepted, finishedAt }) => ({
    route: { ...route, candidates: undefined },
    accepted,
    finished_at: finishedAt ?? 0,
  }));
}

import assert from "node:assert/strict";
import test from "node:test";
import { importScores, recentVotes } from "./scores.ts";

const p = { agent: "codex", model: "a", enabled: true, strengths: "", prior: 72 };
const profiles = [
  ["one", p],
  ["two", { ...p, enabled: false }],
  ["three", { ...p, agent: "claude" }],
  ["four", { ...p, model: "A" }],
];
const row = { agent: "codex", model: "a", score: 0 };
const load = (scores, date = "2026-01-01") =>
  importScores(JSON.stringify({ version: 1, source: "lab", date, scores }), profiles, "2026-01-02");

test("only enabled, exact matches receive an attributed prior, without changing the input", () => {
  const { next, count } = load([row]);
  assert.equal(count, 1);
  assert.equal(next[0][1].prior, 0);
  assert.equal(next[0][1].prior_source, "lab · 2026-01-01");
  assert.deepEqual(next.slice(1), profiles.slice(1));
  assert.equal(p.prior, 72);
});
test("reject ambiguous, malformed, future and unmatched snapshots atomically", () => {
  for (const rows of [
    [row, row],
    [row, { ...row, score: 101 }],
    [{ ...row, score: 1.2 }],
    [{ ...row, model: "b" }],
    [],
  ])
    assert.throws(() => load(rows));
  for (const date of ["2026-01-03", "2025-02-29", "2026-1-1"]) assert.throws(() => load([row], date));
  assert.throws(() => importScores(" ".repeat(65537), profiles));
});

test("a versioned snapshot matches only the same recorded CLI version", () => {
  const profile = { ...p, harness_version: "0.172.0-alpha.2" };
  const rows = [
    ["versioned", profile],
    ["legacy", p],
  ];
  const snapshot = (version) =>
    JSON.stringify({ version: 1, date: "2024-01-01", source: "lab", scores: [{ ...row, harness_version: version }] });
  assert.equal(importScores(snapshot(profile.harness_version), rows).next[0][1].prior, 0);
  assert.equal(importScores(snapshot(undefined), rows).next[0][1].prior, 72);
  assert.throws(() => importScores(snapshot("1.2.3"), rows));
  assert.throws(() => importScores(snapshot(null), rows));
});

const lead = { agent: "Codex", model: "a", id: "lead" };
const worker = { agent: "Claude", model: "b", id: "dev", harness_version: "1.2.3" };
const credit = { lead, workers: [worker], kind: "edit", samples: 0, score: null, elapsed_ms: null };
test("only reviewed individually rated tasks credit a single executor, without invented timing", () => {
  const step = { credit, accepted: false, ratedAt: 5, reason: "private assignment" };
  const turn = { batch: true, decision: "discard", text: "private question", steps: [step, { credit }] };
  const votes = recentVotes([{ turns: [turn, { ...turn, error: "failed" }, { ...turn, decision: undefined }] }]);
  assert.equal(votes.length, 1);
  assert.equal(votes[0].accepted, false);
  assert.equal(votes[0].route.elapsed_ms, null);
  assert.equal(votes[0].route.workers[0].harness_version, "1.2.3");
  assert(!JSON.stringify(votes).includes("private"));
  delete step.accepted;
  assert.equal(recentVotes([{ turns: [turn] }]).length, 0);
});
test("retain independent latest 20 ratings and timings for each CLI version", () => {
  const turns = Array.from({ length: 10000 }, (_, i) => ({
    route: { ...credit, elapsed_ms: i, candidates: ["private"] },
    finishedAt: i,
    ratedAt: 10000 - i,
    accepted: i % 2 === 0,
  }));
  const old = { ...credit, workers: [{ ...worker, harness_version: "0.9.0" }] };
  turns.push({ route: old, accepted: true, ratedAt: 2 });
  const votes = recentVotes([{ turns }]);
  assert.equal(votes.length, 41);
  const ids = votes.slice(0, 40).map((v) => v.finished_at);
  assert.deepEqual(
    ids.slice(-20),
    Array.from({ length: 20 }, (_, i) => 19 - i),
  );
  assert.deepEqual(
    ids.slice(0, 20),
    Array.from({ length: 20 }, (_, i) => 9999 - i),
  );
  assert(!JSON.stringify(votes).includes("private"));
});

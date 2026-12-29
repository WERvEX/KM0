// The production React desktop entry with a deterministic IPC transport. No OS calls.
import assert from "node:assert/strict";
import { readFileSync } from "node:fs";
import { chromium } from "@playwright/test";

const browser = await chromium.launch({ executablePath: process.env.KM0_CHROMIUM });
try {
  const page = await browser.newPage({ viewport: { width: 1180, height: 800 }, reducedMotion: "reduce" });
  page.setDefaultTimeout(4000);
  const errors = [];
  page.on("pageerror", (e) => errors.push(e.message));
  await page.route("http://studio.test/**", (route) => {
    const path = new URL(route.request().url()).pathname;
    return route.fulfill({
      body: readFileSync(new URL(`dist${path === "/" ? "/index.html" : path}`, import.meta.url)),
      contentType: path.endsWith(".js") ? "text/javascript" : path.endsWith(".css") ? "text/css" : "text/html",
    });
  });
  await page.addInitScript(() => {
    window.isTauri = true;
    const settings = {
      project: "/repo",
      config: {
        primary: "lead",
        profiles: { lead: { agent: "codex", enabled: true, model: "fixture", strengths: "" } },
      },
      checks: [],
      runner: false,
      memory: false,
    };
    window.calls = [];
    window.__TAURI_INTERNALS__ = {
      transformCallback: () => 1,
      async invoke(cmd, args) {
        window.calls.push(cmd);
        switch (cmd) {
          case "read_history": {
            let rows = JSON.parse(localStorage.getItem("mock-db") ?? "null");
            if (!rows && args.legacy) {
              rows = args.legacy.map((entry, i) => ({ ...entry, revision: args.legacy.length - i }));
              localStorage.setItem("mock-db", JSON.stringify(rows));
            }
            return (
              rows
                ?.filter((r) => r.revision > args.since)
                .map((r) => {
                  if (args.legacy || !r.body) return r;
                  const c = JSON.parse(r.body);
                  return {
                    ...r,
                    body: JSON.stringify({ ...c, title: c.turns[0].text, offset: c.turns.length, turns: [] }),
                  };
                }) ?? null
            );
          }
          case "history_page": {
            const row = JSON.parse(localStorage.getItem("mock-db")).find(
              (r) => r.id === args.slice.id && r.revision === args.slice.revision,
            );
            return JSON.stringify(JSON.parse(row.body).turns.slice(Math.max(0, args.slice.end - 40), args.slice.end));
          }
          case "history_lookup": {
            if (!args.query) return {};
            const rows = JSON.parse(localStorage.getItem("mock-db"));
            const hits = args.slices.flatMap((s) =>
              JSON.parse(rows.find((r) => r.id === s.id).body)
                .turns.slice(0, s.end)
                .flatMap((t, index) => {
                  const snippet = [t.answer, t.text].find((v) => v?.toLowerCase().includes(args.query.toLowerCase()));
                  return snippet ? [{ thread: s.id, index, id: t.id, snippet }] : [];
                })
                .reverse(),
            );
            return { total: hits.length, hits: hits.slice(0, args.limit) };
          }
          case "write_history": {
            window.lastOffset = args.offset;
            if (window.diskFull) throw Error("out of space");
            const rows = JSON.parse(localStorage.getItem("mock-db"));
            if ((rows.find((r) => r.id === args.id)?.revision ?? 0) !== args.expected) return null;
            if (args.body && args.offset) {
              const next = JSON.parse(args.body);
              const prefix = JSON.parse(rows.find((r) => r.id === args.id).body).turns.slice(0, args.offset);
              for (const [i, turn] of Object.entries(next.earlier ?? {})) {
                if (turn.id !== prefix[i].id) throw Error("stale page");
                prefix[i] = turn;
              }
              delete next.earlier;
              args.body = JSON.stringify({ ...next, turns: [...prefix, ...next.turns] });
            }
            const revision = (rows[0]?.revision ?? 0) + 1;
            localStorage.setItem(
              "mock-db",
              JSON.stringify([{ id: args.id, body: args.body, revision }, ...rows.filter((r) => r.id !== args.id)]),
            );
            return revision;
          }
          case "harness_version":
            return "1.2.3";
          case "watch_close":
            window.closeTest = () => args.events.onmessage(null);
            return;
          case "finish_close":
            window.finished = true;
            return;
          case "settings":
            if (localStorage.getItem("broken-config")) return { ...settings, config: null, profile_error: "bad JSON" };
            return settings;
          case "configure":
            window.repair = args.repair;
            localStorage.removeItem("broken-config");
            settings.config = args.config;
            window.config = args.config;
            return settings;
          case "update_info":
            return ["2.0.0-preview.18", "https://example.org/latest.json", null];
          case "check_update":
            return ["2.0.0-preview.19", "fixture notes"];
          case "download_update":
            args.progress.onmessage([1048576, 2097152]);
            if (!window.interrupted)
              await new Promise((_, reject) => {
                window.interrupt = () => reject("已取消下载");
              });
            return;
          case "cancel_download":
            window.interrupted = true;
            window.interrupt();
            return;
          case "install_update":
            return new Promise((resolve) => {
              window.finishInstall = resolve;
            });
          case "checkpoint_file":
            window.deleted = !args.save;
            return;
          case "release_checkpoint":
            return;
          case "resumable":
            return true;
          case "decide":
            return { decision: "已放弃", report: null };
          case "chat": {
            window.request = args.request;
            if (args.request.operation === "mixed")
              return {
                author: "lead",
                answer: "mixed review",
                route: null,
                changes: [
                  { operation: "edit", name: "a.py", diff: "--- a\n+++ b\n+1\n" },
                  {
                    operation: "create",
                    name: "tests/b.py",
                    diff: `--- /dev/null\n+++ b\n${"+2\n".repeat(300)}+last`,
                  },
                ],
              };
            if (args.request.question.includes("feedback probe"))
              return { answer: "checked", changes: [], route: null };
            if (!args.request.resume) {
              if (args.request.autoCheckpoint) args.events.onmessage({ phase: "checkpoint" });
              args.events.onmessage({ phase: "batch", task: 1, state: "done", profile: "lead" });
              args.events.onmessage({ phase: "batch", task: 2, state: "failed", profile: "lead" });
              throw Error("fixture interruption");
            }
            window.writesBeforeStages = window.calls.filter((c) => c === "write_history").length;
            for (const [task, state] of [
              [1, "running"],
              [2, "running"],
              [2, "done"],
              [1, "done"],
            ]) {
              const lead = { id: "lead", agent: "Codex", model: "fixture", harness_version: "1.2.3" };
              const credit = {
                kind: "edit",
                lead,
                workers: [{ ...lead, id: `worker${task}` }],
                score: null,
                samples: 0,
              };
              args.events.onmessage({
                phase: "batch",
                task,
                state,
                profile: "lead",
                reason: "fixture",
                credit: state === "done" ? credit : null,
              });
            }
            return {
              answer: "reviewed",
              changes: [{ operation: "edit", name: "a.py", diff: "--- a\n+++ b\n+1\n" }],
              route: null,
            };
          }
          default:
            throw Error(cmd);
        }
      },
    };
  });
  await page.goto("http://studio.test/");
  const click = (name) => page.getByRole("button", { name, exact: true }).click();
  await page.locator(".studio-updates summary").click();
  await click("检查更新");
  await click("下载更新");
  await page.getByText("1.0 MiB / 2.0 MiB").waitFor();
  await click("取消下载");
  await page.getByText("已取消下载").waitFor();
  assert.equal(await page.getByRole("button", { name: "安装更新" }).count(), 0);
  await click("下载更新");
  const message = page.getByLabel("消息", { exact: true });
  await message.fill("unfinished");
  await page.evaluate(() => window.closeTest());
  await page.getByText(/尚未发送的消息/).waitFor();
  await click("返回工作区");
  assert.equal(await message.inputValue(), "unfinished");
  assert(!(await page.evaluate(() => window.finished)));
  assert(await page.getByRole("button", { name: "安装更新", exact: true }).isDisabled());
  await message.fill("");
  await click("安装更新");
  await click("取消");
  assert(!(await page.evaluate(() => window.calls)).includes("install_update"));
  await click("安装更新");
  await message.fill("changed after confirmation");
  await page.getByRole("button", { name: "确认安装" }).waitFor({ state: "detached" });
  await message.fill("");
  await click("安装更新");
  await click("确认安装");
  const installing = page.getByRole("dialog", { name: "正在安装更新" });
  await installing.waitFor();
  await page.keyboard.press("Escape");
  assert(await installing.isVisible());
  await page.evaluate(() => window.closeTest());
  await page.getByRole("dialog", { name: "关闭工作区" }).waitFor();
  assert(await page.getByRole("button", { name: "确认关闭" }).isDisabled());
  await click("返回工作区");
  await page.evaluate(() => window.finishInstall());
  await installing.waitFor({ state: "detached" });
  await page.getByText("已安装，请重新启动 Studio").waitFor();
  await page.locator(".studio-updates summary").click();
  await page
    .getByRole("button", { name: /智能体/ })
    .first()
    .click();
  await page.getByText("CLI 版本 · 未记录").click();
  await click("读取版本");
  await page.getByText("CLI 版本 · 1.2.3").waitFor();
  await page.getByText("导入模型评分快照").click();
  await page.getByLabel("评分快照 JSON").fill(
    JSON.stringify({
      version: 1,
      source: "test",
      date: "2024-05-01",
      scores: [{ agent: "codex", model: "fixture", harness_version: "1.2.3", score: 82 }],
    }),
  );
  await click("填入初始分");
  assert.equal(await page.getByLabel("初始参考分").inputValue(), "82");
  await click("保存配置");
  assert.equal(await page.evaluate(() => window.config.profiles.lead.prior_source), "test · 2024-05-01");
  await click("修改文件");
  await page.getByLabel("文件路径").fill("a.py\nb.py");
  await click("原生编辑");
  await click("动态分组");
  const consent = page.getByRole("checkbox", { name: /本次自动保存/ });
  assert.equal(await consent.isChecked(), false);
  await consent.check();
  await page.getByLabel("消息", { exact: true }).fill("batch");
  await page.getByLabel("消息", { exact: true }).press("Enter");
  await page.getByText("删除磁盘恢复点").waitFor();
  assert(await page.getByRole("button", { name: "归档对话" }).isDisabled());
  const colors = await page
    .locator(".dispatch span")
    .evaluateAll((nodes) => nodes.map((n) => getComputedStyle(n).backgroundColor));
  assert.notEqual(colors[0], colors[1]);
  await page.getByText("释放内存恢复点", { exact: true }).click();
  await click("确认释放");
  await page.getByText("释放内存恢复点", { exact: true }).waitFor({ state: "detached" });
  assert((await page.evaluate(() => window.calls)).includes("release_checkpoint"));
  assert(!(await page.evaluate(() => window.deleted)));
  await page.getByText("调整未完成任务").click();
  await click("重新分派并继续");
  await page.getByText("reviewed", { exact: true }).waitFor();
  await page.waitForFunction(
    () => JSON.parse(JSON.parse(localStorage.getItem("mock-db"))[0].body).turns.at(-1).answer === "reviewed",
  );
  // Four synchronous progress updates need one snapshot and the final reply.
  assert(
    await page.evaluate(
      () => window.calls.filter((c) => c === "write_history").length - window.writesBeforeStages <= 2,
    ),
  );
  const req = await page.evaluate(() => window.request);
  assert(await page.evaluate(() => window.deleted));
  assert(!req.autoCheckpoint);
  assert(req.resume && req.replan && req.batch && req.localBatch && req.native);
  assert.equal(await page.locator(".dispatch [data-state=done]").count(), 2);
  assert.equal(await page.getByText("逐项评价分工").count(), 0);
  await click("放弃");
  await page.getByText("逐项评价分工").click();
  await click("任务 1 有帮助");
  await click("任务 2 需改进");
  await click("撤销任务 1 评价");
  await message.fill("feedback probe");
  await message.press("Enter");
  await page.getByText("checked", { exact: true }).waitFor();
  const votes = await page.evaluate(() => window.request.votes);
  assert.equal(votes.length, 1);
  assert.equal(votes[0].route.workers[0].id, "worker2");
  assert.equal(votes[0].accepted, false);
  await click("修改文件");
  await page.getByLabel("文件操作").selectOption("mixed");
  await page.getByLabel("文件路径", { exact: true }).fill("a.py");
  await message.fill("joint");
  await message.press("Enter");
  await page.getByText(/请指定一个新增路径/).waitFor();
  await page.getByLabel("新增文件路径").fill("tests/b.py");
  await message.press("Enter");
  await page.getByRole("button", { name: "确认修改并新增", exact: true }).waitFor();
  assert.equal(await page.evaluate(() => window.request.editPath), "+ tests/b.py\na.py");
  await page.getByText(/请先复核测试或构建文件/).waitFor();
  await page.getByRole("button", { name: "查看 tests/b.py 差异" }).press("Enter");
  await page.getByText("差异行 1–300 / 301").waitFor();
  assert.equal(await page.locator("details[data-file]").last().locator("pre span").count(), 300);
  await click("下一段");
  await page.getByText("+last", { exact: true }).waitFor();
  await click("上一段");
  await page.getByText("差异行 1–300 / 301").waitFor();
  await click("放弃");
  const archive = async () => {
    await click("归档对话");
    await click("归档 1");
    await click("batch");
  };
  await archive();
  await click("移回对话");
  await archive();
  await page.reload();
  await click("归档 1");
  await click("batch");
  await click("移除本地对话");
  await page.keyboard.press("Escape");
  await page.getByText("reviewed", { exact: true }).waitFor();
  await click("移除本地对话");
  await click("确认移除");
  await click("归档 0");
  await page.getByText("暂无归档").waitFor();
  assert.equal(await page.evaluate(() => JSON.parse(localStorage.getItem("mock-db"))[0].body), null);
  const legacy = {
    id: "456",
    turns: Array.from({ length: 55 }, (_, i) => ({ id: String(i), text: `line ${i}`, answer: `done ${i}`, steps: [] })),
  };
  await page.evaluate((v) => {
    localStorage.removeItem("mock-db");
    localStorage.setItem("km0:native:1:/repo", JSON.stringify([v]));
  }, legacy);
  await page.reload();
  await page.getByText("done 54", { exact: true }).waitFor();
  assert.equal(await page.locator("article section").count(), 40);
  await page.keyboard.press("Control+k");
  const search = page.getByRole("searchbox", { name: "搜索对话" });
  await page.waitForFunction(() => document.activeElement?.getAttribute("aria-label") === "搜索对话");
  await search.fill("DONE 0");
  await search.press("Enter");
  await page.locator("section[data-hit] mark").waitFor();
  assert.equal(await page.locator("section[data-hit] mark").textContent(), "done 0");
  assert.equal(await page.locator("article section").count(), 4);
  await click("回到最新消息");
  await search.fill("line");
  assert.equal(await page.locator(".search-hit").count(), 30);
  await click("更多匹配");
  assert.equal(await page.locator(".search-hit").count(), 55);
  await search.press("Escape");
  await click("查看更早记录（剩余 15 条）");
  await page.getByText("done 0", { exact: true }).waitFor();
  assert.equal(await page.evaluate(() => localStorage.getItem("km0:native:1:/repo")), null);
  await page.clock.install();
  // A cold reopen should fetch one 40-turn page. A search outside it must
  // still jump to the correct record before we exercise the conflict path.
  await page.reload();
  await page.getByText("done 54", { exact: true }).waitFor();
  assert.equal(await page.evaluate(() => window.calls.filter((c) => c === "history_page").length), 1);
  await search.fill("DONE 0");
  await page.locator(".search-hit").waitFor();
  await search.press("Enter");
  await page.locator("section[data-hit] mark").waitFor();
  assert.equal(await page.locator("section[data-hit] mark").textContent(), "done 0");
  await click("回到最新消息");
  await search.press("Escape");
  const other = { id: "other", turns: [{ id: "other", text: "another", answer: "third", steps: [] }] };
  const insert = async (t, revision, focus = true) =>
    page.evaluate(
      ({ t, revision, focus }) => {
        const rows = JSON.parse(localStorage.getItem("mock-db"));
        localStorage.setItem(
          "mock-db",
          JSON.stringify([{ id: t.id, body: JSON.stringify(t), revision }, ...rows.filter((r) => r.id !== t.id)]),
        );
        if (focus) window.dispatchEvent(new Event("focus"));
      },
      { t, revision, focus },
    );
  // Simulate a sleeping laptop. The elapsed intervals must not all replay.
  const reads = () => page.evaluate(() => window.calls.filter((c) => c === "read_history").length);
  const beforeSleep = await reads();
  await insert(other, 2, false);
  await page.clock.fastForward(48 * 60 * 60 * 1000);
  await page.getByRole("button", { name: "another", exact: true }).waitFor();
  assert((await reads()) - beforeSleep <= 2);
  await page.getByLabel("消息", { exact: true }).fill("local draft");
  const beforeConflict = await page.evaluate(() => window.calls.filter((c) => c === "chat").length);
  await insert({ ...legacy, archived: true }, 3);
  await page.clock.fastForward(24 * 60 * 60 * 1000);
  assert.equal(await message.inputValue(), "local draft");
  await page.getByLabel("消息", { exact: true }).press("Enter");
  await page
    .getByRole("alert")
    .filter({ hasText: /其他窗口/ })
    .waitFor();
  assert.equal(await page.evaluate(() => JSON.parse(localStorage.getItem("mock-db"))[0].revision), 3);
  await page.getByRole("alert").filter({ hasText: "本次请求未发送" }).waitFor();
  assert.equal(await page.evaluate(() => window.calls.filter((c) => c === "chat").length), beforeConflict);
  await click("保留本窗口副本");
  await page.getByRole("button", { name: "[本地副本] line 0", exact: true }).waitFor();
  await page.getByRole("button", { name: "归档 1", exact: true }).waitFor();
  const recovered = await page.evaluate(() =>
    JSON.parse(localStorage.getItem("mock-db")).map((row) => JSON.parse(row.body)),
  );
  assert.equal(recovered[0].turns.at(-1).text, "local draft");
  assert.notEqual(recovered[0].turns[0].id, legacy.turns[0].id);
  assert.deepEqual(recovered[1], { ...legacy, archived: true });
  await click("新建对话");
  await page.evaluate(() => {
    window.diskFull = true;
  });
  await message.fill("unsaved probe");
  await message.press("Enter");
  await page
    .getByText(/本次请求未发送/)
    .first()
    .waitFor();
  const retrySave = page.getByRole("button", { name: "重试保存对话" });
  await retrySave.waitFor();
  await page.evaluate(() => {
    window.diskFull = false;
  });
  await retrySave.click();
  await retrySave.waitFor({ state: "detached" });
  assert.equal(
    await page.evaluate(() => JSON.parse(JSON.parse(localStorage.getItem("mock-db"))[0].body).turns[0].text),
    "unsaved probe",
  );
  assert.equal(await page.evaluate(() => window.calls.filter((c) => c === "chat").length), beforeConflict);
  // A boundary-spanning hit must not pull 249 intervening pages into JS.
  await page.evaluate(() => {
    const turns = Array.from({ length: 10003 }, (_, i) => ({
      id: String(i),
      text: `prompt ${i}`,
      answer: i === 42 ? "deep needle" : `answer ${i}`,
      steps: [],
    }));
    localStorage.setItem(
      "mock-db",
      JSON.stringify([{ id: "deep", revision: 1, body: JSON.stringify({ id: "deep", turns }) }]),
    );
  });
  await page.reload();
  await page.getByText("answer 10002", { exact: true }).waitFor();
  await search.fill("deep needle");
  await page.locator(".search-hit").waitFor();
  await search.press("Enter");
  const result = page.locator("section[data-hit]");
  await result.locator("mark").waitFor();
  assert.equal(await page.locator("article section").count(), 7);
  assert.equal(await page.evaluate(() => window.calls.filter((c) => c === "history_page").length), 3);
  await result.getByRole("button", { name: "验收通过" }).click();
  await page.waitForFunction(() => JSON.parse(localStorage.getItem("mock-db"))[0].revision === 2);
  assert.deepEqual(
    await page.evaluate(() => {
      const saved = JSON.parse(JSON.parse(localStorage.getItem("mock-db"))[0].body);
      return [saved.turns.length, saved.turns[42].accepted, "earlier" in saved, saved.turns.at(-1).id];
    }),
    [10003, true, false, "10002"],
  );
  await click("回到最新消息");
  await search.press("Escape");
  await page.getByText("answer 10002", { exact: true }).waitFor();
  // A third revision appearing while comparing must never be silently accepted.
  await message.fill("conflicting draft");
  const replacement = (answer) => ({ id: "deep", turns: [{ id: "new", text: "elsewhere", answer, steps: [] }] });
  await insert(replacement("remote reply"), 3, false);
  await message.press("Enter");
  await click("核对两个版本");
  const dialog = page.getByRole("dialog", { name: "核对冲突版本" });
  await dialog.getByText(/remote reply/).waitFor();
  await insert(replacement("newer reply"), 4, false);
  await click("丢弃本窗口更改并采用磁盘版本");
  await dialog.getByRole("alert").waitFor();
  await dialog.getByRole("button", { name: "返回" }).click();
  await click("核对两个版本");
  await dialog.getByText(/newer reply/).waitFor();
  await click("丢弃本窗口更改并采用磁盘版本");
  await page.getByText("newer reply", { exact: true }).waitFor();
  assert.equal(await page.evaluate(() => JSON.parse(localStorage.getItem("mock-db"))[0].revision), 4);
  await page.evaluate(() => {
    localStorage.removeItem("mock-db");
    localStorage.setItem(
      "km0:native:1:/repo",
      JSON.stringify([
        {
          id: "hot",
          turns: Array.from({ length: 121 }, (_, i) => ({
            id: String(i),
            text: `live ${i}`,
            answer: `reply ${i}`,
            steps: [],
          })),
        },
      ]),
    );
  });
  await page.reload();
  await page.getByText("reply 120", { exact: true }).waitFor();
  await page.getByRole("button", { name: "验收通过" }).last().click();
  await page.waitForFunction(() => JSON.parse(localStorage.getItem("mock-db"))[0].revision === 2);
  await search.fill("reply 0");
  await page.locator(".search-hit").waitFor();
  await search.press("Enter");
  await result.getByRole("button", { name: "验收通过" }).click();
  await page.waitForFunction(() => JSON.parse(localStorage.getItem("mock-db"))[0].revision === 3);
  assert.deepEqual(
    await page.evaluate(() => {
      const { turns } = JSON.parse(JSON.parse(localStorage.getItem("mock-db"))[0].body);
      return [window.lastOffset, turns.length, turns[0].accepted, turns.at(-1).accepted];
    }),
    [81, 121, true, true],
  );
  await page.evaluate(() => localStorage.removeItem("mock-db"));
  await page.evaluate(() => localStorage.setItem("km0:native:1:/repo", "broken"));
  await page.reload();
  await page
    .getByRole("alert")
    .filter({ hasText: /无法读取原对话/ })
    .waitFor();
  assert.equal(await page.evaluate(() => localStorage.getItem("km0:native:1:/repo")), "broken");
  await page.evaluate(() => {
    localStorage.removeItem("km0:native:1:/repo");
    localStorage.setItem("broken-config", "1");
  });
  await page.reload();
  await click("检查配置");
  assert(await page.getByRole("button", { name: "保存配置" }).isDisabled());
  await page.getByRole("checkbox", { name: /保留原文件/ }).check();
  await click("保存配置");
  assert.equal(await page.evaluate(() => window.repair), true);
  await page.getByRole("button", { name: "检查配置" }).waitFor({ state: "detached" });
  await page
    .getByRole("button", { name: /智能体/ })
    .first()
    .click();
  await page.getByText("从磁盘重新载入配置").click();
  await click("确认重新载入");
  await page.locator("dialog[open]").waitFor({ state: "detached" });
  await page.evaluate(() => window.closeTest());
  await page.waitForFunction(() => window.finished);
  assert.deepEqual(errors, []);
  console.log("Studio desktop IPC smoke passed");
} finally {
  await browser.close();
}

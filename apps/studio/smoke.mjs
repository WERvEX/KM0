// Run after pnpm studio:build. No local agent, API key, or companion service required.
import assert from "node:assert/strict";
import { readFileSync } from "node:fs";
import { chromium } from "@playwright/test";

const browser = await chromium.launch({ executablePath: process.env.KM0_CHROMIUM });
try {
  const page = await browser.newPage({ viewport: { width: 1280, height: 820 } });
  page.setDefaultTimeout(5000);
  const errors = [];
  page.on("pageerror", (e) => errors.push(e.message));
  if (process.argv[2]) {
    await page.route("http://studio.test/", (r) =>
      r.fulfill({ contentType: "text/html", body: readFileSync(process.argv[2]) }),
    );
    await page.goto("http://studio.test/");
  } else {
    await page.route("http://studio.test/**", (r) => {
      const path = new URL(r.request().url()).pathname;
      return r.fulfill({
        body: readFileSync(new URL(`dist${path === "/" ? "/index.html" : path}`, import.meta.url)),
        contentType: path.endsWith(".js") ? "text/javascript" : path.endsWith(".css") ? "text/css" : "text/html",
      });
    });
    await page.goto("http://studio.test/");
  }
  const click = (name) => page.getByRole("button", { name, exact: true }).click();
  const toggle = (name) => page.getByRole("switch", { name, exact: true }).click();
  await page.getByText("独立模式", { exact: true }).waitFor();
  await page.getByText("SearchBox.tsx", { exact: false }).click();
  await page.getByText(/clearTimeout/).waitFor();
  await click("验收通过");
  await click("扩展与记忆");
  for (const [name, n] of [
    ["KM0 Runner", 1],
    ["TerraceMem", 2],
    ["KM0 Runner", 1],
    ["TerraceMem", 0],
  ]) {
    await toggle(name);
    assert.equal(await page.getByRole("switch", { checked: true }).count(), n);
  }
  await click("关闭");
  await click("新建对话");
  await page.getByRole("textbox").fill("演练");
  await click("发送");
  await toggle("Claude Code");
  await click("关闭");
  await click("发送");
  await click("停止演练");
  await page.getByRole("textbox").fill("再试");
  await click("发送");
  await click("验收通过");
  await page.reload();
  await page.getByText("已验收").first().waitFor();
  assert.equal(await page.getByText("已停止").count(), 2);
  await page.setViewportSize({ width: 390, height: 840 });
  await page.reload();
  await click("侧边栏");
  await page.getByText("独立模式", { exact: true }).waitFor();
  await click("收起菜单");
  assert(await page.evaluate(() => document.body.scrollWidth <= innerWidth));
  assert.deepEqual(errors, []);
  console.log("Studio smoke passed");
} finally {
  await browser.close();
}

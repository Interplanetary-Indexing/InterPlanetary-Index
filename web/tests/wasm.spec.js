const { test, expect } = require("@playwright/test");

test("wasm Index runtime and IndexedDB persistence", async ({ page }) => {
  const pageErrors = [];
  page.on("pageerror", (error) => pageErrors.push(String(error)));

  await page.goto("/wasm-test.html");

  const result = await page.evaluate(async () => {
    try {
      return await window.__wasmTest;
    } catch (error) {
      return { ok: false, error: String(error), checks: [] };
    }
  });

  expect(pageErrors, pageErrors.join("\n")).toEqual([]);
  expect(result.ok, JSON.stringify(result)).toBe(true);
  expect(result.checks).toContain("search-top1");
  expect(result.checks).toContain("probed-stats");
  expect(result.checks).toContain("exact-stats");
  expect(result.checks).toContain("restored-search");
});

// @ts-check
const { defineConfig, devices } = require("@playwright/test");

module.exports = defineConfig({
  testDir: "./web/tests",
  timeout: 60_000,
  fullyParallel: true,
  use: { headless: true, baseURL: "http://127.0.0.1:8123" },
  projects: [{ name: "chromium", use: { ...devices["Desktop Chrome"] } }],
  webServer: {
    command: "python3 -m http.server 8123 --directory web",
    url: "http://127.0.0.1:8123/wasm-test.html",
    reuseExistingServer: !process.env.CI,
    timeout: 30_000,
  },
});

import { defineConfig, devices } from '@playwright/test';

export default defineConfig({
  testDir: './e2e',
  timeout: 30_000,
  fullyParallel: false,
  reporter: 'list',
  use: { baseURL: 'http://127.0.0.1:4173', trace: 'retain-on-failure' },
  projects: [{ name: 'chromium', use: { ...devices['Desktop Chrome'] } }],
  webServer: [
    {
      command: 'node web/e2e/mock-provider.mjs',
      cwd: '..',
      url: 'http://127.0.0.1:4174/v1/models',
      reuseExistingServer: !process.env.CI,
      timeout: 10_000
    },
    {
    command: 'cargo run -p eggui-server --features test-fixtures -- serve --bind 127.0.0.1:4173',
    cwd: '..',
    env: { EGGUI_CONFIG_DIR: 'target/e2e-config', EGGUI_DATA_DIR: 'target/e2e-data', EGGUI_VISION_MODELS: '*:fixture-model', EGGUI_EGGSEARCH_URL: 'http://127.0.0.1:4174/mcp' },
    url: 'http://127.0.0.1:4173/api/v1/healthz',
    reuseExistingServer: false,
    timeout: 120_000
    }
  ]
});

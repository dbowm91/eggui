import { defineConfig, devices } from '@playwright/test';

const port = process.env.EGGUI_E2E_PORT ?? '4173';
const origin = `http://127.0.0.1:${port}`;
const mockPort = process.env.EGGUI_MOCK_PROVIDER_PORT ?? '4174';
const widgetPort = process.env.EGGUI_WIDGET_PORT ?? '4175';
const pluginPort = process.env.EGGUI_FIXTURE_PLUGIN_PORT ?? '4176';
const pluginOrigin = `http://127.0.0.1:${pluginPort}`;
process.env.EGGUI_MOCK_PROVIDER_URL ??= `http://127.0.0.1:${mockPort}/v1`;
process.env.EGGUI_E2E_PLUGIN_ORIGIN ??= pluginOrigin;

export default defineConfig({
  testDir: './e2e',
  timeout: 30_000,
  fullyParallel: false,
  workers: 1,
  reporter: 'list',
  use: { baseURL: origin, trace: 'retain-on-failure' },
  projects: [
    { name: 'chromium', use: { ...devices['Desktop Chrome'] } },
    { name: 'firefox', testMatch: '**/responsive-a11y.spec.ts', use: { ...devices['Desktop Firefox'] } },
    { name: 'webkit', testMatch: '**/responsive-a11y.spec.ts', use: { ...devices['Desktop Safari'] } }
  ],
  webServer: [
    {
      command: 'node web/e2e/mock-provider.mjs',
      cwd: '..',
      env: { EGGUI_MOCK_PROVIDER_PORT: mockPort },
      url: `http://127.0.0.1:${mockPort}/v1/models`,
      reuseExistingServer: !process.env.CI,
      timeout: 10_000
    },
    {
      command: 'node web/e2e/fixture-plugin.mjs',
      cwd: '..',
      env: { EGGUI_FIXTURE_PLUGIN_PORT: pluginPort, EGGUI_E2E_ORIGIN: origin },
      url: `${pluginOrigin}/healthz`,
      reuseExistingServer: !process.env.CI,
      timeout: 10_000
    },
    {
      command: `cargo run -p eggui-server --features test-fixtures -- serve --bind 127.0.0.1:${port}`,
      cwd: '..',
      env: {
        EGGUI_CONFIG_DIR: process.env.EGGUI_E2E_CONFIG_DIR ?? 'target/e2e-config',
        EGGUI_DATA_DIR: process.env.EGGUI_E2E_DATA_DIR ?? 'target/e2e-data',
        EGGUI_EGGSEARCH_URL: `http://127.0.0.1:${mockPort}/mcp`,
        EGGUI_WIDGET_PORT: widgetPort,
        // Test-fixtures-only deep deadline override (5-120s); not a Settings value.
        EGGUI_TEST_DEEP_DEADLINE_SECONDS: process.env.EGGUI_TEST_DEEP_DEADLINE_SECONDS ?? '30',
        // Bots M011: deterministic check runs without booting a VM in the gate.
        EGGUI_TEST_CHECK_RUNNER: 'fixture'
      },
      url: `${origin}/api/v1/healthz`,
      reuseExistingServer: false,
      timeout: 120_000
    }
  ]
});

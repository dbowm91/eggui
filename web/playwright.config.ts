import { defineConfig, devices } from '@playwright/test';

const port = process.env.EGGUI_E2E_PORT ?? '4173';
const origin = `http://127.0.0.1:${port}`;
// A gate against a deployment that is already running. The harness
// targets that origin and does not start a server of its own.
const remoteBaseUrl = process.env.EGGUI_E2E_BASE_URL?.replace(/\/+$/, '');
const mockPort = process.env.EGGUI_MOCK_PROVIDER_PORT ?? '4174';
const widgetPort = process.env.EGGUI_WIDGET_PORT ?? '4175';
const pluginPort = process.env.EGGUI_FIXTURE_PLUGIN_PORT ?? '4176';
const pluginOrigin = `http://127.0.0.1:${pluginPort}`;
const authStatePath = process.env.EGGUI_E2E_STATE_PATH ?? './e2e/.auth/state.json';
process.env.EGGUI_MOCK_PROVIDER_URL ??= `http://127.0.0.1:${mockPort}/v1`;
process.env.EGGUI_E2E_PLUGIN_ORIGIN ??= pluginOrigin;

export default defineConfig({
  testDir: './e2e',
  timeout: 30_000,
  fullyParallel: false,
  workers: 1,
  reporter: 'list',
  // The shared login. The global setup signs the administrator in
  // once and every spec starts with that session.
  globalSetup: './e2e/global-setup.ts',
  use: {
    baseURL: remoteBaseUrl ?? origin,
    trace: 'retain-on-failure',
    storageState: authStatePath,
    // A gate against a deployment whose certificate the machine does not
    // trust yet still has to reach the server. The flag is opt-in.
    ignoreHTTPSErrors: process.env.EGGUI_E2E_IGNORE_HTTPS_ERRORS === '1',
    launchOptions: {
      // A deployment is reached by its public name. A local gate resolves
      // that name to the loopback proxy instead of a public resolver.
      args: process.env.EGGUI_E2E_HOST_RESOLVER_RULES
        ? ['--host-resolver-rules=' + process.env.EGGUI_E2E_HOST_RESOLVER_RULES]
        : []
    }
  },
  projects: [
    { name: 'chromium', use: { ...devices['Desktop Chrome'] } },
    // The owner task queue also passes the gate at a second viewport.
    { name: 'chromium-mobile', use: { ...devices['Pixel 7'] }, testMatch: /tasks\.spec\.ts/ },
    { name: 'firefox', testMatch: /(responsive-a11y|m004-lazy-chat|m005-tts|m007-image-generation)\.spec\.ts/, use: { ...devices['Desktop Firefox'] } },
    { name: 'webkit', testMatch: /(responsive-a11y|m004-lazy-chat|m005-tts|m007-image-generation)\.spec\.ts/, use: { ...devices['Desktop Safari'] } }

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
    ...(remoteBaseUrl
      ? []
      : [{
      command: `cargo run -p eggui-server --features test-fixtures -- serve --bind 127.0.0.1:${port}`,
      cwd: '..',
      env: {
        EGGUI_CONFIG_DIR: process.env.EGGUI_E2E_CONFIG_DIR ?? 'target/e2e-config',
        EGGUI_DATA_DIR: process.env.EGGUI_E2E_DATA_DIR ?? 'target/e2e-data',
        EGGUI_EGGSEARCH_URL: process.env.EGGUI_EGGSEARCH_URL ?? `http://127.0.0.1:${mockPort}/mcp`,
        EGGUI_WIDGET_PORT: widgetPort,
        // Test-fixtures-only deep deadline override (5-120s); not a Settings value.
        EGGUI_TEST_DEEP_DEADLINE_SECONDS: process.env.EGGUI_TEST_DEEP_DEADLINE_SECONDS ?? '30',
        // The e2e administrator. The server bootstraps it with this
        // password, so the account never carries the default one and no
        // spec has to change it before the others run.
        EGGUI_BOOTSTRAP_ADMIN_PASSWORD:
          process.env.EGGUI_E2E_ADMIN_PASSWORD ?? 'e2e-admin-password-2026',
        // Deterministic check runs without booting a VM in the gate.
        EGGUI_TEST_CHECK_RUNNER: 'fixture'
      },
      url: `${origin}/api/v1/healthz`,
      reuseExistingServer: false,
      // A cold `cargo run` build of the server can exceed two minutes on a
      // busy machine, so the server gets a longer budget than the fixtures.
      timeout: 300_000
    }])
  ]
});

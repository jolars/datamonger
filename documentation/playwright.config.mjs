import { fileURLToPath } from 'node:url';
import { defineConfig } from '@playwright/test';

const baseURL = process.env.DM_DOCS_TEST_URL || 'http://127.0.0.1:8787';

export default defineConfig({
  testDir: './tests',
  fullyParallel: true,
  forbidOnly: Boolean(process.env.CI),
  workers: 2,
  use: {
    baseURL,
    browserName: 'chromium',
    launchOptions: { executablePath: process.env.DM_CHROMIUM_PATH },
  },
  webServer: process.env.DM_DOCS_TEST_URL ? undefined : {
    command: './documentation/node_modules/.bin/diplodocus serve --no-watch --port 8787',
    cwd: fileURLToPath(new URL('../', import.meta.url)),
    url: baseURL,
    reuseExistingServer: !process.env.CI,
    timeout: 300_000,
  },
});

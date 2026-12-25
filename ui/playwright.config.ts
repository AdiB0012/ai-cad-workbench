import { defineConfig, devices } from '@playwright/test';

// UI flows run in a browser against the mocked core
// (docs/architecture.md, "Tests"). The preview server serves the production
// build under the app's content security policy.
export default defineConfig({
  testDir: './tests',
  fullyParallel: true,
  forbidOnly: !!process.env.CI,
  retries: 0,
  // What a test checks has limits of its own; this one only ends a test that hangs, also on a computer ten times slower.
  timeout: 60_000,
  reporter: process.env.CI ? 'github' : 'list',
  use: {
    baseURL: 'http://localhost:4173',
    trace: 'off',
    launchOptions: {
      // WebGL 2 in software, so the viewport tests run the same with or
      // without a GPU. The page around the canvas is put together without
      // WebGL: in software WebGL, Chrome on Windows took 120 to 170 ms for
      // each frame, so no answer could show within 100 ms (NF-05).
      args: ['--use-angle=swiftshader', '--enable-unsafe-swiftshader', '--disable-gpu-compositing'],
      ...(process.env.ACW_CHROMIUM ? { executablePath: process.env.ACW_CHROMIUM } : {}),
    },
  },
  projects: [{ name: 'chromium', use: { ...devices['Desktop Chrome'], viewport: { width: 1440, height: 900 } } }],
  webServer: {
    command: 'npm run build && npm run preview',
    url: 'http://localhost:4173',
    reuseExistingServer: !process.env.CI,
    timeout: 120_000,
  },
});

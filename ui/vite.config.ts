import { readFileSync } from 'node:fs';
import { defineConfig } from 'vitest/config';
import { svelte } from '@sveltejs/vite-plugin-svelte';

// The content security policy lives once, in the Tauri config (F-810). The
// preview server sends the same policy, so the UI tests run under it too.
const tauriConf = JSON.parse(
  readFileSync(new URL('../crates/acw-app/tauri.conf.json', import.meta.url), 'utf8'),
) as { app: { security: { csp: Record<string, string> } } };
const csp = Object.entries(tauriConf.app.security.csp)
  .map(([directive, sources]) => `${directive} ${sources}`)
  .join('; ');

export default defineConfig({
  plugins: [svelte()],
  clearScreen: false,
  server: { port: 5173, strictPort: true },
  preview: { port: 4173, strictPort: true, headers: { 'Content-Security-Policy': csp } },
  envPrefix: ['VITE_', 'TAURI_ENV_'],
  build: {
    // WebView2 on Windows is Chromium; WebKitGTK on Linux is Safari-class.
    target: ['es2022', 'chrome105', 'safari15'],
    sourcemap: false,
    // The bundle loads from disk inside the app, not over a network; one
    // chunk with Three.js in it starts fastest (NF-06).
    chunkSizeWarningLimit: 1024,
  },
  test: {
    include: ['src/**/*.test.ts'],
    environment: 'node',
  },
});

// Runs the Tauri CLI for the app in crates/acw-app (docs/architecture.md,
// "Repository layout"). The CLI looks for the app below the current folder;
// TAURI_APP_PATH points it there on every OS.
import { fileURLToPath } from 'node:url';
import cli from '@tauri-apps/cli';

process.env.TAURI_APP_PATH ??= fileURLToPath(new URL('../../crates/acw-app', import.meta.url));
process.env.TAURI_FRONTEND_PATH ??= fileURLToPath(new URL('..', import.meta.url));

cli.run(process.argv.slice(2), 'npm run tauri --').catch((err) => {
  cli.logError(err.message);
  process.exit(1);
});

// The problem report as the window shows it (NF-16): what only the window
// knows for it, and the names of its texts.
import type { WindowInfo } from './core';
import { locale, type MessageKey } from './i18n/index.svelte';

/** The report's texts, by their name in the zip file, as their tabs name them. */
const TABS: Record<string, MessageKey> = {
  'problem.txt': 'problem.tab.summary',
  'errors.txt': 'problem.tab.errors',
  'calls.txt': 'problem.tab.calls',
  'geometry.txt': 'problem.tab.geometry',
};

/** The tab of the text `name`; one the window does not know shows its file name. */
export function reportTab(name: string): MessageKey {
  return TABS[name] ?? 'problem.tab.file';
}

/** The graphics card as the browser engine names it, or `''`: the model is drawn by it. */
function graphics(): string {
  const gl = document.createElement('canvas').getContext('webgl2');
  if (!gl) return '';
  const info = gl.getExtension('WEBGL_debug_renderer_info');
  const name: unknown = gl.getParameter(info ? info.UNMASKED_RENDERER_WEBGL : gl.RENDERER);
  // The browser allows few of these at a time, and the viewport needs one.
  gl.getExtension('WEBGL_lose_context')?.loseContext();
  return typeof name === 'string' ? name : '';
}

export function windowInfo(): WindowInfo {
  return {
    language: locale(),
    width: Math.round(window.innerWidth),
    height: Math.round(window.innerHeight),
    scale: window.devicePixelRatio,
    graphics: graphics(),
  };
}

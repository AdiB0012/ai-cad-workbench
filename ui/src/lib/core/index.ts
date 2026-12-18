import { isTauri } from '@tauri-apps/api/core';
import { createMockCore, type MockCore } from './mock';
import { tauriCore } from './tauri';
import type { Core } from './types';

export type * from './types';

declare global {
  interface Window {
    /** Set only when the UI runs without the app, against the mocked core. */
    __acwMockCore?: MockCore;
    /** Set with the mocked core: where a point of the model shows on the canvas, for UI tests. */
    __acwScene?: { screenPoint(at: [number, number, number]): [number, number] };
  }
}

function pickCore(): Core {
  if (isTauri()) {
    return tauriCore;
  }
  const mock = createMockCore(undefined, () => performance.now());
  window.__acwMockCore = mock;
  return mock;
}

/** The core the UI talks to: the app's, or the mocked one in a plain browser. */
export const core: Core = pickCore();

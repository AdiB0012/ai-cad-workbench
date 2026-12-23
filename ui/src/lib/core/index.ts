import { isTauri } from '@tauri-apps/api/core';
import { createMockCore, MOCK_MODEL, type MockCore } from './mock';
import { tauriCore } from './tauri';
import type { Core } from './types';

export type * from './types';

declare global {
  interface Window {
    /** Set only when the UI runs without the app, against the mocked core. */
    __acwMockCore?: MockCore;
    /** Set with the mocked core: where a point of the model shows on the canvas, and what a click there picks, for UI tests. */
    __acwScene?: {
      screenPoint(at: [number, number, number]): [number, number];
      extent(axis: 'x' | 'y' | 'z'): [number, number] | null;
      pickEdgeOrFace(x: number, y: number): { body: string; face: number } | { body: string; faces: [number, number] } | null;
      setSelected(faces: { body: string; face: number }[], edges: { body: string; a: number[]; b: number[] }[]): void;
    };
  }
}

function pickCore(): Core {
  if (isTauri()) {
    return tauriCore;
  }
  // In a plain browser the mocked model is connected, so the assistant
  // panel can be tried.
  const mock = createMockCore(undefined, () => performance.now(), undefined, MOCK_MODEL);
  window.__acwMockCore = mock;
  return mock;
}

/** The core the UI talks to: the app's, or the mocked one in a plain browser. */
export const core: Core = pickCore();

import { isTauri } from '@tauri-apps/api/core';
import { createMockCore, MOCK_MODEL, type MockCore } from './mock';
import { withNotes } from '../problem-notes';
import { tauriCore } from './tauri';
import type { TraceDrawing } from '../viewport/traces';
import type { Core, Sheet } from './types';

export type * from './types';

declare global {
  interface Window {
    /** Set only when the UI runs without the app, against the mocked core. */
    __acwMockCore?: MockCore;
    /** Set with the mocked core: where a point of the model shows on the canvas, and what a click there picks, for UI tests. */
    __acwScene?: {
      /** Tells what stands over the canvas that a frame was drawn. */
      drew(): void;
      /** How many things the graphics card was told to draw for the last frame. */
      readonly calls: number;
      screenPoint(at: [number, number, number]): [number, number];
      extent(axis: 'x' | 'y' | 'z'): [number, number] | null;
      pickEdgeOrFace(x: number, y: number): { body: string; face: number } | { body: string; faces: [number, number] } | null;
      setSelected(faces: { body: string; face: number }[], edges: { body: string; a: number[]; b: number[] }[]): void;
      /** Hides the bodies `keys` names, and those of the ghost. */
      setHidden(keys: Iterable<string>, ghosts: Iterable<string>): void;
      /** Where each body in view is drawn. */
      boxes(): { key: string; min: number[]; max: number[] }[];
      /** Where the camera is: what it looks at, from which side and how far away. */
      readonly viewpoint: { target: { toArray(): number[] }; direction: { toArray(): number[] }; distance: number };
      /** What Analyze mode draws over the model. */
      readonly marksShown: { centre: { at: number[]; label: string } | null; up: { way: number[]; label: string } | null; tags: { at: number[]; label: string }[]; ways: number[][][] };
      /** The blueprints in view, with where each image lies. */
      readonly sheets: { id: string; sheet: Sheet; opacity_pct: number }[];
      /** The lines traced on them that are drawn, with the texts beside them. */
      readonly traced: TraceDrawing;
      picture(bodies: unknown[]): Promise<HTMLCanvasElement | null>;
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

const noted = withNotes(pickCore());

/** The core the UI talks to: the app's, or the mocked one in a plain browser. What it refuses goes into the app's error log (F-121). */
export const core: Core = noted.core;

/** Keeps an error of the window in the app's error log, for a problem report (F-121). */
export const noteProblem = noted.note;

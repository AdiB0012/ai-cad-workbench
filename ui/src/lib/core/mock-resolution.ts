// The mocked core's export resolution (F-702): what the project slice shows
// of it, `set_export_resolution`, and what a part's files come to. The
// numbers are those of crates/acw-core/src/resolution.rs for the default fit
// table; the sizes are the golden fit coupon's.
import type { ExportSize, MadeFor, Resolution, ResolutionView } from './types';

const CHOICES: ResolutionView['choices'] = [
  { id: 'fine', max_error_mm: 0.01 },
  { id: 'standard', max_error_mm: 0.05 },
  { id: 'coarse', max_error_mm: 0.1 },
];

/** The project's resolution and its choices, with a screw's hole while the project is made for something. */
export function mockResolution(now: Resolution, made: MadeFor | null): ResolutionView {
  const cut = [
    { sides: 144, admits_mm: 3.7991 },
    { sides: 48, admits_mm: 3.7919 },
    { sides: 24, admits_mm: 3.7675 },
  ];
  return { now, choices: CHOICES, hole: made?.target ? { screw: 'M3', screw_d_mm: 3, hole_d_mm: 3.8, cut } : null };
}

/** `set_export_resolution`: the resolution, or `null` for a word that is none. */
export function mockSetResolution(args: Record<string, unknown>): Resolution | null {
  return CHOICES.find((choice) => choice.id === args.resolution)?.id ?? null;
}

/** How a file's name says it, after the version. */
export function mockResolutionTag(now: Resolution, format: string | null): string {
  return now === 'fine' || format === 'step' ? '' : `-${now}`;
}

export const MOCK_EXPORT_SIZES: ExportSize[] = [
  { id: 'fine', max_error_mm: 0.01, triangles: 29_628, bytes: { '3mf': 401_322, stl: 1_481_484 } },
  { id: 'standard', max_error_mm: 0.05, triangles: 11_196, bytes: { '3mf': 156_810, stl: 559_884 } },
  { id: 'coarse', max_error_mm: 0.1, triangles: 7_296, bytes: { '3mf': 104_277, stl: 364_884 } },
];

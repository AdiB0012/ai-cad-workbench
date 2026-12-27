// The export resolution as the project's settings show it (F-702): the
// picture of a hole's edge cut into flat sides, and the numbers beside each
// choice. What each resolution promises and what goes through the hole come
// from the core; this draws and words them.
import type { ExportSize, PartView, ScrewHole } from './core';
import { locale, type MessageKey } from './i18n/index.svelte';
import { isReference } from './references';

type Translate = (key: MessageKey, params?: Record<string, string | number>) => string;

/** CSS counts 96 pixels to an inch: what a millimetre is on the page. */
const PX_PER_MM = 96 / 25.4;

/** How many times larger than life the edge is drawn, so that one side at the coarsest resolution fits the picture. */
export const LARGER = 90;

/** The box the edge is drawn in, in pixels. */
export const EDGE = { width: 220, height: 78 };

/** Where the hole's highest point is in that box: room for the plastic above it. */
const TOP = 30;

export interface EdgeDrawing {
  /** The hole as the model has it: an arc across the box. */
  round: string;
  /** The hole as the file has it, down to the bottom of the box. */
  hole: string;
  /** Its flat sides alone. */
  sides: string;
  /** The largest round pin that goes through. */
  pin: string;
}

/**
 * The upper edge of `hole` in a file with `cut`, drawn true to scale: a flat
 * side lies in the middle, where it stands farthest inside the round hole.
 */
export function edgeOf(hole: ScrewHole, cut: ScrewHole['cut'][number]): EdgeDrawing {
  const scale = LARGER * PX_PER_MM;
  const radius = (hole.hole_d_mm / 2) * scale;
  const pin = (cut.admits_mm / 2) * scale;
  const [x, y] = [EDGE.width / 2, TOP + radius];
  const turn = (2 * Math.PI) / cut.sides;
  // The corners that reach past both edges of the box.
  const half = Math.ceil(EDGE.width / 2 / (2 * radius * Math.sin(turn / 2)) + 0.5) + 1;
  const corners = Array.from({ length: 2 * half }, (_, i) => {
    const at = (i - half + 0.5) * turn;
    return `${round(x + radius * Math.sin(at))} ${round(y - radius * Math.cos(at))}`;
  });
  const sides = `M${corners.join('L')}`;
  const bottom = EDGE.height + 2;
  const first = corners[0]!.split(' ')[0];
  const last = corners.at(-1)!.split(' ')[0];
  return { round: arc(x, y, radius), sides, hole: `${sides}L${last} ${bottom}L${first} ${bottom}Z`, pin: `${arc(x, y, pin)}V${bottom}H0Z` };
}

/** The part of a circle that crosses the box, from its left edge to its right one. */
function arc(x: number, y: number, radius: number): string {
  const down = y - Math.sqrt(Math.max(0, radius ** 2 - x ** 2));
  return `M0 ${round(down)}A${round(radius)} ${round(radius)} 0 0 1 ${EDGE.width} ${round(down)}`;
}

function round(px: number): number {
  return Math.round(px * 100) / 100;
}

/** The corners of a whole hole with `sides`, `radius` pixels large around the middle, for a small picture of it. */
export function outline(sides: number, radius: number, x: number, y: number): string {
  return Array.from({ length: sides }, (_, i) => {
    const at = (i + 0.5) * ((2 * Math.PI) / sides);
    return `${round(x + radius * Math.sin(at))},${round(y - radius * Math.cos(at))}`;
  }).join(' ');
}

/** A length with two decimals, such as "3.40", or as many as it takes to tell a small one from nothing. */
export function mm(value: number): string {
  const digits = value < 0.1 ? 3 : 2;
  return new Intl.NumberFormat(locale(), { minimumFractionDigits: 2, maximumFractionDigits: digits }).format(value);
}

/** The size of a file, such as "157 kB" or "1.5 MB". */
export function fileSize(bytes: number, t: Translate): string {
  const mega = bytes >= 999_500;
  const size = mega ? bytes / 1e6 : Math.max(1, bytes / 1000);
  const text = new Intl.NumberFormat(locale(), { maximumFractionDigits: mega ? 1 : 0 }).format(size);
  return t(mega ? 'resolution.megabytes' : 'resolution.kilobytes', { size: text });
}

/** What `size` says beside its choice: its triangles, and the bytes of both files. */
export function sizeLines(size: ExportSize, t: Translate): { triangles: string; files: string } {
  return {
    triangles: t('resolution.triangles', { count: new Intl.NumberFormat(locale()).format(size.triangles) }),
    files: t('resolution.files', { threemf: fileSize(size.bytes['3mf'], t), stl: fileSize(size.bytes.stl, t) }),
  };
}

/** The parts whose files have a size: those with something of their own to print. */
export function sizeable(parts: PartView[]): PartView[] {
  return parts.filter((part) => part.features.length > 0 && !isReference(part));
}

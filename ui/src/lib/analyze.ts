// What Analyze mode shows (spec section 7, "Modes"; F-600, F-608): which
// tool, and which parts it speaks of. The core works out every number
// (AD-04); src/lib/analyze-results.ts words them.
import type { Analysed, CheckName, CheckResult, PartChange, PartChecks, PartView, PreviewView } from './core';
import type { CoreState } from './core-state.svelte';
import type { AnalyzeTool, View } from './view.svelte';

/** The parts Analyze mode speaks of. */
export type Subject =
  | { kind: 'all' }
  /** One part, alone and as modeled. */
  | { kind: 'part'; part: string }
  /** Two parts side by side, or the first while the second is still to be picked. */
  | { kind: 'pair'; a: string; b: string | null }
  /** A part before and after the change that waits for the user. */
  | { kind: 'change'; part: string };

/** The parts the waiting change alters: those there are both before and after it. */
export function reviewable(core: CoreState): PartChange[] {
  return core.pendingChange?.parts.filter((part) => part.change === 'changed') ?? [];
}

/** Where a waiting change shows whole, for a window that Analyze mode shows (F-205). */
export interface Landing {
  /** `review` is Compare, before and after. */
  at: 'review' | 'design' | 'assemble';
  parts: string[];
}

/**
 * Where to take the window from Analyze mode when `change` arrives, or `null`
 * for one that alters nothing the mode knows of, such as a name. Compare has
 * no new and no removed parts, and no places. A place that only follows the
 * new shape of its own part does not count as moved.
 */
export function landing(change: PreviewView | null): Landing | null {
  if (!change) return null;
  const rebuilt = new Set(change.meshes.map((mesh) => mesh.part));
  const weight = (side: PartChange['before']) => JSON.stringify(side?.weight ?? null);
  const parts = change.parts.filter(
    ({ part, change, fields, before, after }) =>
      change !== 'changed' ||
      rebuilt.has(part) ||
      // How a part lies and what loads it decide its checks.
      fields.some(({ field }) => field.startsWith('orientation.')) ||
      weight(before) !== weight(after),
  );
  const ids = parts.map(({ part }) => part);
  if (parts.some((part) => part.change !== 'changed')) return { at: 'design', parts: ids };
  const follows = (place: PreviewView['places'][number]) => place.change === 'changed' && place.fields.length === 0 && ids.includes(place.part);
  if (change.skeleton.length + change.interfaces.length + change.joints.length > 0 || change.places.some((place) => !follows(place))) return { at: 'assemble', parts: ids };
  return ids.length > 0 ? { at: 'review', parts: ids } : null;
}

/** The tool that shows: Compare while a waiting change is looked at, else the one the user picked. */
export function toolNow(core: CoreState, view: View): AnalyzeTool {
  return reviews(core, view) ? 'compare' : view.analyzeTool;
}

/** Whether Compare shows a waiting change, before and after. */
export function reviews(core: CoreState, view: View): boolean {
  return view.reviewing && reviewable(core).length > 0;
}

/** The parts picked for the two sides of Compare. One that is gone leaves its side free, until an undo brings it back. */
export function comparedNow(core: CoreState, view: View): [string | null, string | null] {
  const here = (id: string | null) => (core.parts.some((part) => part.id === id) ? id : null);
  return [here(view.compared[0]), here(view.compared[1])];
}

/** What the tool shows, or `null` in a project without parts. */
export function subjectOf(core: CoreState, view: View): Subject | null {
  if (toolNow(core, view) === 'compare') {
    const changes = reviews(core, view) ? reviewable(core) : [];
    const picked = [view.reviewed, core.partInView?.id].find((id) => changes.some((change) => change.part === id));
    if (changes.length > 0) return { kind: 'change', part: picked ?? changes[0]!.part };
    const [a, b] = comparedNow(core, view).filter((id) => id !== null);
    if (a !== undefined) return { kind: 'pair', a, b: b ?? null };
  }
  // The balance is the whole car's, whatever is selected (F-406).
  if (toolNow(core, view) === 'balance') return core.parts.length > 0 ? { kind: 'all' } : null;
  const part = core.partInView ?? (core.parts.length === 1 ? core.parts[0]! : null);
  if (part) return { kind: 'part', part: part.id };
  return core.parts.length > 0 ? { kind: 'all' } : null;
}

/** Names what the view shows: the view is fitted again when it changes, and stays from one tool to the next. */
export function subjectKey(subject: Subject | null): string {
  switch (subject?.kind) {
    case 'part':
    case 'change':
      return `${subject.kind}:${subject.part}`;
    case 'pair':
      // The first part alone looks as it does by itself.
      return subject.b === null ? `part:${subject.a}` : `pair:${subject.a}+${subject.b}`;
    default:
      return 'all';
  }
}

/** The parts the subject shows, by id. */
export function subjectParts(subject: Subject | null, parts: PartView[]): string[] {
  switch (subject?.kind) {
    case 'part':
    case 'change':
      return [subject.part];
    case 'pair':
      return [subject.a, ...(subject.b === null ? [] : [subject.b])];
    case 'all':
      return parts.map((part) => part.id);
    default:
      return [];
  }
}

/** The part of the analysis slice, by its id. */
export function analysedOf(core: CoreState, part: string): Analysed | null {
  return core.analysis.parts.find((p) => p.part === part) ?? null;
}

/**
 * The parts Compare shows after a click on `part`: a part that is compared
 * goes, a free side takes it, and else it takes the place of the second.
 */
export function comparedWith([a, b]: [string | null, string | null], part: string): [string | null, string | null] {
  if (a === part) return [null, b];
  if (b === part) return [a, null];
  return a === null ? [part, b] : [a, part];
}

/** Opens `tool` in Analyze mode. Compare starts with the waiting change, or with the part in view. */
export function openTool(core: CoreState, view: View, tool: AnalyzeTool): void {
  view.mode = 'analyze';
  // Its answer shows in the view, so the project plan gives way (F-901).
  view.planOpen = false;
  view.analyzeTool = tool;
  view.pushed = null;
  view.reviewing = tool === 'compare' && reviewable(core).length > 0;
  view.showResults();
  const compared = comparedNow(core, view);
  if (tool === 'compare' && !view.reviewing && core.partInView && !compared.includes(core.partInView.id)) {
    view.compared = [core.partInView.id, compared[1]];
  }
}

/** The limit of the overhang map, from the vertical: the core's rule, the same for every target. */
export function overhangLimit(core: CoreState): number | null {
  return core.plates.find((plate) => plate.overhang_max_deg !== null)?.overhang_max_deg ?? null;
}

/** What the overhang check found of a part, or `null` while it has no result. */
export function overhangOf(checks: PartChecks | undefined): CheckResult | null {
  return checks?.results.find((result) => result.check === 'overhang') ?? null;
}

/** The checks whose findings call for support in the slicer. A floating island and a closed hollow need it too, though it does not save them as they are. */
const SUPPORT: readonly CheckName[] = ['overhang', 'horizontal_hole', 'bridge', 'island', 'trapped_volume'];

/** What of a part needs support, by its checks: nothing in an empty list, and `null` while not each of them has a result. */
export function supportFor(checks: PartChecks | undefined): CheckResult[] | null {
  const results = checks?.results.filter((result) => SUPPORT.includes(result.check)) ?? [];
  const findings = results.filter((result) => result.status !== 'pass');
  return findings.length > 0 || results.length === SUPPORT.length ? findings : null;
}

/** The box around a part along X, Y and Z, in mm. */
export interface PartBox {
  min_mm: readonly [number, number, number];
  size_mm: readonly [number, number, number];
}

/** The gap between two parts side by side: a share of the wider one, and never none. */
const GAP_SHARE = 0.2;
const GAP_MM = 10;

/**
 * How far the second of two parts moves to stand beside the first: to its
 * right along X, in line with its middle along Y, on the same ground. Only
 * the picture changes: neither part moves in the model.
 */
export function besideBy(a: PartBox, b: PartBox): [number, number, number] {
  const gap = Math.max(GAP_MM, GAP_SHARE * Math.max(a.size_mm[0], b.size_mm[0]));
  return [
    a.min_mm[0] + a.size_mm[0] + gap - b.min_mm[0],
    a.min_mm[1] + a.size_mm[1] / 2 - (b.min_mm[1] + b.size_mm[1] / 2),
    a.min_mm[2] - b.min_mm[2],
  ];
}

/** The boxes of the two parts the subject lays side by side, as modeled, where both are known. */
export function sides(core: CoreState, subject: Subject | null): [PartBox, PartBox] | null {
  if (subject?.kind === 'change') {
    const change = reviewable(core).find((c) => c.part === subject.part);
    return change?.before && change.after ? [change.before, change.after] : null;
  }
  if (subject?.kind !== 'pair' || subject.b === null) return null;
  const [a, b] = [subject.a, subject.b].map((part) => boxOf(analysedOf(core, part)));
  return a && b ? [a, b] : null;
}

function boxOf(analysed: Analysed | null): PartBox | null {
  return analysed?.size_mm && analysed.min_mm ? { size_mm: analysed.size_mm, min_mm: analysed.min_mm } : null;
}

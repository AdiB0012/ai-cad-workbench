// What Analyze mode shows (spec section 7, "Modes"; F-600, F-608): which
// tool, and which parts it speaks of. The core works out every number
// (AD-04); src/lib/analyze-results.ts words them.
import type { Analysed, CheckResult, PartChange, PartChecks, PartView } from './core';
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

/** The tool that shows: Compare while a waiting change is looked at, else the one the user picked. */
export function toolNow(core: CoreState, view: View): AnalyzeTool {
  return reviews(core, view) ? 'compare' : view.analyzeTool;
}

/** Whether Compare shows a waiting change, before and after. */
export function reviews(core: CoreState, view: View): boolean {
  return view.reviewing && reviewable(core).length > 0;
}

/** What the tool shows, or `null` in a project without parts. */
export function subjectOf(core: CoreState, view: View): Subject | null {
  const here = (id: string | null) => core.parts.some((part) => part.id === id);
  if (toolNow(core, view) === 'compare') {
    const changes = reviews(core, view) ? reviewable(core) : [];
    const picked = [view.reviewed, core.partInView?.id].find((id) => changes.some((change) => change.part === id));
    if (changes.length > 0) return { kind: 'change', part: picked ?? changes[0]!.part };
    const [a, b] = view.compared.filter(here) as string[];
    if (a !== undefined) return { kind: 'pair', a, b: b ?? null };
  }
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
  view.reviewing = tool === 'compare' && reviewable(core).length > 0;
  view.showResults();
  if (tool === 'compare' && !view.reviewing && core.partInView && !view.compared.includes(core.partInView.id)) {
    view.compared = [core.partInView.id, view.compared[1]];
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

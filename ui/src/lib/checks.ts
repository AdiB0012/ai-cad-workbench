// The issues panel's words for the core's checks slice (F-504, F-802). The
// core checks and decides pass, note, warn or fail; this file only words a
// result and finds the faces a finding names in the meshes slice and in the
// viewport. Face names come from the model and show as text (F-810).
import type { AcceptedWarning, BodyMesh, CheckName, CheckResult, EditResult, PrintCheckStatus, Failure, PartMesh, SelectTarget } from './core';
import type { CoreState } from './core-state.svelte';
import { locale, t, type MessageKey } from './i18n/index.svelte';
import type { View } from './view.svelte';
import type { FaceAt } from './viewport/scene';
import type { Stand } from './viewport/stands';

const NAMES: Record<CheckName, MessageKey> = {
  overhang: 'checks.name.overhang',
  horizontal_hole: 'checks.name.horizontalHole',
  bridge: 'checks.name.bridge',
  island: 'checks.name.island',
  trapped_volume: 'checks.name.trappedVolume',
  min_wall: 'checks.name.minWall',
  smallest_feature: 'checks.name.smallestFeature',
  text_size: 'checks.name.textSize',
  tooth_size: 'checks.name.toothSize',
  sharp_corner: 'checks.name.sharpCorner',
  build_volume: 'checks.name.buildVolume',
};

const STATUS: Record<PrintCheckStatus, MessageKey> = {
  pass: 'checks.status.pass',
  note: 'checks.status.note',
  warn: 'checks.status.warn',
  fail: 'checks.status.fail',
};

const ERRORS: Record<string, MessageKey> = {
  no_target: 'checks.error.noTarget',
  target_unusable: 'checks.error.targetUnusable',
  no_shape: 'checks.error.noShape',
  bought: 'checks.error.bought',
  in_pieces: 'checks.error.inPieces',
  not_built: 'checks.error.notBuilt',
  rebuild_stopped: 'checks.error.rebuildStopped',
  check_failed: 'checks.error.checkFailed',
  worker_failed: 'checks.error.workerFailed',
  orientation_lost: 'checks.error.orientationLost',
};

/** A number as the panel shows it: at most one decimal, in the UI's language. */
function num(value: number): string {
  return new Intl.NumberFormat(locale(), { maximumFractionDigits: 1 }).format(value);
}

/** A length in mm, to 0.01 mm (NF-21). */
function mm(value: number): string {
  return new Intl.NumberFormat(locale(), { minimumFractionDigits: 2, maximumFractionDigits: 2 }).format(value);
}

export function checkName(check: CheckName): string {
  return t(NAMES[check]);
}

export function statusName(status: PrintCheckStatus): string {
  return t(STATUS[status]);
}

/** The open form that accepts a warning (F-900). */
export interface Accepting {
  part: string;
  check: CheckName;
  /** The project it is in, and the model's revision the form was opened on. */
  folder: string;
  revision: number | undefined;
  reason: string;
  sending: boolean;
  /** The core's refusal of the last Accept. */
  answer: EditResult | null;
}

/** An example of a reason to accept a warning of `check`: most ask for support, which the slicer turns on. */
export function reasonExample(check: CheckName): MessageKey {
  if (check === 'min_wall') return 'checks.acceptExample.wall';
  if (check === 'text_size') return 'checks.acceptExample.text';
  if (check === 'tooth_size') return 'checks.acceptExample.teeth';
  if (check === 'build_volume') return 'checks.acceptExample.zone';
  if (check === 'trapped_volume') return 'checks.acceptExample.trapped';
  return 'checks.acceptExample.supports';
}

/** Whether a part that prints with supports has nothing left of what `check` finds (`acw_checks::Check::held_by_supports`). */
export const heldBySupports = (check: CheckName): boolean => check === 'overhang' || check === 'horizontal_hole' || check === 'bridge' || check === 'island';

/** What the row of a finding the user answered for says: that supports hold it, or the user's reason, as text (F-810), and what to do in the slicer. */
export function acceptedLine({ reason, supports, whole_part }: AcceptedWarning): string {
  if (whole_part) return t('checks.heldBySupports');
  const said = reason === null ? t('checks.accepted') : t('checks.acceptedFor', { reason: t('checks.quote', { name: reason }) });
  return supports ? `${said} ${t('checks.supports')}` : said;
}

/** How many faces a finding names before it only counts the rest: a part can have dozens of sharp corners. */
const NAMED = 6;

/** The faces of a finding, by name, such as "lip.start, lip.end and 3 more". Show selects them all. */
function named(faces: readonly string[]): string {
  const more = faces.length - NAMED;
  // One left over takes no more room by its name.
  if (more <= 1) return faces.join(', ');
  return t('checks.detail.facesMore', { faces: faces.slice(0, NAMED).join(', '), count: more });
}

/** A box's size along X, Y and Z, such as "268 × 80 × 255.5": to 0.01 mm, without trailing zeros. */
function box(values: readonly number[]): string {
  const format = new Intl.NumberFormat(locale(), { maximumFractionDigits: 2 });
  return values.map((v) => format.format(v)).join(' × ');
}

const AXES = ['X', 'Y', 'Z'] as const;

/** By how much a part's box reaches past the usable volume, along each axis that does not fit (F-802, AC-14). */
function excess(values: readonly number[]): string {
  const past = AXES.flatMap((axis, i) => {
    const e = values[i] ?? 0;
    if (!(e > 0)) return [];
    // Shown to 0.01 mm (NF-21): an excess below that still does not fit.
    return [e < 0.005 ? t('checks.detail.excessTiny', { axis }) : t('checks.detail.excessAxis', { mm: mm(e), axis })];
  });
  return new Intl.ListFormat(locale(), { type: 'conjunction' }).format(past);
}

/** The words of a build_volume result: the excess per axis on a fail, the zones in the way on a warning. */
function volumeDetail(result: CheckResult): string {
  const size = result.size_mm && box(result.size_mm);
  const usable = result.usable_mm && box(result.usable_mm);
  if (result.status === 'fail') {
    const past = result.excess_mm?.some((e) => e > 0) ? t('checks.detail.excess', { excess: excess(result.excess_mm) }) : '';
    const measured = size && usable ? t('checks.detail.volumeBox', { size, usable }) : '';
    return [past, measured].filter(Boolean).join(' ');
  }
  if (!size || !usable) return '';
  if (result.status === 'warn') {
    const zones = (result.zones ?? []).map((name) => t('checks.quote', { name }));
    // Too big as modeled, a box may meet only a zone once turned.
    const key = result.turn_deg
      ? zones.length === 1
        ? 'checks.detail.volumeZoneTurned'
        : 'checks.detail.volumeZonesTurned'
      : zones.length === 1
        ? 'checks.detail.volumeZone'
        : 'checks.detail.volumeZones';
    return t(key, { size, usable, turn: turnText(result.turn_deg), zones: new Intl.ListFormat(locale(), { type: 'conjunction' }).format(zones) });
  }
  return t(result.turn_deg ? 'checks.detail.volumeTurned' : 'checks.detail.volumePass', { size, usable, turn: turnText(result.turn_deg) });
}

/** How far a part is turned on the plate, such as "45°". */
const turnText = (deg = 0): string => `${deg}°`;

type Counted = 'island' | 'trapped_volume' | 'sharp_corner';

/** The words of a check that counts what it found. */
const COUNTED: Record<Counted, Record<'label' | 'labels' | 'none' | 'one' | 'many' | 'unnamed', MessageKey>> = {
  island: {
    label: 'checks.label.island',
    labels: 'checks.label.islands',
    none: 'checks.detail.islandNone',
    one: 'checks.detail.islandFace',
    many: 'checks.detail.islandFaces',
    unnamed: 'checks.detail.islandUnnamed',
  },
  trapped_volume: {
    label: 'checks.label.trapped',
    labels: 'checks.label.trappeds',
    none: 'checks.detail.trappedNone',
    one: 'checks.detail.trappedFace',
    many: 'checks.detail.trappedFaces',
    unnamed: 'checks.detail.trappedUnnamed',
  },
  sharp_corner: {
    label: 'checks.label.corner',
    labels: 'checks.label.corners',
    none: 'checks.detail.cornerNone',
    one: 'checks.detail.cornerFace',
    many: 'checks.detail.cornerFaces',
    unnamed: 'checks.detail.cornerUnnamed',
  },
};

/** The words of a check of a length that prints without support up to a limit. */
const SPANS: Record<'horizontal_hole' | 'bridge', Record<'pass' | 'none' | 'one' | 'many' | 'unnamed', MessageKey>> = {
  horizontal_hole: {
    pass: 'checks.detail.holePass',
    none: 'checks.detail.holeNone',
    one: 'checks.detail.holeFace',
    many: 'checks.detail.holeFaces',
    unnamed: 'checks.detail.holeUnnamed',
  },
  bridge: {
    pass: 'checks.detail.bridgePass',
    none: 'checks.detail.bridgeNone',
    one: 'checks.detail.bridgeFace',
    many: 'checks.detail.bridgeFaces',
    unnamed: 'checks.detail.bridgeUnnamed',
  },
};

/**
 * Whether a check passed because the part has nothing of the kind, such as
 * no bridge. The panel lists these together in one line, so a part's own
 * findings stay in sight.
 */
export function foundNothing(result: CheckResult): boolean {
  if (result.status !== 'pass') return false;
  if (result.check in SPANS) return result.value_mm === undefined;
  return result.check in COUNTED && !result.count;
}

/** The result's short label, such as "Overhang 62°" or "Wall 0.60 mm" for one past its limit. */
export function resultLabel(result: CheckResult): string {
  if (result.status !== 'pass') {
    if (result.check === 'overhang' && result.angle_deg !== undefined) {
      return t('checks.label.overhangAt', { deg: num(result.angle_deg) });
    }
    if (result.check === 'horizontal_hole' && result.value_mm !== undefined) {
      return t('checks.label.holeAt', { mm: mm(result.value_mm) });
    }
    if (result.check === 'bridge' && result.value_mm !== undefined) {
      return t('checks.label.bridgeAt', { mm: mm(result.value_mm) });
    }
    if (result.check in COUNTED && result.count !== undefined) {
      const { label, labels } = COUNTED[result.check as Counted];
      return result.count === 1 ? t(label) : t(labels, { count: result.count });
    }
    if (result.check === 'min_wall' && result.value_mm !== undefined) {
      return t('checks.label.wallAt', { mm: mm(result.value_mm) });
    }
    if (result.check === 'smallest_feature' && result.value_mm !== undefined) {
      return t('checks.label.detailAt', { mm: mm(result.value_mm) });
    }
    if (result.check === 'text_size' && result.value_mm !== undefined) {
      return t('checks.label.textAt', { mm: mm(result.value_mm) });
    }
    if (result.check === 'tooth_size' && result.value_mm !== undefined) {
      return t('checks.label.toothAt', { mm: mm(result.value_mm) });
    }
  }
  if (result.check === 'build_volume' && result.status === 'fail') {
    return t('checks.label.tooBig');
  }
  return checkName(result.check);
}

/** What a hole or a bridge measures against its limit, and the faces past it. */
function spanDetail(result: CheckResult & { check: keyof typeof SPANS }, limit: number): string {
  const keys = SPANS[result.check];
  if (result.value_mm === undefined) return t(keys.none);
  const words = { value: mm(result.value_mm), limit: mm(limit) };
  if (result.status === 'pass') return t(keys.pass, words);
  const faces = result.faces ?? [];
  if (faces.length === 0) return t(keys.unnamed, words);
  return t(faces.length === 1 ? keys.one : keys.many, { ...words, faces: named(faces) });
}

/** What a check that counts found, and on which faces. */
function countDetail(check: Counted, result: CheckResult): string {
  const keys = COUNTED[check];
  if (!result.count) return t(keys.none);
  const faces = result.faces ?? [];
  if (faces.length === 0) return t(keys.unnamed);
  return t(faces.length === 1 ? keys.one : keys.many, { faces: named(faces) });
}

const WALLS: Record<'min_wall' | 'smallest_feature', Record<'pass' | 'none' | 'one' | 'many' | 'unnamed', MessageKey>> = {
  min_wall: {
    pass: 'checks.detail.wallPass',
    none: 'checks.detail.wallNone',
    one: 'checks.detail.wallFace',
    many: 'checks.detail.wallFaces',
    unnamed: 'checks.detail.wallUnnamed',
  },
  smallest_feature: {
    pass: 'checks.detail.featurePass',
    none: 'checks.detail.featureNone',
    one: 'checks.detail.featureFace',
    many: 'checks.detail.featureFaces',
    unnamed: 'checks.detail.featureUnnamed',
  },
};

/** A wall check's words: the thinnest wall against its limit, and the faces under it. */
function wallDetail(result: CheckResult & { check: 'min_wall' | 'smallest_feature' }, limit: number): string {
  const keys = WALLS[result.check];
  // The core measured no wall: none stands upright, or each ray met a corner.
  if (result.value_mm === undefined) return t(keys.none, { limit: mm(limit) });
  const words = { value: mm(result.value_mm), limit: mm(limit) };
  if (result.status === 'pass') return t(keys.pass, words);
  const faces = result.faces ?? [];
  if (faces.length === 0) return t(keys.unnamed, words);
  return t(faces.length === 1 ? keys.one : keys.many, { ...words, faces: named(faces) });
}

/** The words of the check on small letters: how high they are, and from which height they can be read (ACW-99). */
function textDetail(result: CheckResult): string {
  if (result.value_mm === undefined || result.limit_mm === undefined) return t('checks.detail.textNone');
  const words = { value: mm(result.value_mm), limit: mm(result.limit_mm) };
  if (result.status === 'pass') return t('checks.detail.textPass', words);
  const faces = result.faces ?? [];
  if (faces.length === 0) return t('checks.detail.textUnnamed', words);
  return t('checks.detail.textFaces', { ...words, faces: named(faces) });
}

/** The words of the check on fine teeth: their module, and from which one the nozzle draws them well (F-410). A gear always names its teeth. */
function toothDetail(result: CheckResult): string {
  if (result.value_mm === undefined || result.limit_mm === undefined) return t('checks.detail.toothNone');
  const words = { value: mm(result.value_mm), limit: mm(result.limit_mm) };
  return result.status === 'pass' ? t('checks.detail.toothPass', words) : t('checks.detail.toothFaces', { ...words, faces: named(result.faces ?? []) });
}

/** Why a check did not run, in the UI's language, with the core's reason. */
export function notCheckedDetail(reason: string): string {
  return t('checks.detail.notChecked', { reason });
}

/**
 * What the result measured, against which limit, and on which faces. Faces no
 * feature named are counted: one more of them can bring an accepted warning
 * back (F-900).
 */
export function resultDetail(result: CheckResult): string {
  const { unnamed_count: unnamed = 0, faces = [] } = result;
  const detail = measuredDetail(result);
  if (result.status === 'pass' || unnamed === 0 || faces.length === 0) return detail;
  return `${detail} ${unnamed === 1 ? t('checks.detail.alsoUnnamed') : t('checks.detail.alsoUnnameds', { count: unnamed })}`;
}

function measuredDetail(result: CheckResult): string {
  if (result.check === 'overhang' && result.limit_deg !== undefined) {
    const limit = num(result.limit_deg);
    if (result.status === 'pass') {
      return result.angle_deg !== undefined && result.angle_deg > 0
        ? t('checks.detail.overhangPass', { deg: num(result.angle_deg), limit })
        : t('checks.detail.overhangNone', { limit });
    }
    const faces = result.faces ?? [];
    if (faces.length === 0) return t('checks.detail.overhangUnnamed', { limit });
    const key = faces.length === 1 ? 'checks.detail.overhangFace' : 'checks.detail.overhangFaces';
    return t(key, { faces: named(faces), limit });
  }
  if ((result.check === 'horizontal_hole' || result.check === 'bridge') && result.limit_mm !== undefined) {
    return spanDetail({ ...result, check: result.check }, result.limit_mm);
  }
  if (result.check === 'island' || result.check === 'trapped_volume' || result.check === 'sharp_corner') {
    return countDetail(result.check, result);
  }
  if ((result.check === 'min_wall' || result.check === 'smallest_feature') && result.limit_mm !== undefined) {
    return wallDetail({ ...result, check: result.check }, result.limit_mm);
  }
  if (result.check === 'text_size') {
    return textDetail(result);
  }
  if (result.check === 'tooth_size') {
    return toothDetail(result);
  }
  if (result.check === 'build_volume') {
    return volumeDetail(result);
  }
  if (result.value_mm !== undefined && result.limit_mm !== undefined) {
    return t('checks.detail.length', { value: mm(result.value_mm), limit: mm(result.limit_mm) });
  }
  return '';
}

/** Why a part's checks are missing, in the UI's language, with the core's own words where they help. */
export function checksError(error: Failure): string {
  const key = ERRORS[error.code];
  return key ? t(key, { detail: error.detail }) : error.detail;
}

/** Whether the checks are missing because something broke, not because the part is not ready for them (F-121). */
export function checksBroke(error: Failure): boolean {
  return ['rebuild_stopped', 'check_failed', 'worker_failed'].includes(error.code);
}

/**
 * Where the faces `names` of `part` are among the bodies the viewport
 * draws: every face of a body that carries one of them, each face once, so
 * the viewport frames all of a name's faces, at each place of the part. A
 * name no drawn face carries is left out.
 */
export function facesNamed(stands: Stand[], part: string, names: readonly string[]): FaceAt[] {
  const bodies = stands.filter((s) => s.part === part);
  const found: FaceAt[] = [];
  for (const name of names) {
    for (const { key, faces } of bodies) {
      faces.forEach((carried, face) => {
        if (carried.includes(name) && !found.some((f) => f.body === key && f.face === face)) {
          found.push({ body: key, face });
        }
      });
    }
  }
  return found;
}

/**
 * The name a click on face `face` of `body` selects, as the core picks it
 * (F-110): the one fewest faces of the part carry, the first in name order
 * among equals. `null` when the face has no name.
 */
function clickedName(bodies: BodyMesh[], body: BodyMesh, face: number): string | null {
  const counts = new Map<string, number>();
  for (const b of bodies) {
    for (const carried of b.faces) {
      for (const name of new Set(carried)) counts.set(name, (counts.get(name) ?? 0) + 1);
    }
  }
  const own = [...(body.faces[face] ?? [])].sort(
    (a, b) => (counts.get(a) ?? 0) - (counts.get(b) ?? 0) || (a < b ? -1 : a > b ? 1 : 0),
  );
  return own[0] ?? null;
}

/**
 * The clicks that select the faces `names` of `part`: the first alone, the
 * others added. Each name is selected through a face whose click selects
 * that very name, which takes in all its faces. A name no click selects
 * is selected through each face that carries it. No name is clicked twice,
 * since a second click on a selected name takes it out again.
 */
export function selectionOf(meshes: PartMesh[], part: string, names: readonly string[]): { target: SelectTarget; add: boolean }[] {
  const bodies = meshes.find((m) => m.part === part)?.bodies ?? [];
  const clicks: { handle: string; face: number }[] = [];
  const clicked = new Set<string>();
  const click = (body: BodyMesh, face: number) => {
    const name = clickedName(bodies, body, face);
    if (name !== null && !clicked.has(name)) {
      clicked.add(name);
      clicks.push({ handle: body.handle, face });
    }
  };
  for (const name of names) {
    const carriers = bodies.flatMap((body) =>
      body.faces.flatMap((carried, face) => (carried.includes(name) ? [{ body, face }] : [])),
    );
    const exact = carriers.find(({ body, face }) => clickedName(bodies, body, face) === name);
    if (exact) {
      click(exact.body, exact.face);
    } else {
      for (const { body, face } of carriers) click(body, face);
    }
  }
  return clicks.map((face, i) => ({ target: { face: { ...face, part } }, add: i > 0 }));
}

/**
 * Selects the faces `names` of `part` and has the viewport frame them: a
 * finding's Show button, and a click on its blocker (F-504, F-906).
 */
export async function showFaces(core: CoreState, view: View, part: string, names: readonly string[]): Promise<void> {
  view.frame(part, [...names]);
  for (const { target, add } of selectionOf(core.meshes, part, names)) {
    if (!(await core.selectTarget(target, add))) return;
  }
}

// The issues panel's words for the core's checks slice (F-504, F-802). The
// core checks and decides pass, warn or fail; this file only words a
// result and finds the faces a finding names in the meshes slice. Face
// names come from the model and show as text (F-810).
import type { CheckName, CheckResult, PrintCheckStatus, Failure, PartMesh, SelectTarget } from './core';
import { locale, t, type MessageKey } from './i18n/index.svelte';

const NAMES: Record<CheckName, MessageKey> = {
  overhang: 'checks.name.overhang',
  min_wall: 'checks.name.minWall',
  smallest_feature: 'checks.name.smallestFeature',
  build_volume: 'checks.name.buildVolume',
};

const STATUS: Record<PrintCheckStatus, MessageKey> = {
  pass: 'checks.status.pass',
  warn: 'checks.status.warn',
  fail: 'checks.status.fail',
};

const ERRORS: Record<string, MessageKey> = {
  no_target: 'checks.error.noTarget',
  target_unusable: 'checks.error.targetUnusable',
  not_built: 'checks.error.notBuilt',
  check_failed: 'checks.error.checkFailed',
  worker_failed: 'checks.error.workerFailed',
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

/** The result's short label, such as "Overhang 62°" for one past its limit. */
export function resultLabel(result: CheckResult): string {
  if (result.check === 'overhang' && result.status !== 'pass' && result.angle_deg !== undefined) {
    return t('checks.label.overhangAt', { deg: num(result.angle_deg) });
  }
  return checkName(result.check);
}

/** What the result measured, against which limit. */
export function resultDetail(result: CheckResult): string {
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
    return t(key, { faces: faces.join(', '), limit });
  }
  if (result.excess_mm?.some((e) => e > 0)) {
    return t('checks.detail.excess', { x: mm(result.excess_mm[0] ?? 0), y: mm(result.excess_mm[1] ?? 0), z: mm(result.excess_mm[2] ?? 0) });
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

/**
 * Where the faces `names` of `part` are in the meshes slice: one face of
 * a body for each name, the first that carries it, each face once. A name
 * no drawn face carries is left out.
 */
export function facesNamed(meshes: PartMesh[], part: string, names: readonly string[]): { handle: string; face: number }[] {
  const bodies = meshes.find((m) => m.part === part)?.bodies ?? [];
  const found: { handle: string; face: number }[] = [];
  for (const name of names) {
    for (const body of bodies) {
      const face = body.faces.findIndex((carried) => carried.includes(name));
      if (face >= 0) {
        if (!found.some((f) => f.handle === body.handle && f.face === face)) {
          found.push({ handle: body.handle, face });
        }
        break;
      }
    }
  }
  return found;
}

/** The selection a click on a finding makes: its faces, the first one alone, the others added. */
export function selectionOf(faces: { handle: string; face: number }[]): { target: SelectTarget; add: boolean }[] {
  return faces.map((face, i) => ({ target: { face }, add: i > 0 }));
}

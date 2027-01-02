// What the viewport writes on the model (F-109; docs/architecture.md,
// "Labels"): the name of each picked face and edge, how much each size of a
// waiting change grows or shrinks (F-205), a sign at each open warning and
// failure (F-504), and the sizes of what is picked, for a click to change
// them (F-107). The core decides all of it. This file only words it
// and says at which faces of the bodies in view it stands. Names come from
// the model and show as text (F-810).
import { facesNamed, resultLabel, statusName } from './checks';
import type { CheckName, CheckResult, PartChecks, SizeChange } from './core';
import { draggable, ownSizeName, ownSizeText, type OwnSize } from './edit/own-size';
import { t, type MessageKey } from './i18n/index.svelte';
import { featureName, fullName, partName } from './names.svelte';
import type { LabelKind } from './viewport/label-places';
import type { EdgeRef, FaceRef } from './viewport/measure';
import type { EdgesBetween, FaceAt, LabelPlace } from './viewport/scene';
import type { Stand } from './viewport/stands';

/** One label of the view. */
export interface ViewLabel {
  /** Names it among the labels. */
  id: string;
  kind: LabelKind;
  text: string;
  /** What it may point at, the best first: it stands at the first one in sight. */
  places: LabelPlace[];
  /** What a click on a sign does, and what it says of the findings. */
  sign?: { status: 'warn' | 'fail'; action: string; title: string };
  /** The size a click opens, and whether an arrow at its face drags it. */
  own?: { size: OwnSize; action: string; title: string; drags: boolean };
}

/** A picked face or edge, or all that a feature made, and where it shows. */
interface Named {
  part: string;
  reference: FaceRef | EdgeRef | { feature: string };
  faces: FaceAt[];
  edges: EdgesBetween[];
}

/** What `reference` of `part` reads as on the model. */
function nameOf(part: string, reference: Named['reference']): string {
  if ('feature' in reference) return featureName(part, reference.feature);
  return 'face' in reference ? reference.face : t('labels.edge', { a: reference.edge[0], b: reference.edge[1] });
}

/** The name of each picked thing. Two of them may share a name, as two holes of one feature do. */
export function nameLabels(picked: readonly Named[]): ViewLabel[] {
  return picked.map(({ part, reference, faces, edges }, i) => ({
    id: `name:${i}`,
    kind: 'name',
    text: nameOf(part, reference),
    places: [...faces.map((face) => ({ ghost: false, face })), ...edges.map((edge) => ({ ghost: false, edge }))],
  }));
}

/** The action that opens a size where it stands. */
export const ownAction = ({ feature, name }: OwnSize): string => `size.edit.${feature}.${name}`;

/** What a click on a size does: the texts of its action and of its button. */
export const ownTitle = (size: OwnSize): [MessageKey, Record<string, string>] => [
  size.field === null ? 'size.why' : 'size.edit',
  { what: ownSizeName(size), feature: fullName(size.part, size.feature), value: ownSizeText(size, size.value) },
];

/** Each of `sizes` at its faces among the bodies `stands`, the picked one first. */
export function ownLabels(sizes: readonly OwnSize[], stands: Stand[]): ViewLabel[] {
  return sizes.map((size) => ({
    id: size.id,
    kind: 'own',
    text: ownSizeText(size, size.value),
    places: facesNamed(stands, size.part, size.faces).map((face) => ({ ghost: false, face })),
    own: { size, action: ownAction(size), title: t(...ownTitle(size)), drags: draggable(size) },
  }));
}

/** How much each of `sizes` changes, at the faces of the ghost's bodies `stands`. */
export function sizeLabels(sizes: readonly SizeChange[], stands: Stand[]): ViewLabel[] {
  return sizes.map(({ part, feature, size, change, unit, faces }) => ({
    id: `size:${part}:${feature}:${size}`,
    kind: 'size',
    // A minus sign as long as the plus, in place of the hyphen.
    text: t(unit === 'deg' ? 'preview.deg' : 'preview.mm', { value: `${change < 0 ? '−' : '+'}${Math.abs(change).toFixed(2)}` }),
    places: facesNamed(stands, part, faces).map((face) => ({ ghost: true, face })),
  }));
}

/** A warning or a failure the user has not answered for (F-900), which names faces. */
export interface Finding {
  part: string;
  check: CheckName;
  result: CheckResult;
}

/** The open findings of `checks` that name faces, the failures first. */
export function openFindings(checks: readonly PartChecks[]): Finding[] {
  const found = checks.flatMap(({ part, results, accepted }) =>
    results
      .filter(({ check, status, faces }) => {
        const open = (status === 'fail' || status === 'warn') && !accepted.some((a) => a.check === check);
        return open && (faces?.length ?? 0) > 0;
      })
      .map((result) => ({ part, check: result.check, result })),
  );
  const worse = (finding: Finding) => (finding.result.status === 'fail' ? 0 : 1);
  return found.sort((a, b) => worse(a) - worse(b));
}

/** The action that opens a finding's row in the Checks tab. */
export const findingAction = ({ part, check }: Finding): string => `checks.open.${part}.${check}`;

/**
 * One sign for each open finding, however many faces it names: it stands at
 * the first of them in sight, and its row selects them all. Findings of a
 * part that share a face share the sign, since it speaks of the same place:
 * it looks like the worst of them and opens that one's row, and its title
 * names them all.
 */
export function signLabels(findings: readonly Finding[], stands: Stand[]): ViewLabel[] {
  let signs: { part: string; faces: Set<string>; findings: Finding[] }[] = [];
  for (const finding of findings) {
    const faces = finding.result.faces ?? [];
    // One finding can be the link between two signs, which are one then.
    const shared = signs.filter((sign) => sign.part === finding.part && faces.some((face) => sign.faces.has(face)));
    const first = shared[0] ?? { part: finding.part, faces: new Set(), findings: [] };
    const others = shared.slice(1);
    if (shared.length === 0) signs.push(first);
    first.findings.push(...others.flatMap((other) => other.findings), finding);
    [...others.flatMap((other) => [...other.faces]), ...faces].forEach((face) => first.faces.add(face));
    signs = signs.filter((sign) => !others.includes(sign));
  }
  return signs.map(({ part, faces, findings }) => {
    // The failures came first, so the worst is the first of them.
    const worst = findings[0]!;
    const said = findings.map(({ result }) => t('labels.finding', { status: statusName(result.status), finding: resultLabel(result) }));
    return {
      id: `sign:${part}:${worst.check}`,
      kind: 'sign',
      text: '!',
      places: facesNamed(stands, part, [...faces]).map((face) => ({ ghost: false, face })),
      sign: {
        status: worst.result.status === 'fail' ? 'fail' : 'warn',
        action: findingAction(worst),
        title: t('labels.sign', { part: partName(part), findings: said.join(' ') }),
      },
    };
  });
}

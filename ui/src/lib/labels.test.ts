import { afterEach, describe, expect, it } from 'vitest';
import type { CheckResult, PartChecks, SizeChange } from './core';
import { setLocale } from './i18n/index.svelte';
import { findingAction, nameLabels, openFindings, signLabels, sizeLabels } from './labels';
import type { Stand } from './viewport/stands';

const stand = (key: string, part: string, faces: string[][]): Stand => ({ key, handle: key, part, place: null, pose: null, faces, standard: false });
const MOUNT = stand('a', 'mount', [['base.start'], ['base.end', 'top.start'], ['bore[m].wall'], ['bore[n].wall']]);
const GEAR = stand('b', 'gear', [['base.end']]);

const checked = (part: string, results: CheckResult[], accepted: CheckResult['check'][] = []): PartChecks => ({
  part,
  state: 'checked',
  made_for: null,
  results,
  not_checked: [],
  accepted: accepted.map((check) => ({ check, reason: null, supports: true })),
  worst: null,
  error: null,
  fits: null,
  waiting_corrections: [],
  components: [],
  orientation: { face: null, up: '+Z', load: null, lost: null, ways: [], better: false, scoring: false },
});
const overhang = (faces: string[]): CheckResult => ({ check: 'overhang', status: 'warn', angle_deg: 62, limit_deg: 45, faces });
const island = (faces: string[]): CheckResult => ({ check: 'island', status: 'fail', count: faces.length, faces });

afterEach(() => setLocale('en'));

describe('nameLabels', () => {
  it('names a picked face and an edge, and keeps two of one name apart', () => {
    const labels = nameLabels([
      { part: 'mount', reference: { face: 'base.end' }, faces: [{ body: 'a', face: 1 }], edges: [] },
      { part: 'mount', reference: { face: 'base.end' }, faces: [{ body: 'b', face: 0 }], edges: [] },
      { part: 'mount', reference: { edge: ['base.end', 'base.side[front]'] }, faces: [], edges: [{ body: 'a', a: [1], b: [2] }] },
    ]);
    expect(labels.map((l) => l.text)).toEqual(['base.end', 'base.end', 'Edge base.end, base.side[front]']);
    expect(new Set(labels.map((l) => l.id)).size).toBe(3);
    expect(labels[2]!.places).toEqual([{ ghost: false, edge: { body: 'a', a: [1], b: [2] } }]);
  });
});

describe('sizeLabels', () => {
  it('says how much a size grows or shrinks, at the ghost of its part', () => {
    const size = (change: number, unit: SizeChange['unit'], faces: string[]): SizeChange => ({ part: 'mount', feature: 'base', size: `s${change}`, change, unit, faces });
    const labels = sizeLabels([size(3, 'mm', ['base.end']), size(-0.5, 'mm', ['bore[n].wall']), size(12.345, 'deg', [])], [MOUNT, GEAR]);
    expect(labels.map((l) => l.text)).toEqual(['+3.00 mm', '−0.50 mm', '+12.35°']);
    expect(labels.map((l) => l.places)).toEqual([[{ ghost: true, face: { body: 'a', face: 1 } }], [{ ghost: true, face: { body: 'a', face: 3 } }], []]);
  });
});

describe('signLabels', () => {
  it('marks each face of an open finding, the failures first', () => {
    const findings = openFindings([
      checked('mount', [overhang(['bore[m].wall', 'bore[n].wall']), { check: 'sharp_corner', status: 'note', count: 1, faces: ['base.end'] }]),
      checked('gear', [island(['base.end']), { check: 'build_volume', status: 'fail' }]),
    ]);
    // A note is no warning, and a part too big for the printer has no face to mark.
    expect(findings.map(findingAction)).toEqual(['checks.open.gear.island', 'checks.open.mount.overhang']);
    const labels = signLabels(findings, [MOUNT, GEAR]);
    expect(labels.map(({ places, sign }) => [sign!.status, places])).toEqual([
      ['fail', [{ ghost: false, face: { body: 'b', face: 0 } }]],
      ['warn', [{ ghost: false, face: { body: 'a', face: 2 } }]],
      ['warn', [{ ghost: false, face: { body: 'a', face: 3 } }]],
    ]);
    expect(labels[1]!.sign!.title).toBe('Mount: Warning: Overhang 62°. Click for its row in the Checks tab.');
  });

  it('leaves out a warning the user accepted', () => {
    expect(openFindings([checked('mount', [overhang(['base.end'])], ['overhang'])])).toEqual([]);
  });

  it('shares one sign among the findings of a face: the worst says how it looks and what it opens', () => {
    setLocale('de');
    const findings = openFindings([checked('mount', [overhang(['base.end', 'bore[m].wall']), island(['base.end'])])]);
    const [shared, other, ...rest] = signLabels(findings, [MOUNT]);
    expect(rest).toEqual([]);
    expect([shared!.sign!.status, shared!.sign!.action]).toEqual(['fail', 'checks.open.mount.island']);
    expect(shared!.sign!.title).toContain('Überhang 62°');
    expect(other!.sign!.action).toBe('checks.open.mount.overhang');
  });

  it('has no place for a finding of a hidden part', () => {
    const labels = signLabels(openFindings([checked('mount', [overhang(['base.end'])])]), [GEAR]);
    expect(labels.every((l) => l.places.length === 0)).toBe(true);
  });
});

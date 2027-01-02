import { afterEach, describe, expect, it } from 'vitest';
import type { CheckResult, PartChecks, SizeChange } from './core';
import { setLocale } from './i18n/index.svelte';
import type { OwnSize } from './edit/own-size';
import { findingAction, nameLabels, openFindings, ownLabels, signLabels, sizeLabels } from './labels';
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
  accepted: accepted.map((check) => ({ check, reason: null, supports: true, whole_part: false })),
  with_supports: false,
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

describe('ownLabels', () => {
  it('stands at the faces of the saved model, and says what a click does', () => {
    const size: OwnSize = { id: 'own:mount:bore:diameter_mm', part: 'mount', feature: 'bore', name: 'diameter_mm', value: 3, unit: 'mm', faces: ['bore[m].wall', 'bore[n].wall'], field: 'diameter_mm', moves: null, held: 3, parameter: null };
    const [plain, worked, thick] = ownLabels([size, { ...size, field: null, held: null }, { ...size, name: 'distance_mm', faces: ['base.end'], field: 'distance_mm', moves: 1 }], [MOUNT, GEAR]);
    expect(plain).toMatchObject({ kind: 'own', text: 'Ø 3.00 mm', own: { action: 'size.edit.bore.diameter_mm', title: 'Change Diameter of Mount · Bore: Ø 3.00 mm', drags: false } });
    expect(plain!.places).toEqual([{ ghost: false, face: { body: 'a', face: 2 } }, { ghost: false, face: { body: 'a', face: 3 } }]);
    expect(worked!.own!.title).toMatch(/^Why is /);
    expect(thick!.own!.drags).toBe(true);
    // The gear has a face of that name too, and is another part.
    expect(thick!.places).toEqual([{ ghost: false, face: { body: 'a', face: 1 } }]);
  });
});

describe('signLabels', () => {
  it('marks each open finding once, however many faces it names, the failures first', () => {
    const findings = openFindings([
      checked('mount', [overhang(['bore[m].wall', 'bore[n].wall']), { check: 'sharp_corner', status: 'note', count: 1, faces: ['base.end'] }]),
      checked('gear', [island(['base.end']), { check: 'build_volume', status: 'fail' }]),
    ]);
    // A note is no warning, and a part too big for the printer has no face to mark.
    expect(findings.map(findingAction)).toEqual(['checks.open.gear.island', 'checks.open.mount.overhang']);
    const labels = signLabels(findings, [MOUNT, GEAR]);
    expect(labels.map(({ places, sign }) => [sign!.status, places])).toEqual([
      ['fail', [{ ghost: false, face: { body: 'b', face: 0 } }]],
      // It stands at the first of its faces in sight.
      ['warn', [{ ghost: false, face: { body: 'a', face: 2 } }, { ghost: false, face: { body: 'a', face: 3 } }]],
    ]);
    expect(labels[1]!.sign!.title).toBe('Mount: Warning: Overhang 62°. Click for its row in the Checks tab.');
  });

  it('leaves out what the user answered for, also a failure that supports hold', () => {
    expect(openFindings([checked('mount', [overhang(['base.end'])], ['overhang'])])).toEqual([]);
    const held = checked('mount', [overhang(['base.end']), island(['bore[m].wall'])], ['overhang', 'island']);
    expect(openFindings([held])).toEqual([]);
    expect(openFindings([{ ...held, accepted: [] }])).toHaveLength(2);
  });

  it('shares one sign among the findings of a face: the worst says how it looks and what it opens', () => {
    setLocale('de');
    const findings = openFindings([checked('mount', [overhang(['bore[m].wall', 'base.end']), island(['base.end'])])]);
    const [shared, ...rest] = signLabels(findings, [MOUNT]);
    expect(rest).toEqual([]);
    expect([shared!.sign!.status, shared!.sign!.action]).toEqual(['fail', 'checks.open.mount.island']);
    expect(shared!.sign!.title).toContain('Überhang 62°');
    // At the place of the worst first.
    expect(shared!.places).toEqual([{ ghost: false, face: { body: 'a', face: 1 } }, { ghost: false, face: { body: 'a', face: 2 } }]);
  });

  it('keeps findings of other places and other parts apart, until one links them', () => {
    const bridge = (faces: string[]): CheckResult => ({ check: 'bridge', status: 'warn', value_mm: 14, limit_mm: 10, faces });
    const apart = [checked('mount', [overhang(['base.end']), bridge(['bore[m].wall'])]), checked('gear', [overhang(['base.end'])])];
    expect(signLabels(openFindings(apart), [MOUNT, GEAR])).toHaveLength(3);
    const hole: CheckResult = { check: 'horizontal_hole', status: 'warn', value_mm: 8, limit_mm: 6, faces: ['base.end', 'bore[m].wall'] };
    const linked = [checked('mount', [overhang(['base.end']), bridge(['bore[m].wall']), hole])];
    const [one, ...rest] = signLabels(openFindings(linked), [MOUNT]);
    expect(rest).toEqual([]);
    expect(one!.places).toHaveLength(2);
  });

  it('has no place for a finding of a hidden part', () => {
    const labels = signLabels(openFindings([checked('mount', [overhang(['base.end'])])]), [GEAR]);
    expect(labels.every((l) => l.places.length === 0)).toBe(true);
  });
});

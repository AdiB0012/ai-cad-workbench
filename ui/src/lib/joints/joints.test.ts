import { describe, expect, it } from 'vitest';
import MENU_TOOLS from '../core/mock-tools.json';
import { mockSuggested } from '../core/mock-joints';
import type { AddedJoint, JointKind, JointOption, MenuTool, NeedsSupport, PartMesh, PartView, Selected } from '../core/types';
import { setLocale } from '../i18n/index.svelte';
import { afterwards, asks, freeJointId, holds, inputFor, listed, mm, MOST_PLACES, needs, pickedOf, supports, supportWhy, whyNot, type Typed } from './choice';
import { jointPicture, PICTURED } from './pictures';
import { apart, offersJoints, startOf, wrongFace } from './pieces';

// The tools as the core lists them: `mock-tools.json` is written from the
// registry by a test in crates/acw-tools/tests/catalogue.rs.
const TOOLS = MENU_TOOLS as unknown as MenuTool[];
const JOINT = TOOLS.find((tool) => tool.name === 'add_joint')!.input.properties as unknown as {
  kind: { enum: JointKind[] };
  count: { maximum: number };
};
const KINDS = JOINT.kind.enum;

const cut = (comesApart?: boolean) => mockSuggested(comesApart).joints;
const joint = (kind: JointKind): JointOption => cut().find((j) => j.kind === kind)!;

const face = (part: string, name: string): Selected => ({ part, kind: 'face', reference: { face: name } });
function mesh(part: string, bodies: Record<string, string[]>, standard: string[] = []): PartMesh {
  return {
    part,
    state: 'ready',
    error: null,
    bodies: Object.entries(bodies).map(([body, faces]) => ({
      body,
      handle: `${part}/${body}`,
      triangles: 12,
      faces: faces.map((name) => [name]),
      edges: [],
      standard_part: standard.includes(body),
    })),
  };
}
const HALVES = [mesh('front', { main: ['body.end', 'body.side[right]'] }), mesh('rear', { main: ['body.end', 'body.side[left]'] })];
const A = { part: 'front', face: 'body.side[right]' };
const B = { part: 'rear', face: 'body.side[left]' };

describe('the pieces of a joint (F-507)', () => {
  it('takes two faces on two pieces, in the order they were picked', () => {
    expect(startOf([face(A.part, A.face), face(B.part, B.face)], HALVES)).toEqual({ a: A, b: B });
    expect(startOf([face(B.part, B.face), face(A.part, A.face)], HALVES)).toEqual({ a: B, b: A });
  });

  it('takes one face while there is another piece to pick', () => {
    expect(startOf([face(A.part, A.face)], HALVES)).toEqual({ a: A, b: null });
    expect(startOf([face(A.part, A.face)], HALVES.slice(0, 1))).toBeNull();
    // A screw in the part is no piece of it (ACW-50).
    const screwed = [mesh('front', { main: [A.face], screw: ['screw[a].head'] }, ['screw'])];
    expect(startOf([face(A.part, A.face)], screwed)).toBeNull();
    expect(startOf([face('front', 'screw[a].head')], [...screwed, HALVES[1]!])).toBeNull();
  });

  it('starts from a whole part, whose touching piece the viewport finds', () => {
    const whole = (part: string): Selected => ({ part, kind: 'part', reference: null });
    expect(startOf([whole('front')], HALVES)).toEqual({ part: 'front' });
    expect(startOf([whole('front')], HALVES.slice(0, 1))).toBeNull();
    expect(startOf([whole('gone')], HALVES)).toBeNull();
    expect(startOf([whole('front'), face(B.part, B.face)], HALVES)).toBeNull();
  });

  it('starts from nothing else', () => {
    expect(startOf([], HALVES)).toBeNull();
    expect(startOf([{ part: 'front', kind: 'edge', reference: { edge: ['body.end', A.face] } }], HALVES)).toBeNull();
    const three = [face(A.part, A.face), face(B.part, B.face), face('rear', 'body.end')];
    expect(startOf(three, HALVES)).toBeNull();
    expect(startOf([face(A.part, A.face), face('front', 'body.end')], HALVES)).toBeNull();
    expect(startOf([face('front', 'gone.end')], HALVES)).toBeNull();
  });

  it('tells two bodies of one part apart', () => {
    const split = [mesh('floor', { main: [A.face], second: [B.face] })];
    expect(apart({ part: 'floor', face: A.face }, { part: 'floor', face: B.face }, split)).toBe(true);
    expect(apart({ part: 'floor', face: A.face }, { part: 'floor', face: A.face }, split)).toBe(false);
  });

  it('takes no round face and none of a standard part, and says which click was on the first piece', () => {
    const round = (piece: { face: string }) => piece.face !== 'bore.wall';
    const bored = [mesh('front', { main: [A.face, 'bore.wall'], screw: ['screw[a].head'] }, ['screw']), HALVES[1]!];
    expect(startOf([face('front', 'bore.wall')], bored, round)).toBeNull();
    expect(startOf([face(B.part, B.face), face('front', 'bore.wall')], bored, round)).toBeNull();
    expect(startOf([face(A.part, A.face)], bored, round)).toEqual({ a: A, b: null });
    expect(wrongFace(A, null, bored, true)).toBeNull();
    expect(wrongFace(B, A, bored, true)).toBeNull();
    expect(wrongFace({ part: 'front', face: 'bore.wall' }, null, bored, false)).toBe('unfit');
    // A screw is none, as the first piece and as the second one.
    expect(wrongFace({ part: 'front', face: 'screw[a].head' }, null, bored, true)).toBe('unfit');
    expect(wrongFace({ part: 'front', face: 'screw[a].head' }, B, bored, true)).toBe('unfit');
    expect(wrongFace(A, A, bored, true)).toBe('same');
  });

  it('needs both tools of the core', () => {
    expect(offersJoints(TOOLS)).toBe(true);
    expect(offersJoints(TOOLS.filter((tool) => tool.name !== 'suggest_joints'))).toBe(false);
  });
});

describe('the choice of a joint', () => {
  it('has every kind the tool takes, with a picture that shows both pieces', () => {
    expect([...PICTURED].sort()).toEqual([...KINDS].sort());
    for (const kind of KINDS) {
      const { viewBox, shapes } = jointPicture(kind);
      // Every picture has the same size, so all show at one scale, and holds both pieces.
      expect(viewBox.split(' ').slice(2), kind).toEqual(jointPicture('pins').viewBox.split(' ').slice(2));
      expect(shapes.map((shape) => shape.role), kind).toEqual(expect.arrayContaining(['a', 'b']));
      expect(shapes.every((shape) => /^M[-\d. L]+Z?$/.test(shape.d)), kind).toBe(true);
      const [x, y, width, height] = viewBox.split(' ').map(Number) as [number, number, number, number];
      for (const [u, v] of shapes.flatMap((shape) => [...shape.d.matchAll(/(-?[\d.]+) (-?[\d.]+)/g)].map((m) => [Number(m[1]), Number(m[2])]))) {
        expect(u! >= x && u! <= x + width && v! >= y && v! <= y + height, `${kind} at ${u} ${v}`).toBe(true);
      }
    }
    // The key and the pins are drawn as parts of their own, the screws as metal.
    const roles = (kind: JointKind) => new Set(jointPicture(kind).shapes.map((shape) => shape.role));
    expect(roles('bow_tie')).toContain('key');
    expect(roles('pins')).toContain('key');
    expect(roles('screw_flange')).toContain('metal');
    expect(MOST_PLACES).toBe(JOINT.count.maximum);
  });

  it('shows what fits first, and no glued joint when the pieces must come apart', () => {
    const all = listed(cut(), null);
    expect(all).toHaveLength(KINDS.length);
    expect(all.map((j) => j.fits).lastIndexOf(true)).toBeLessThan(all.findIndex((j) => !j.fits));
    expect(listed(cut(true), true).every((j) => j.comes_apart)).toBe(true);
    expect(listed(cut(false), false)).toHaveLength(KINDS.length);
  });

  it('keeps the pick while it fits, and shows the recommended kind otherwise', () => {
    expect(pickedOf(cut(), null)?.kind).toBe('screw_flange');
    expect(pickedOf(cut(false), null)?.kind).toBe('pins');
    expect(pickedOf(cut(), 'lap')?.kind).toBe('lap');
    expect(pickedOf(cut(), 'v_guide')?.kind).toBe('screw_flange');
    expect(pickedOf(listed(cut(true), true), 'lap')?.kind).toBe('screw_flange');
    expect(pickedOf(cut().map((j) => ({ ...j, fits: false })), 'lap')).toBeNull();
  });

  it('says in a few words whether a joint comes apart, what it needs and why it does not fit', () => {
    expect((['lap', 'screw_flange', 'bow_tie', 'dovetail'] as const).map((kind) => holds(joint(kind)))).toEqual([
      'Glued, stays together',
      'Comes apart, with screws',
      'Comes apart, with a printed key',
      'Comes apart',
    ]);
    expect(needs(joint('lap'))).toBe('glue');
    expect(needs(joint('screw_flange'))).toBe('screws and heat inserts');
    expect(needs(joint('dovetail'))).toBe('nothing');
    expect(needs(joint('bow_tie'))).toContain(', ');
    expect(needs(joint('pins'))).toBe('printed pins, glue');
    expect(whyNot(joint('v_guide'), 5)).toBe('The cut is 5 mm thick. This joint needs 8 mm.');
    expect(whyNot({ ...joint('v_guide'), why_not: 'too_thick', most_mm: 12.5 }, 20)).toContain('12.5 mm');
    expect(whyNot({ ...joint('v_guide'), why_not: 'no_access' }, 5)).toBe('A screwdriver does not reach the screws.');
    expect(whyNot({ ...joint('v_guide'), why_not: null } as unknown as JointOption, 5)).toBe('It does not fit this cut.');
  });

  it('says which piece needs support as it lies, on the side of the cut that is chosen (F-504)', () => {
    const pieces = (flip: boolean) =>
      (['screw_flange', 'pins', 'lap', 'tongue_groove'] as const).map((kind) => supports(joint(kind), flip).map((need) => need.piece));
    expect(pieces(false)).toEqual([[], [], ['a'], ['a', 'b']]);
    // A kind with no other side stays as it is when the box for it is ticked.
    expect(pieces(true)).toEqual([['a', 'b'], [], ['b'], ['a', 'b']]);
    // One that does not fit says nothing.
    expect(supports(joint('v_guide'), false)).toEqual([]);

    const why = (kind: JointKind, flip: boolean) => supportWhy(joint(kind), flip, A, B);
    expect(why('screw_flange', false)).toBe('');
    expect(why('glue_tabs', false)).toBe('As Front lies on the plate, this joint needs support on it: part of it hangs in the air.');
    expect(why('screw_flange', true)).toBe(
      'As the two pieces lie on the plate, this joint needs support on both: it reaches lower than the piece itself. Without “Other side” it needs none.',
    );
    // The other side is named only where it helps.
    const other = { ...joint('lap'), needs_support_flipped: [] };
    expect(supportWhy(other, false, A, B)).toMatch(/: part of it hangs in the air\. With “Other side” it needs none\.$/);
    expect(why('tongue_groove', false)).toBe('As the two pieces lie on the plate, this joint needs support on both: part of it hangs in the air.');
  });

  it('says when a piece needs no support the other way up, where the other side of the cut does not help', () => {
    const why = (needs_support: NeedsSupport[]) => supportWhy({ ...joint('lap'), needs_support, needs_support_flipped: needs_support }, false, A, B);
    expect(supportWhy(joint('lap'), true, A, B)).toBe(
      'As Rear lies on the plate, this joint needs support on it: part of it hangs in the air. Laid on the plate the other way up, Rear needs none.',
    );
    expect(why([{ piece: 'a', why: 'over', turn_over: true }, { piece: 'b', why: 'over', turn_over: true }])).toMatch(
      /this joint needs support on both: part of it hangs in the air\. Laid on the plate the other way up, neither piece needs any\.$/,
    );
    // Two reasons are two sentences, and only the piece that gains by it is named.
    expect(why([{ piece: 'a', why: 'wide_hole' }, { piece: 'b', why: 'no_slope', turn_over: true }])).toBe(
      'As Front lies on the plate, this joint needs support on it: its holes lie on their side and are too wide to hold their own top. ' +
        'As Rear lies on the plate, this joint needs support on it: there is no room for a lower end that slopes by 45 degrees. ' +
        'Laid on the plate the other way up, Rear needs none.',
    );
  });

  it('writes a length as the window\'s language does', () => {
    expect([mm(4.5), mm(11.196), mm(80), mm(1234.5)]).toEqual(['4.5', '11.2', '80', '1234.5']);
    setLocale('de');
    expect(mm(4.5)).toBe('4,5');
    setLocale('en');
  });
});

describe('the call that adds a joint', () => {
  const typed: Typed = { id: 'joint_1', intent: 'Connects both halves', count: '', fit: '', screw: '', flip: false };
  const same = { id: 'joint_1', intent: 'Connects both halves', a: A, b: B };

  it('leaves out what the user left to the app', () => {
    expect(inputFor('pins', A, B, typed)).toEqual({ ...same, kind: 'pins' });
    expect(inputFor('screw_flange', A, B, { ...typed, id: ' joint_1 ', count: ' 3 ', fit: 'loose', screw: 'M4', flip: true })).toEqual({
      ...same,
      kind: 'screw_flange',
      count: 3,
      fit: 'loose',
      screw: 'M4',
      flip: true,
    });
  });

  it('sends only what the kind takes, also when more was typed for another one', () => {
    const all = { ...typed, count: '3', fit: 'press', screw: 'M4', flip: true };
    expect(inputFor('v_guide', A, B, all)).toEqual({ ...same, kind: 'v_guide', fit: 'press' });
    expect(inputFor('pins', A, B, all)).toEqual({ ...same, kind: 'pins', fit: 'press', count: 3 });
    expect(inputFor('lap', A, B, all)).toEqual({ ...same, kind: 'lap', fit: 'press', flip: true });
    expect(KINDS.filter((kind) => asks(kind, 'screw'))).toEqual(['screw_flange']);
  });

  it('waits while a field holds what the tool cannot take', () => {
    for (const wrong of [{ count: '0' }, { count: '13' }, { count: '2.5' }, { count: 'two' }, { id: ' ' }, { intent: '' }]) {
      expect(inputFor('pins', A, B, { ...typed, ...wrong }), JSON.stringify(wrong)).toBeNull();
    }
    // A number for a kind that has none to choose is not looked at.
    expect(inputFor('lap', A, B, { ...typed, count: 'two' })).not.toBeNull();
  });

  it('names the joint after no feature of the two pieces and no part', () => {
    const part = (id: string, ...ids: string[]) => ({ id, features: ids.map((feature) => ({ id: feature })) }) as unknown as PartView;
    expect(freeJointId([A, B], [part('front', 'body'), part('rear')])).toBe('joint_1');
    expect(freeJointId([A, B], [part('front', 'joint_1_pins'), part('rear', 'joint_1_pin_holes')])).toBe('joint_2');
    expect(freeJointId([A, B], [part('front'), part('rear'), part('joint_1_key')])).toBe('joint_2');
    // Another part's features are none of theirs, and joint_10 is not joint_1.
    expect(freeJointId([A, B], [part('front', 'joint_10_pins'), part('rear'), part('wing', 'joint_1_pins')])).toBe('joint_1');
  });

  it('says what to buy, print and glue, and which piece grew', () => {
    const built: AddedJoint = {
      kind: 'bow_tie',
      added: [],
      buy: [],
      print: [{ part: 'joint_1_key', count: 2 }],
      glue: 'for_strength',
      adds_mm: 0,
      needs_support: [],
    } as unknown as AddedJoint;
    expect(afterwards(built, A, B)).toEqual(['To print as well: 2 × Joint 1 key.', expect.stringContaining('without glue')]);
    const nothing = afterwards({ ...built, print: [], glue: 'none', adds_mm: 3, adds_b_mm: 4 }, A, B);
    expect(nothing).toHaveLength(3);
    expect(nothing[1]).toBe('Front got 3 mm longer.');
    expect(nothing[2]).toBe('Rear got 4 mm longer.');
    const hanging = afterwards({ ...built, print: [], glue: 'needed', needs_support: [{ piece: 'b', why: 'over' }] }, A, B);
    expect(hanging[0]).toBe('Print Rear with supports: the joint hangs over as the part lies.');
    const turned = afterwards({ ...built, print: [], glue: 'needed', needs_support: [{ piece: 'a', why: 'over', turn_over: true }] }, A, B);
    expect(turned[0]).toBe('Print Front with supports, or the other way up, where it needs none.');
  });
});

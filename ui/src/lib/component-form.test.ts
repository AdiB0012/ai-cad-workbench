import { describe, expect, it } from 'vitest';
import { fromAbove, fromSide, holePlaces } from './component-drawing';
import { copyOf, draftOf, formOf, type ComponentForm } from './component-form';
import { componentTitle, unmeasuredText } from './component-text';
import BUILT_IN from './core/mock-components.json';
import { MockComponents } from './core/mock-components';
import type { ComponentDraft, ComponentSpec, ComponentsView } from './core';

const all = (BUILT_IN as unknown as ComponentsView).components;
const spec = (id: string): ComponentSpec => {
  const found = all.find((c) => c.id === id)?.spec;
  if (!found) throw new Error(id);
  return found;
};
const MOTOR = 'hobbywing-quicrun-3652sl-g2';

/** The form of the motor after `change`. */
function motor(change: (form: ComponentForm) => void = () => {}): ComponentForm {
  const form = formOf(spec(MOTOR));
  change(form);
  return form;
}

function draft(form: ComponentForm): ComponentDraft {
  const { draft, bad } = draftOf(form);
  expect(bad).toEqual([]);
  return draft!;
}

describe('the form of a component', () => {
  it('gives every built-in component back unchanged', () => {
    const library = new MockComponents();
    for (const { id } of all) {
      expect(library.save(id, draft(formOf(spec(id))))).toBe(id);
    }
    expect(library.view().components).toEqual(all);
  });

  it('reads a comma as the decimal point and leaves an empty optional field out', () => {
    const out = draft(
      motor((f) => {
        f.text['envelope.length_mm'] = ' 53,5 ';
        f.text['shaft.flat_mm'] = '';
        f.text['shaft.flat_length_mm'] = '';
      }),
    );
    expect(out.envelope.length_mm).toBe(53.5);
    expect(out.shaft).toEqual({ diameter_mm: 3.175, length_mm: 15, side: 'mount', measured: false });
  });

  it('names the fields that hold no number', () => {
    const { draft, bad } = draftOf(
      motor((f) => {
        f.model = ' ';
        f.text['envelope.length_mm'] = 'long';
        f.presence.boss = 'known';
        f.holes[0]!.count = '';
        f.presence.keep_out = 'known';
        f.zones.push({ zone: 'cables', side: 'away', reach_mm: '' });
      }),
    );
    expect(draft).toBeNull();
    expect(bad).toEqual([
      'model',
      'envelope.length_mm',
      'boss.diameter_mm',
      'boss.height_mm',
      'mount.0.count',
      'keep_out.0.reach_mm',
    ]);
  });

  it('takes whole numbers of holes only, as the core does', () => {
    for (const count of ['2.5', '-1', '0']) {
      expect(draftOf(motor((f) => (f.holes[0]!.count = count))).bad).toEqual(['mount.0.count']);
    }
  });

  it('keeps every other group while one field holds no number', () => {
    const { draft, groups } = draftOf(motor((f) => (f.text['shaft.length_mm'] = '')));
    expect(draft).toBeNull();
    const { shaft: _, ...others } = draftOf(motor()).groups;
    expect(groups).toEqual(others);
  });

  it('sends only the sizes of the shape and the layout that show', () => {
    const out = draft(
      motor((f) => {
        f.text['envelope.shape'] = 'box';
        f.text['envelope.width_mm'] = '20';
        f.text['envelope.height_mm'] = '37';
        Object.assign(f.holes[0]!, { layout: 'grid', kind: 'plain', spacing_x_mm: '49.5', spacing_y_mm: '10', diameter_mm: '4.5' });
      }),
    );
    expect(out.envelope).toEqual({ shape: 'box', length_mm: 52, width_mm: 20, height_mm: 37, measured: false });
    expect(out.mount?.holes).toEqual([{ thread: 'M3', spacing_x_mm: 49.5, spacing_y_mm: 10, diameter_mm: 4.5 }]);
  });

  it('keeps a size that is there but not known apart from one that is not there', () => {
    expect(motor().presence.boss).toBe('unknown');
    expect(draft(motor()).unknown).toEqual(['boss']);
    const none = draft(motor((f) => (f.presence.boss = 'none')));
    expect([none.unknown, none.boss]).toEqual([[], null]);
  });

  it('starts a copy as another product that nobody measured', () => {
    const measured = new MockComponents();
    measured.save(MOTOR, draft(motor((f) => (f.measured.mount = true))));
    const mine = measured.view().components.find((c) => c.id === MOTOR)!.spec!;
    expect(mine.mount?.cite).toEqual(['manual']);
    const copy = copyOf(mine, 'My motor');
    expect([copy.model, copy.measured.mount]).toEqual(['My motor', false]);
    const id = measured.save(null, draft(copy));
    expect(id).toBe('user-hobbywing-my-motor');
    const saved = measured.view().components.find((c) => c.id === id)!;
    expect(saved.spec?.sources).toBeUndefined();
    expect(saved.unmeasured.filter((u) => u.basis === 'published')).toEqual([]);
  });

  it('starts empty for a new component', () => {
    const { draft, bad } = draftOf(formOf(null));
    expect(draft).toBeNull();
    expect(bad).toEqual(['model', 'envelope.diameter_mm', 'envelope.length_mm']);
  });
});

describe('the drawing of a component', () => {
  it('puts a motor on the mount with its shaft through it', () => {
    const { shapes, box } = fromSide(spec(MOTOR));
    expect(shapes[0]).toEqual({ kind: 'rect', role: 'body', x: -18, y: 0, w: 36, h: 52 });
    expect(shapes[1]).toMatchObject({ role: 'shaft', y: -15, h: 15 });
    expect(box).toEqual({ x: -18, y: -15, w: 36, h: 67 });
  });

  it('hangs a servo below its ears, with the shaft at the far end', () => {
    const servo: ComponentDraft = {
      model: 'Servo',
      category: 'servo',
      envelope: { shape: 'box', length_mm: 40, width_mm: 20, height_mm: 37, sinks_mm: 27 },
      flange: { length_mm: 54, width_mm: 20, thickness_mm: 2.5 },
      shaft: { diameter_mm: 6, length_mm: 4, side: 'away', offset_mm: 10 },
    };
    const { shapes, box } = fromSide(servo);
    expect(shapes.map((s) => [s.role, s.y])).toEqual([
      ['body', -27],
      ['flange', 0],
      ['shaft', 10],
    ]);
    expect(box).toEqual({ x: -27, y: -27, w: 54, h: 41 });
    expect(fromAbove(servo).shapes.at(-1)).toEqual({ kind: 'circle', role: 'shaft', x: 10, y: 0, r: 3 });
  });

  it('places the holes as the core does', () => {
    const pair = holePlaces({ thread: 'M3', pitch_circle_mm: 19, count: 2, first_deg: 90 });
    expect(pair[0]![0]).toBeCloseTo(0);
    expect(pair[0]![1]).toBeCloseTo(9.5);
    expect(pair[1]![1]).toBeCloseTo(-9.5);
    expect(holePlaces({ thread: 'M3', spacing_x_mm: 25 })).toEqual([
      [-12.5, 0],
      [12.5, 0],
    ]);
    expect(holePlaces({ thread: 'M3', spacing_x_mm: 49.5, spacing_y_mm: 10 })).toHaveLength(4);
    // Holes without a place draw nothing.
    expect(holePlaces({ thread: 'M3' })).toEqual([]);
  });
});

describe('what the window says of a component', () => {
  it('names the sizes nobody measured, and the ones nobody knows', () => {
    const view = all.find((c) => c.id === MOTOR)!;
    expect(componentTitle(view.spec!)).toBe('Hobbywing QuicRun 3652SL G2 4000KV');
    expect(unmeasuredText(view.unmeasured)).toBe(
      'Not measured on the real part: body, shaft, and mounting holes. Size not known yet: boss round the shaft.',
    );
    expect(unmeasuredText([])).toBe('');
  });
});

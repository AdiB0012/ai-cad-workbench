import { describe, expect, it } from 'vitest';
import { fromAbove, fromSide, holePlaces, sheet } from './component-drawing';
import { copyOf, draftOf, fieldsOf, formOf, groupsOf, liesDown, type ComponentForm } from './component-form';
import { byCategory } from './component-list';
import { bodyText, componentTitle, electricalLines, holesText, rangeOf, rangeText, sizeLines, sourcesOf, toMeasureText, unmeasuredText, zoneLines } from './component-text';
import BUILT_IN from './core/mock-components.json';
import { MockComponents } from './core/mock-components';
import type { ComponentDraft, ComponentSpec, ComponentsView } from './core';
import { setLocale } from './i18n/index.svelte';

const all = (BUILT_IN as unknown as ComponentsView).components;
const spec = (id: string): ComponentSpec => {
  const found = all.find((c) => c.id === id)?.spec;
  if (!found) throw new Error(id);
  return found;
};
const MOTOR = 'hobbywing-quicrun-3652sl-g2';
const SHOCK = 'rc4wd-king-dual-spring-110';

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
        f.zones.push({ zone: 'cables', side: 'east', reach_mm: '', from_mm: 'low', to_mm: '' });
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
      'keep_out.0.from_mm',
    ]);
  });

  it('keeps how high a zone beside the body lies, and drops it at an end of the body (F-402)', () => {
    const zones = [
      { zone: 'cables' as const, side: 'east' as const, reach_mm: 15, from_mm: 4, to_mm: 12.5 },
      { zone: 'moving' as const, side: 'around' as const, reach_mm: 3 },
    ];
    const with_zones: ComponentSpec = { ...spec(MOTOR), keep_out: { zones, measured: true } };
    expect(draftOf(formOf(with_zones)).draft?.keep_out).toEqual({ zones, measured: true });
    const turned = formOf(with_zones);
    turned.zones[0]!.side = 'away';
    expect(draftOf(turned).draft?.keep_out?.zones[0]).toEqual({ zone: 'cables', side: 'away', reach_mm: 15 });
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

  it('asks for what the kind of component has, and keeps what is there all the same', () => {
    const groups = (id: string) => groupsOf(formOf(spec(id)));
    expect(groups(MOTOR)).toEqual(['envelope', 'flange', 'boss', 'shaft', 'bore', 'mount', 'keep_out', 'mass', 'electrical']);
    expect(groups(SHOCK)).toEqual(['envelope', 'span', 'eyes', 'rod', 'keep_out', 'mass', 'electrical']);
    expect(groups('arrma-dboots-hoons-42-100')).toContain('hex');
    expect(groups('hsp-02024-differential')).toContain('bearings');
    const form = formOf(spec(SHOCK));
    expect(fieldsOf(form, 'rod').map(({ key }) => key)).toEqual(['diameter_mm', 'housing_mm']);
    // Its eyes say how high it lies.
    expect(fieldsOf(form, 'envelope').map(({ key }) => key)).not.toContain('sinks_mm');
    form.category = 'motor_brushless';
    expect(groupsOf(form)).toEqual(expect.arrayContaining(['span', 'eyes', 'rod', 'mount']));
    expect(fieldsOf(form, 'rod').map(({ key }) => key)).toContain('housing_mm');
  });

  it('takes the word of a bearing, and leaves out a thread that is not there', () => {
    const form = formOf(spec('hsp-02024-differential'));
    form.presence.bearings = 'known';
    expect(draftOf(form).bad).toEqual(['bearings.size']);
    form.text['bearings.size'] = ' 6800 ';
    expect(draft(form).bearings).toEqual({ size: '6800', measured: false });
    const joint = formOf(spec('bambu-lab-m3-rod-end'));
    joint.text['rod.thread'] = '';
    joint.text['rod.depth_mm'] = '';
    expect(Object.keys(draft(joint).rod!)).toEqual(['diameter_mm', 'measured']);
  });

  it('starts empty for a new component', () => {
    const { draft, bad } = draftOf(formOf(null));
    expect(draft).toBeNull();
    expect(bad).toEqual(['model', 'envelope.diameter_mm', 'envelope.length_mm']);
  });
});

/** A servo as its user measured it: the built-in ones lack what a mount needs. */
const SERVO: ComponentDraft = {
  model: 'Servo',
  category: 'servo',
  envelope: { shape: 'box', length_mm: 40, width_mm: 20, height_mm: 37, sinks_mm: 27 },
  flange: { length_mm: 54, width_mm: 20, thickness_mm: 2.5 },
  shaft: { diameter_mm: 6, length_mm: 4, side: 'away', offset_mm: 10 },
  mount: { holes: [{ thread: 'M4', spacing_x_mm: 49.5, spacing_y_mm: 10, diameter_mm: 4.4 }] },
};

describe('the drawing of a component', () => {
  it('puts a motor on the mount with its shaft through it', () => {
    const { shapes, box } = fromSide(spec(MOTOR));
    expect(shapes[0]).toEqual({ kind: 'rect', role: 'body', x: -18, y: 0, w: 36, h: 52 });
    expect(shapes[1]).toMatchObject({ role: 'shaft', y: -15, h: 15 });
    expect(box).toEqual({ x: -18, y: -15, w: 36, h: 67 });
  });

  it('hangs a servo below its ears, with the shaft at the far end', () => {
    const { shapes, box } = fromSide(SERVO);
    expect(shapes.map((s) => [s.role, s.kind === 'rect' && s.y])).toEqual([
      ['body', -27],
      ['flange', 0],
      ['shaft', 10],
    ]);
    expect(box).toEqual({ x: -27, y: -27, w: 54, h: 41 });
    expect(fromAbove(SERVO).shapes.find((s) => s.role === 'shaft')).toEqual({ kind: 'circle', role: 'shaft', x: 10, y: 0, r: 3 });
  });

  it('lays a shock whose eyes nobody knows the same way, without them', () => {
    const slim = spec('rc4wd-bilstein-sz-100');
    const above = fromAbove(slim);
    // Both ends are as wide as the body, since nobody knows how wide the eyes are.
    expect(above.shapes.map((s) => s.role)).toEqual(['shaft', 'body', 'flange', 'flange']);
    const far = above.shapes[3]!;
    expect(far.kind === 'rect' && [far.x, far.w, far.h]).toEqual([expect.closeTo(95.4), expect.closeTo(9.2), 10]);
    expect([above.box.x, above.box.w]).toEqual([expect.closeTo(-4.6), expect.closeTo(109.2)]);
    expect(fromSide(slim).box).toMatchObject({ y: 0, h: 10 });
    expect(fromSide(slim).sizes.map((d) => d.mm)).toEqual([10]);
  });

  it('stands a shock of unknown length on its mounting face, as the plain body it is', () => {
    const { span: _, rod: __, ...rest } = spec('rc4wd-bilstein-sz-100');
    const short: ComponentSpec = { ...rest, unknown: ['eyes', 'span', 'rod'] };
    expect(fromSide(short).box).toEqual({ x: -5, y: 0, w: 10, h: 109.2 });
    expect([liesDown(formOf(short)), liesDown(formOf(spec('rc4wd-bilstein-sz-100')))]).toEqual([false, true]);
  });

  it('lays a shock on the flat side of its eyes, as long as it goes', () => {
    const above = fromAbove(spec(SHOCK));
    expect(above.box.x).toBeCloseTo(-4.72);
    expect(above.box.w).toBeCloseTo(119.44);
    expect(above.shapes.filter((s) => s.role === 'hole').map((s) => s.kind === 'circle' && s.x)).toEqual([0, 110]);
    // The housing ends before the far eye when the shock is pushed together.
    const housing = above.shapes.find((s) => s.role === 'body')!;
    expect(housing.kind === 'rect' && housing.x + housing.w).toBeLessThan(75 - 4.72);
    expect(above.sizes.map((d) => d.mm)).toEqual(expect.arrayContaining([110, 75, 16.8]));
    const side = fromSide(spec(SHOCK));
    expect(side.shapes.find((s) => s.role === 'flange')).toMatchObject({ y: 0, h: 6.3 });
    // A ball joint has one eye, and its shank ends where the length does.
    const joint = fromAbove(spec('bambu-lab-m3-rod-end'));
    expect(joint.shapes.filter((s) => s.role === 'hole')).toHaveLength(1);
  });

  it('draws the ends of a drive shaft, both axles of a differential, and the hex of a wheel', () => {
    const shaft = fromSide(spec('rc4me-dogbone-8x150'));
    expect(shaft.shapes.map((s) => s.role)).toEqual(['shaft', 'body', 'body']);
    expect(shaft.box.h).toBeCloseTo(spec('rc4me-dogbone-8x150').envelope.length_mm);
    const axles: ComponentDraft = { ...spec('hsp-02024-differential'), shaft: { diameter_mm: 6, length_mm: 9, side: 'both' } };
    expect(fromSide(axles).shapes.filter((s) => s.role === 'shaft').map((s) => s.kind === 'rect' && s.y)).toEqual([-9, 47]);
    const hex = fromAbove(spec('arrma-dboots-hoons-42-100')).shapes.find((s) => s.kind === 'polygon')!;
    const ys = hex.kind === 'polygon' ? hex.points.map(([, y]) => y) : [];
    expect(Math.max(...ys) - Math.min(...ys)).toBeCloseTo(17);
  });

  it('names the main sizes beside each view, the smaller of two nearer', () => {
    const said = (view: ReturnType<typeof fromAbove>) => view.sizes.map((d) => [d.at, d.level, d.round ? `Ø${d.mm}` : d.mm]);
    expect(said(fromAbove(spec(MOTOR)))).toEqual([
      ['below', 0, 'Ø36'],
      ['above', 0, 'Ø25.4'],
    ]);
    expect(said(fromSide(spec(MOTOR)))).toEqual([
      ['right', 0, 52],
      ['left', 0, 15],
    ]);
    expect(said(fromAbove(SERVO))).toEqual([
      ['below', 0, 40],
      ['right', 0, 20],
      ['above', 0, 49.5],
      ['left', 0, 10],
      ['above', 1, 54],
    ]);
    // The part below the ears and the shaft at the far end stand in one row.
    expect(said(fromSide(SERVO))).toEqual([
      ['right', 0, 37],
      ['left', 0, 27],
      ['left', 0, 4],
    ]);
    // An outrunner's two pairs of holes; a pair on the same circle shows once.
    const holes = [16, 19, 19].map((pitch_circle_mm, i) => ({ thread: 'M3', pitch_circle_mm, count: 2, first_deg: i * 60 }));
    expect(said(fromAbove({ envelope: spec(MOTOR).envelope, mount: { holes } })).slice(1)).toEqual([
      ['above', 0, 'Ø16'],
      ['above', 1, 'Ø19'],
    ]);
  });

  it('draws both views at one scale, the way they come out larger, and inside the sheet', () => {
    const on = (of: ComponentDraft, width: number, height: number) => sheet([fromAbove(of), fromSide(of)], width, height);
    // A motor's views stand beside each other, a flat battery's one below the other.
    const beside = on(spec(MOTOR), 600, 360).placed;
    expect(beside[1]!.x).toBeGreaterThan(beside[0]!.x + 100);
    const flat = on(spec('gens-ace-redline-2s-5000'), 600, 360).placed;
    expect([flat[1]!.x - flat[0]!.x, flat[1]!.y > flat[0]!.y + 100]).toEqual([0, true]);
    for (const of of [...all.map((c) => c.spec!), SERVO]) {
      for (const [width, height] of [
        [600, 360],
        [280, 210],
      ] as const) {
        const { scale, placed } = on(of, width, height);
        for (const { view, x, y } of placed) {
          const [w, h] = [(view.box.w * scale) / 2, (view.box.h * scale) / 2];
          expect(Math.min(x - w, y - h), of.model).toBeGreaterThanOrEqual(0);
          expect(x + w, of.model).toBeLessThanOrEqual(width);
          expect(y + h, of.model).toBeLessThanOrEqual(height);
        }
      }
    }
  });

  it('draws nothing out of its place for sizes that make no sense yet', () => {
    const nothing = { envelope: { shape: 'box', length_mm: 0, width_mm: 0, height_mm: 0 } } as const;
    for (const side of [fromSide(SERVO), fromSide(nothing)]) {
      const { scale, placed } = sheet([fromAbove(nothing), side], 300, 200);
      expect(scale).toBeGreaterThan(0);
      expect(scale).toBeLessThan(Infinity);
      expect(placed.every(({ x, y }) => Number.isFinite(x) && Number.isFinite(y))).toBe(true);
    }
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
    expect(toMeasureText(view.unmeasured)).toBe(
      'Still to measure on your own part: body, boss round the shaft, shaft, and mounting holes. Confirm each size under Edit.',
    );
  });

  it('gives each size one line, and leaves out what the component does not have', () => {
    const said = (of: ComponentDraft) =>
      sizeLines(of).map((line) => [line.group, line.unknown ? '?' : line.values.map((v) => [v.value, v.detail].filter(Boolean).join(' | ')).join('; ')]);
    expect(said(spec(MOTOR))).toEqual([
      ['envelope', 'Ø36 × 52 mm'],
      ['mount', '6 × M3, up to 5.5 mm deep | on a circle of 25.4 mm'],
      ['shaft', 'Ø3.175 × 15 mm | through the mount, 2.8 mm across the flat'],
      ['boss', '?'],
      ['mass', '224 g'],
    ]);
    // A mount has to know that there are no holes.
    expect(said(spec('gens-ace-redline-2s-5000'))).toEqual([
      ['envelope', '139 × 47 × 18.5 mm'],
      ['mount', ''],
      ['mass', '224 g'],
    ]);
    expect(said(SERVO)).toEqual([
      ['envelope', '40 × 20 × 37 mm | 27 mm below the mounting face'],
      ['mount', '4 × M4, the screw goes through | 49.5 × 10 mm apart, Ø4.4 mm'],
      ['shaft', 'Ø6 × 4 mm | at the far end, 10 mm off the middle'],
      ['flange', '54 × 20 × 2.5 mm'],
    ]);
    expect(sizeLines({ ...SERVO, flange: { ...SERVO.flange!, measured: true } }).map((line) => line.measured)).toEqual([false, false, false, true]);
  });

  it('says how a part of a suspension is joined, and what to measure', () => {
    const said = (id: string) =>
      sizeLines(spec(id)).map((line) => [line.group, line.unknown ? '?' : line.values.map((v) => [v.value, v.detail].filter(Boolean).join(' | ')).join('; ')]);
    expect(said(SHOCK)).toEqual([
      ['envelope', 'Ø16.8 × 119.44 mm'],
      ['span', '110 mm | from middle to middle, 75 mm pushed together'],
      ['eyes', 'M3, the screw goes through | Ø3 mm, 6.3 mm wide'],
      ['rod', 'Ø3.97 mm | in a housing of Ø12.6 mm'],
      ['mass', '28 g'],
    ]);
    expect(said('hsp-02024-differential')).toEqual(expect.arrayContaining([['shaft', '?'], ['bearings', '?']]));
    expect(said('rc4wd-bilstein-sz-100')).toContainEqual(['eyes', '?']);
    expect(said('arrma-dboots-hoons-42-100')).toContainEqual(['hex', '17 mm | across the flats']);
    expect(rangeOf(spec(SHOCK))).toEqual([75, 110]);
    expect(rangeOf(spec('rc4me-dogbone-8x150'))).toBeNull();
    expect(rangeText([75, 110])).toBe('75 to 110 mm, from eye to eye. Empty: as long as it goes.');
  });

  it('puts the holes of one kind together, and the voltage in one line', () => {
    const pair = { thread: 'M3', pitch_circle_mm: 16, count: 2, depth_mm: 4 };
    expect(holesText([pair, { ...pair, pitch_circle_mm: 19 }])).toBe('4 × M3, up to 4 mm deep');
    expect(electricalLines(spec(MOTOR))).toEqual([
      { label: 'Voltage', value: '7.4–12.6 V' },
      { label: 'Speed per volt', value: '4000 rpm/V' },
    ]);
    expect(electricalLines({ ...SERVO, electrical: { max_voltage_v: 6 } })).toEqual([{ label: 'Highest voltage', value: '6 V' }]);
    expect(zoneLines({ ...SERVO, keep_out: { zones: [{ zone: 'cables', side: 'away', reach_mm: 20 }] } })).toEqual([
      { label: 'For cables', value: '20 mm at the far end' },
    ]);
    const low = { zone: 'cables' as const, side: 'east' as const, reach_mm: 20 };
    expect(zoneLines({ ...SERVO, keep_out: { zones: [{ ...low, from_mm: 0, to_mm: 8.5 }, { ...low, to_mm: 8.5 }] } }).map(({ value }) => value)).toEqual([
      "20 mm at the length's end, from 0 mm, up to 8.5 mm",
      "20 mm at the length's end, up to 8.5 mm",
    ]);
  });

  it('names each source once, with what rests on it, and what rests on none', () => {
    const { cited, typed } = sourcesOf(spec(MOTOR));
    expect(cited.map(({ groups }) => groups)).toEqual(['Body, Shaft, Mounting holes, Weight, Electrical data']);
    expect(typed).toBe('');
    const mine: ComponentSpec = { ...SERVO, schema_version: 1, id: 'mine', flange: { ...SERVO.flange!, measured: true } };
    expect(sourcesOf(mine)).toEqual({ cited: [], typed: 'Body, Shaft, Mounting holes' });
  });

  it('writes sizes in the language of the window', () => {
    setLocale('de');
    try {
      expect(bodyText(spec('mabuchi-rs-540sh'))).toBe('Ø35,8 × 50 mm');
      expect(sizeLines(spec(MOTOR))[1]!.values).toEqual([{ value: '6 × M3, bis 5,5 mm tief', detail: 'auf einem Kreis von 25,4 mm' }]);
    } finally {
      setLocale('en');
    }
  });
});

describe('the list of the library', () => {
  const found = (query: string) => byCategory(all, query).map(({ category, members }) => [category, members.map((c) => c.id).length]);

  it('has the components by category, without the empty ones', () => {
    expect(found('')).toEqual([
      ['motor_brushless', 1],
      ['motor_brushed', 1],
      ['esc', 1],
      ['servo', 1],
      ['receiver', 1],
      ['battery', 2],
      ['wheel', 2],
      ['shock', 2],
      ['ball_joint', 1],
      ['differential', 1],
      ['drive_shaft', 2],
    ]);
  });

  it('finds a component by words of its name and its category', () => {
    expect(found('hobbywing')).toEqual([
      ['motor_brushless', 1],
      ['esc', 1],
    ]);
    expect(found('  QUICRUN motor ')).toEqual([['motor_brushless', 1]]);
    expect(found('batteries')).toEqual([['battery', 2]]);
    expect(found('turbine')).toEqual([]);
  });
});

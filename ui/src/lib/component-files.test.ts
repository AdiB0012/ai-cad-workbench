import { describe, expect, it } from 'vitest';
import {
  citedGroups,
  decidedBy,
  filled,
  goodUrl,
  mayBeEmpty,
  originOf,
  pickedFor,
  readsAt,
  sourceTitle,
  UNDECIDED,
  waitingFor,
  type Decided,
} from './component-files';
import { draftOf, emptyHoles, formOf, type ComponentForm } from './component-form';
import { looseLines, originText, sideText, sourcesOf, valueText } from './component-text';
import VIEWS from './core/mock-component-files.json';
import type { ComponentFilesView, ComponentSpec, FileField, ModelsView } from './core';
import { setLocale } from './i18n/index.svelte';

const views = VIEWS as unknown as Record<'measured' | 'back' | 'read' | 'back_read' | 'read_alone', ComponentFilesView>;
const start = formOf(null);
const field = (fields: readonly FileField[], name: string) => fields.find((f) => f.name === name)!;
const names = (fields: readonly FileField[]) => fields.map((f) => f.name);

/** The form as the library keeps it: what the user did over the files that come and go. */
class Form {
  form: ComponentForm = start;
  decided: Decided = UNDECIDED;
  fields: readonly FileField[] = [];
  step = false;
  files(view: ComponentFilesView | null): this {
    this.fields = view?.fields ?? [];
    this.step = view !== null && view.step_file !== null;
    return this;
  }
  get shown(): ComponentForm {
    return filled(this.form, start, this.decided, this.fields, this.step);
  }
  type(change: (form: ComponentForm) => void): this {
    const next = structuredClone(this.shown);
    change(next);
    this.decided = decidedBy(this.decided, this.shown, next);
    this.form = next;
    return this;
  }
  pick(name: string, i: number): this {
    this.form = this.shown;
    this.decided = pickedFor(this.decided, name, field(this.fields, name).offers[i]!);
    return this;
  }
  get waiting(): string[] {
    return names(waitingFor(this.shown, this.decided, this.fields));
  }
}

describe('a component form with the files of its maker', () => {
  it('is the empty form until there is a file, and again without one', () => {
    const f = new Form();
    expect(JSON.stringify(f.shown)).toBe(JSON.stringify(start));
    f.files(views.read).type(() => {}).files(null);
    expect(JSON.stringify(f.shown)).toBe(JSON.stringify(start));
  });

  it('is filled in, and what the files leave open stays empty', () => {
    const f = new Form().files(views.read);
    const form = f.shown;
    expect([form.maker, form.model, form.category]).toEqual(['Musterwerk', 'MW-2830', 'motor_brushless']);
    expect(form.presence).toMatchObject({ envelope: 'known', shaft: 'known', boss: 'known', mount: 'known', mass: 'known', flange: 'none', bore: 'none' });
    expect(form.holes).toEqual([
      { ...emptyHoles(), file: 's1-0-0', thread: 'M3', layout: 'circle', kind: 'threaded', count: '4', pitch_circle_mm: '16', first_deg: '45', depth_mm: '5' },
    ]);
    // The file has 14 mm and the datasheet 12.5: neither goes in by itself.
    // Nor does the current, which a model read from a picture.
    expect(form.text['shaft.length_mm']).toBeUndefined();
    expect(form.text['electrical.current_a']).toBeUndefined();
    expect(f.waiting).toEqual(['electrical.current_a', 'shaft.length_mm']);
    expect(draftOf(form).bad).toEqual(['shaft.length_mm']);
  });

  it('holds what the user picked, and the draft is the one the files say', () => {
    const f = new Form().files(views.read).pick('shaft.length_mm', 1).pick('electrical.current_a', 0);
    expect(f.waiting).toEqual([]);
    const { draft, groups } = draftOf(f.shown);
    expect(draft).toMatchObject({
      model: 'MW-2830',
      envelope: { shape: 'cylinder', diameter_mm: 28, length_mm: 30 },
      shaft: { diameter_mm: 4, length_mm: 12.5, side: 'mount', flat_mm: 3.5, flat_length_mm: 10 },
      mount: { holes: [{ thread: 'M3', pitch_circle_mm: 16, count: 4, first_deg: 45, depth_mm: 5 }] },
      electrical: { kv: 3200, min_voltage_v: 7.4, max_voltage_v: 12.6, current_a: 32 },
      mass: { g: 78 },
    });
    // No word of the row's place in the files goes to the core.
    expect(JSON.stringify(draft)).not.toContain('"file"');
    expect(citedGroups(groups, f.fields)).toEqual({
      envelope: ['datasheet-p2', 'model-file'],
      boss: ['model-file'],
      shaft: ['datasheet-p2', 'model-file'],
      mount: ['datasheet-p2', 'model-file'],
      mass: ['datasheet-p1'],
      electrical: ['datasheet-p1', 'datasheet-p3'],
    });
  });

  it('never writes over what the user typed, and takes back what nobody touched', () => {
    const f = new Form().type((form) => (form.model = 'My motor')).files(views.measured);
    f.type((form) => (form.text['envelope.length_mm'] = '31'));
    f.files(views.read);
    expect(f.shown.model).toBe('My motor');
    expect(f.shown.maker).toBe('Musterwerk');
    expect(f.shown.text['envelope.length_mm']).toBe('31');
    // A size of the user's own takes the source from its group.
    expect(citedGroups(draftOf(f.shown).groups, f.fields).envelope).toBeUndefined();
    f.files(null);
    expect(f.shown).toMatchObject({ maker: '', model: 'My motor', holes: [] });
    expect(f.shown.text['envelope.diameter_mm'] ?? '').toBe('');
    expect(f.shown.presence.shaft).toBe('none');
  });

  it('forgets a pick once the files no longer give it, and keeps a typed value', () => {
    const f = new Form().files(views.read).pick('shaft.length_mm', 0);
    f.type((form) => (form.text['boss.height_mm'] = '2.5'));
    f.files(views.back_read);
    // The other side has its shaft at the far end, with the same two lengths.
    expect(f.shown.text['shaft.length_mm']).toBe('14');
    f.files(views.read_alone);
    expect(f.shown.text['shaft.length_mm']).toBe('12.5');
    // The datasheet names no boss, but the user did.
    expect(f.shown.presence.boss).toBe('known');
    expect(f.shown.text['boss.height_mm']).toBe('2.5');
    f.type((form) => (form.presence.boss = 'none')).files(views.read);
    expect(f.shown.presence.boss).toBe('none');
  });

  it('keeps what was typed in a row of holes when its file goes, and shows it with the values once they are back', () => {
    const f = new Form().files(views.read_alone);
    expect(f.shown.holes).toMatchObject([{ file: 'd0', thread: 'M3', pitch_circle_mm: '16', depth_mm: '5' }]);
    f.type((form) => (form.holes[0]!.thread = 'M4'));
    // Nothing is left of the datasheet's own, and the user goes on typing.
    f.files(null).type((form) => (form.model = 'My motor'));
    const typed = { ...emptyHoles(), file: 'd0', count: '', thread: 'M4' };
    expect(f.shown.holes).toEqual([typed]);
    expect(f.shown.presence.mount).toBe('known');
    expect(draftOf(f.shown).bad).toContain('mount.0.count');
    f.files(views.read_alone);
    expect(f.shown.holes).toMatchObject([{ file: 'd0', thread: 'M4', pitch_circle_mm: '16' }]);
    // The user's own row until they take it out.
    f.files(null).type((form) => form.holes.splice(0, 1));
    expect(f.shown.holes).toEqual([]);
    expect(f.files(views.read_alone).shown.holes).toEqual([]);
  });

  it('keeps what was decided about the holes of one side with that side', () => {
    const f = new Form().files(views.read);
    f.type((form) => (form.holes[0]!.depth_mm = '4.5')).files(views.back_read);
    expect(f.shown.holes).toMatchObject([{ file: 's1-1-0', depth_mm: '' }]);
    f.type((form) => form.holes.splice(0, 1));
    expect(f.shown.holes).toEqual([]);
    f.files(views.read);
    expect(f.shown.holes).toMatchObject([{ file: 's1-0-0', depth_mm: '4.5', pitch_circle_mm: '16' }]);
    // Without the STEP file it stays beside what the datasheet says.
    f.files(views.read_alone);
    expect(f.shown.holes.map(({ file, depth_mm }) => [file, depth_mm])).toEqual([
      ['d0', '5'],
      ['s1-0-0', '4.5'],
    ]);
  });

  it('takes none of the values the files give', () => {
    const f = new Form().files(views.read);
    f.decided = pickedFor(pickedFor(f.decided, 'electrical.current_a', field(f.fields, 'electrical.current_a').offers[0]!), 'electrical.current_a', null);
    expect(f.waiting).toEqual(['shaft.length_mm']);
    expect(f.shown.text['electrical.current_a'] ?? '').toBe('');
  });

  it('asks which screw a hole is for', () => {
    const two = new Form().files(views.measured);
    expect(two.waiting).toEqual(['mount.s1-0-0.thread']);
    expect(two.shown.holes[0]!.thread).toBe('');
    expect(draftOf(two.shown).bad).toEqual(['model', 'mount.0.thread']);
    expect(two.pick('mount.s1-0-0.thread', 1).shown.holes[0]!.thread).toBe('M2.5');
    // A hole of no known size: the user knows better.
    const none = new Form().files(views.back);
    expect(field(none.fields, 'mount.s1-1-0.thread')).toMatchObject({ state: 'open', offers: [], hole_mm: 3.9 });
    expect(none.waiting).toEqual(['mount.s1-1-0.thread']);
    expect(none.type((form) => (form.holes[0]!.thread = 'M4')).waiting).toEqual([]);
  });

  it('leaves the rows of holes to the user', () => {
    const f = new Form()
      .type((form) => {
        form.presence.mount = 'known';
        form.holes.push(emptyHoles());
      })
      .files(views.read);
    // The empty row gives way to the one of the files.
    expect(f.shown.holes.map((row) => row.file)).toEqual(['s1-0-0']);
    f.type((form) => form.holes.push({ ...emptyHoles(), pitch_circle_mm: '22', depth_mm: '4' }));
    f.type((form) => form.holes.splice(0, 1));
    f.files(null).files(views.read);
    expect(f.shown.holes).toEqual([{ ...emptyHoles(), pitch_circle_mm: '22', depth_mm: '4' }]);
    expect(f.waiting.filter((name) => name.startsWith('mount.'))).toEqual([]);
    expect(originOf(f.shown, 'mount.0.pitch_circle_mm', f.fields)).toBeNull();
  });

  it('asks nothing about a field that does not show', () => {
    const f = new Form().files(views.read).type((form) => {
      form.presence.shaft = 'none';
      form.presence.electrical = 'none';
    });
    expect(f.waiting).toEqual([]);
    expect(draftOf(f.shown).draft?.shaft).toBeNull();
  });

  it('lets only an optional field stay empty', () => {
    const form = new Form().files(views.read).shown;
    const can = ['electrical.current_a', 'shaft.length_mm', 'model', 'maker', 'mount.s1-0-0.first_deg', 'mount.s1-0-0.thread', 'mount.s1-0-0.count'];
    expect(can.map((name) => mayBeEmpty(form, name))).toEqual([true, false, false, true, true, false, false]);
  });
});

describe('the words on the files', () => {
  it('say where a value stands', () => {
    const { fields } = views.read;
    const words = (name: string, i = 0) => originText(field(fields, name).offers[i]!);
    expect(words('boss.height_mm')).toBe('3D model');
    expect(words('envelope.length_mm')).toBe('3D model, page 2');
    expect(words('shaft.length_mm', 1)).toBe('Page 2: “Shaft Ø4 x 12.5 mm”');
    expect(originText(field(views.read_alone.fields, 'shaft.side').offers[0]!)).toBe('In neither file. Most parts like this have it so.');
    setLocale('de');
    expect(words('shaft.length_mm', 1)).toBe('Seite 2: „Shaft Ø4 x 12.5 mm“');
    expect(valueText('shaft.length_mm', 12.5)).toBe('12,5 mm');
    setLocale('en');
    expect([
      valueText('category', 'servo'),
      valueText('shaft.side', 'away'),
      valueText('mount.0.thread', 'M3'),
      valueText('mount.0.count', 4),
      valueText('mount.0.first_deg', 45),
      valueText('electrical.kv', 3200),
    ]).toEqual(['Servos', 'at the far end', 'M3', '4', '45°', '3200 rpm/V']);
    expect(looseLines(views.read.loose)).toEqual([{ label: 'Body, Width', value: '41 mm', place: 'Page 2: “With cables 41 mm wide”' }]);
    expect(views.read.step_file!.sides.map(sideText)).toEqual(['4 holes, with the shaft', '2 holes']);
  });

  it('name the files among the sources in the language of the window', () => {
    const source = { title: "The maker's datasheet, page 2", url: '', checked: '2026-12-27' };
    const spec = {
      ...draftOf(new Form().files(views.read).pick('shaft.length_mm', 0).pick('electrical.current_a', 0).shown).draft!,
      sources: { 'datasheet-p2': source, 'model-file': source, manual: { ...source, title: 'A manual' } },
    } as unknown as ComponentSpec;
    setLocale('de');
    expect(sourcesOf(spec).cited.map((c) => c.title)).toEqual(['Datenblatt des Herstellers, Seite 2', '3D-Modell des Herstellers (STEP)', 'A manual']);
    setLocale('en');
    expect(sourceTitle('datasheet-pages')).toBeNull();
  });

  it('say who gets the pages', () => {
    const models = (provider: ModelsView['provider'], base_url = '', local = false) =>
      ({ provider, openai_compatible: { base_url, local } }) as ModelsView;
    expect(readsAt(models('anthropic'))).toBe('Anthropic');
    expect(readsAt(models('claude_code'))).toBe('Anthropic');
    expect(readsAt(models('openai_compatible', 'http://localhost:11434/v1', true))).toBe('here');
    expect(readsAt(models('openai_compatible', 'https://openrouter.ai/api/v1'))).toBe('openrouter.ai');
  });

  it('take a web address only as the core does', () => {
    expect(['', ' ', 'https://example.com/a', 'http://example.com', 'example.com', 'https://', 'https://a b'].map(goodUrl)).toEqual([
      true,
      true,
      true,
      false,
      false,
      false,
      false,
    ]);
  });
});

// The mocked core's materials (F-502): the seven built-in materials with
// the values of crates/acw-rules/data/materials/, the user's edits and the
// materials the user added, and the rule that decides which values still
// cite a source. It mirrors crates/acw-rules/src/edit.rs and
// crates/acw-app/src/materials.rs, so the UI can be tried and tested
// without the app.
import type { Failure, GroupSources, MaterialsView, MaterialValues, MaterialView, Source } from './types';

/** A material as the core keeps it: its values, the keys each group cites, and the sources. */
interface Material {
  id: string;
  name: string;
  based_on: string;
  density: { g_per_cm3: number; cite: string[] };
  strength: { tensile_xy_mpa: number; tensile_z_mpa: number; condition: string; cite: string[] };
  heat_limit: { hdt_c: number; load_mpa: number; condition: string; cite: string[] } | null;
  shrinkage: { min_pct: number; max_pct: number; cite: string[] } | null;
  min_wall: { perimeters: number; cite: string[] };
  /** For a material the user added: the built-in material whose fit tables it builds with. */
  fit_material?: string;
  sources: Record<string, Source>;
}

/** The built-in materials, in the order of F-502. */
const BUILT_IN: Material[] = [
  {
    id: 'pla',
    name: 'PLA',
    based_on: 'Bambu PLA Basic',
    density: { g_per_cm3: 1.24, cite: ['tds'] },
    strength: {
      tensile_xy_mpa: 35,
      tensile_z_mpa: 31,
      condition: 'Test bars annealed and dried at 55 °C for 8 h',
      cite: ['tds'],
    },
    heat_limit: { hdt_c: 57, load_mpa: 0.45, condition: 'Test bars annealed and dried at 55 °C for 8 h', cite: ['tds'] },
    shrinkage: null,
    min_wall: { perimeters: 2, cite: ['prusa-modeling'] },
    sources: {
      tds: {
        title: 'Bambu PLA Basic Technical Data Sheet V3.0 (Bambu Lab Wiki)',
        url: 'https://wiki.bambulab.com/filament-acc/abs-asa-pc/bambu_pla_basic_technical_data_sheet.pdf',
        checked: '2026-12-21',
      },
      'prusa-modeling': {
        title: 'Modeling with 3D printing in mind, section Thin walls and minimum feature size (Prusa Knowledge Base)',
        url: 'https://help.prusa3d.com/article/modeling-with-3d-printing-in-mind_164135',
        checked: '2026-12-21',
      },
    },
  },
  {
    id: 'petg',
    name: 'PETG',
    based_on: 'Bambu PETG Basic',
    density: { g_per_cm3: 1.25, cite: ['tds'] },
    strength: {
      tensile_xy_mpa: 51,
      tensile_z_mpa: 35,
      condition: 'Test bars as printed; the datasheet names no annealing',
      cite: ['tds'],
    },
    heat_limit: { hdt_c: 71, load_mpa: 0.45, condition: 'Test bars as printed; the datasheet names no annealing', cite: ['tds'] },
    shrinkage: null,
    min_wall: { perimeters: 2, cite: ['prusa-modeling'] },
    sources: {
      tds: {
        title: 'Bambu PETG Basic Technical Data Sheet V3.0 (Bambu Lab Store, PETG Basic)',
        url: 'https://store.bblcdn.com/s7/default/696ec1d873084d049c735f3defc4610c/Bambu_PETG_Basic_Technical_Data_Sheet.pdf',
        checked: '2026-12-21',
      },
      'prusa-modeling': {
        title: 'Modeling with 3D printing in mind, section Thin walls and minimum feature size (Prusa Knowledge Base)',
        url: 'https://help.prusa3d.com/article/modeling-with-3d-printing-in-mind_164135',
        checked: '2026-12-21',
      },
    },
  },
  {
    id: 'asa',
    name: 'ASA',
    based_on: 'Bambu ASA',
    density: { g_per_cm3: 1.05, cite: ['tds'] },
    strength: {
      tensile_xy_mpa: 37,
      tensile_z_mpa: 31,
      condition: 'Test bars annealed and dried at 80 °C for 12 h',
      cite: ['tds'],
    },
    heat_limit: { hdt_c: 100, load_mpa: 0.45, condition: 'Test bars annealed and dried at 80 °C for 12 h', cite: ['tds'] },
    shrinkage: null,
    min_wall: { perimeters: 2, cite: ['prusa-modeling'] },
    sources: {
      tds: {
        title: 'Bambu ASA Technical Data Sheet V3.0 (Bambu Lab Wiki, ABS / ASA / PC Usage Guide)',
        url: 'https://wiki.bambulab.com/filament-acc/abs-asa-pc/6eaf4c432d1d4014a1975e55a55ed00b.pdf',
        checked: '2026-12-21',
      },
      'prusa-modeling': {
        title: 'Modeling with 3D printing in mind, section Thin walls and minimum feature size (Prusa Knowledge Base)',
        url: 'https://help.prusa3d.com/article/modeling-with-3d-printing-in-mind_164135',
        checked: '2026-12-21',
      },
    },
  },
  {
    id: 'abs',
    name: 'ABS',
    based_on: 'Bambu ABS',
    density: { g_per_cm3: 1.05, cite: ['tds'] },
    strength: {
      tensile_xy_mpa: 33,
      tensile_z_mpa: 28,
      condition: 'Test bars annealed and dried at 80 °C for 12 h',
      cite: ['tds'],
    },
    heat_limit: { hdt_c: 87, load_mpa: 0.45, condition: 'Test bars annealed and dried at 80 °C for 12 h', cite: ['tds'] },
    shrinkage: { min_pct: 1, max_pct: 2, cite: ['prusa-abs'] },
    min_wall: { perimeters: 2, cite: ['prusa-modeling'] },
    sources: {
      tds: {
        title: 'Bambu ABS Technical Data Sheet V3.0 (Bambu Lab Wiki, ABS / ASA / PC Usage Guide)',
        url: 'https://wiki.bambulab.com/filament-acc/abs-asa-pc/bambu_abs_technical_data_sheet_v3.pdf',
        checked: '2026-12-21',
      },
      'prusa-modeling': {
        title: 'Modeling with 3D printing in mind, section Thin walls and minimum feature size (Prusa Knowledge Base)',
        url: 'https://help.prusa3d.com/article/modeling-with-3d-printing-in-mind_164135',
        checked: '2026-12-21',
      },
      'prusa-abs': {
        title: 'ABS, section Shrinkage (Prusa Knowledge Base)',
        url: 'https://help.prusa3d.com/article/abs_2058',
        checked: '2026-12-21',
      },
    },
  },
  {
    id: 'pa',
    name: 'PA',
    based_on: 'Polymaker PolyMide CoPA',
    density: { g_per_cm3: 1.12, cite: ['tds'] },
    strength: {
      tensile_xy_mpa: 78,
      tensile_z_mpa: 45.8,
      condition: 'Dry test bars, annealed at 80 °C for 6 h and dried for 48 h',
      cite: ['tds'],
    },
    heat_limit: { hdt_c: 111, load_mpa: 0.45, condition: 'Dry test bars, annealed at 80 °C for 6 h and dried for 48 h', cite: ['tds'] },
    shrinkage: null,
    min_wall: { perimeters: 2, cite: ['prusa-modeling'] },
    sources: {
      tds: {
        title: 'PolyMide CoPA Technical Data Sheet (Polymaker Wiki)',
        url: 'https://wiki.polymaker.com/polymaker-products/more-about-our-products/documents/technical-data-sheets/nylon/polymide-tm-copa',
        checked: '2026-12-21',
      },
      'prusa-modeling': {
        title: 'Modeling with 3D printing in mind, section Thin walls and minimum feature size (Prusa Knowledge Base)',
        url: 'https://help.prusa3d.com/article/modeling-with-3d-printing-in-mind_164135',
        checked: '2026-12-21',
      },
    },
  },
  {
    id: 'pa-cf',
    name: 'PA-CF',
    based_on: 'Bambu PAHT-CF',
    density: { g_per_cm3: 1.06, cite: ['tds'] },
    strength: {
      tensile_xy_mpa: 92,
      tensile_z_mpa: 47,
      condition: 'Test bars annealed and dried at 80 °C for 12 h',
      cite: ['tds'],
    },
    heat_limit: { hdt_c: 194, load_mpa: 0.45, condition: 'Test bars annealed and dried at 80 °C for 12 h', cite: ['tds'] },
    shrinkage: null,
    min_wall: { perimeters: 2, cite: ['prusa-modeling'] },
    sources: {
      tds: {
        title: 'Bambu PAHT-CF Technical Data Sheet V3.0 (Bambu Lab Wiki, ASA CF / PAHT CF Usage Guide)',
        url: 'https://wiki.bambulab.com/filament-acc/asacf-pahtcf/65f1b18a6d6142d794a1a6a00f1496ef.pdf',
        checked: '2026-12-21',
      },
      'prusa-modeling': {
        title: 'Modeling with 3D printing in mind, section Thin walls and minimum feature size (Prusa Knowledge Base)',
        url: 'https://help.prusa3d.com/article/modeling-with-3d-printing-in-mind_164135',
        checked: '2026-12-21',
      },
    },
  },
  {
    id: 'tpu',
    name: 'TPU',
    based_on: 'Bambu TPU 95A HF',
    density: { g_per_cm3: 1.22, cite: ['tds'] },
    strength: {
      tensile_xy_mpa: 27.3,
      tensile_z_mpa: 22.3,
      condition: 'Test bars annealed and dried at 70 °C for 12 h',
      cite: ['tds'],
    },
    heat_limit: null,
    shrinkage: null,
    min_wall: { perimeters: 2, cite: ['prusa-modeling'] },
    sources: {
      tds: {
        title: 'Bambu TPU 95A HF Technical Data Sheet V1.0 (Bambu Lab Store, TPU 95A HF)',
        url: 'https://store.bblcdn.com/58df32731eab4c90a7dac9b12e13ba88.pdf',
        checked: '2026-12-21',
      },
      'prusa-modeling': {
        title: 'Modeling with 3D printing in mind, section Thin walls and minimum feature size (Prusa Knowledge Base)',
        url: 'https://help.prusa3d.com/article/modeling-with-3d-printing-in-mind_164135',
        checked: '2026-12-21',
      },
    },
  },
];

/** The loads of ISO 75 a heat limit is measured under, in MPa. */
const HDT_LOADS_MPA = [1.8, 0.45];

/** How the id of every material the user adds starts. */
export const USER_ID_PREFIX = 'user-';

/** Why the values break a rule, as the rules engine words it, or `null`. */
function invalid(m: Material): string | null {
  const positive = (field: string, value: number) =>
    Number.isFinite(value) && value > 0 ? null : `${field} must be a number above zero, not ${value}`;
  if (m.name.trim() === '' || m.based_on.trim() === '') return 'name and based_on must not be empty';
  // Only a material the user added names the built-in material whose fit tables it uses.
  const added = m.id.startsWith(USER_ID_PREFIX);
  if (added && m.fit_material === undefined) {
    return 'fit_material must name the built-in material whose fit tables a material the user added builds with';
  }
  if (added && !BUILT_IN.some((b) => b.id === m.fit_material)) {
    return `fit_material "${m.fit_material}" is not a built-in material`;
  }
  if (!added && m.fit_material !== undefined) {
    return 'only a material the user added has a fit_material; a built-in material builds with its own fit tables';
  }
  const bad =
    positive('density.g_per_cm3', m.density.g_per_cm3) ??
    positive('strength.tensile_xy_mpa', m.strength.tensile_xy_mpa) ??
    positive('strength.tensile_z_mpa', m.strength.tensile_z_mpa) ??
    (m.heat_limit ? positive('heat_limit.hdt_c', m.heat_limit.hdt_c) : null);
  if (bad) return bad;
  if (m.strength.condition.trim() === '') return 'strength.condition must not be empty';
  if (m.heat_limit && !HDT_LOADS_MPA.includes(m.heat_limit.load_mpa)) {
    return `heat_limit.load_mpa ${m.heat_limit.load_mpa} must be a load of ISO 75: 1.8 or 0.45`;
  }
  if (m.heat_limit && m.heat_limit.condition.trim() === '') return 'heat_limit.condition must not be empty';
  if (m.shrinkage) {
    for (const [field, value] of [
      ['shrinkage.min_pct', m.shrinkage.min_pct],
      ['shrinkage.max_pct', m.shrinkage.max_pct],
    ] as const) {
      if (!Number.isFinite(value) || value < 0 || value >= 100) return `${field} ${value} must be from 0 up to below 100`;
    }
    if (m.shrinkage.min_pct > m.shrinkage.max_pct) {
      return `shrinkage.min_pct ${m.shrinkage.min_pct} is larger than shrinkage.max_pct ${m.shrinkage.max_pct}`;
    }
  }
  if (!Number.isInteger(m.min_wall.perimeters) || m.min_wall.perimeters < 1 || m.min_wall.perimeters > 20) {
    return `min_wall.perimeters ${m.min_wall.perimeters} must be from 1 to 20`;
  }
  return null;
}

function valuesOf(m: Material): MaterialValues {
  return {
    name: m.name,
    based_on: m.based_on,
    density_g_per_cm3: m.density.g_per_cm3,
    tensile_xy_mpa: m.strength.tensile_xy_mpa,
    tensile_z_mpa: m.strength.tensile_z_mpa,
    strength_condition: m.strength.condition,
    heat_limit: m.heat_limit
      ? { hdt_c: m.heat_limit.hdt_c, load_mpa: m.heat_limit.load_mpa, condition: m.heat_limit.condition }
      : null,
    shrinkage: m.shrinkage ? { min_pct: m.shrinkage.min_pct, max_pct: m.shrinkage.max_pct } : null,
    min_wall_perimeters: m.min_wall.perimeters,
  };
}

function sourcesOf(m: Material): GroupSources {
  const of = (cite: string[] | undefined) => (cite ?? []).flatMap((key) => (m.sources[key] ? [m.sources[key]] : []));
  return {
    density: of(m.density.cite),
    strength: of(m.strength.cite),
    heat_limit: of(m.heat_limit?.cite),
    shrinkage: of(m.shrinkage?.cite),
    min_wall: of(m.min_wall.cite),
  };
}

/**
 * `current` with the user's values. A group keeps its sources only while
 * its values and the filament are those of a material that cites them:
 * `current`, or the built-in material the edit changes.
 */
function edited(current: Material, builtin: Material | undefined, values: MaterialValues): Material {
  const basedOn = values.based_on.trim();
  const from = [current, ...(builtin ? [builtin] : [])].filter((m) => m.based_on === basedOn);
  const cite = (same: (m: Material) => string[] | null) =>
    from.map(same).find((c): c is string[] => c !== null && c.length > 0) ?? [];
  const condition = values.strength_condition.trim();
  const heat = values.heat_limit ? { ...values.heat_limit, condition: values.heat_limit.condition.trim() } : null;
  const shrink = values.shrinkage;
  const material: Material = {
    id: current.id,
    name: values.name.trim(),
    based_on: basedOn,
    density: {
      g_per_cm3: values.density_g_per_cm3,
      cite: cite((m) => (m.density.g_per_cm3 === values.density_g_per_cm3 ? m.density.cite : null)),
    },
    strength: {
      tensile_xy_mpa: values.tensile_xy_mpa,
      tensile_z_mpa: values.tensile_z_mpa,
      condition,
      cite: cite((m) =>
        m.strength.tensile_xy_mpa === values.tensile_xy_mpa &&
        m.strength.tensile_z_mpa === values.tensile_z_mpa &&
        m.strength.condition === condition
          ? m.strength.cite
          : null,
      ),
    },
    heat_limit: heat && {
      ...heat,
      cite: cite((m) =>
        m.heat_limit &&
        m.heat_limit.hdt_c === heat.hdt_c &&
        m.heat_limit.load_mpa === heat.load_mpa &&
        m.heat_limit.condition === heat.condition
          ? m.heat_limit.cite
          : null,
      ),
    },
    shrinkage: shrink && {
      ...shrink,
      cite: cite((m) =>
        m.shrinkage && m.shrinkage.min_pct === shrink.min_pct && m.shrinkage.max_pct === shrink.max_pct
          ? m.shrinkage.cite
          : null,
      ),
    },
    min_wall: {
      perimeters: values.min_wall_perimeters,
      cite: cite((m) => (m.min_wall.perimeters === values.min_wall_perimeters ? m.min_wall.cite : null)),
    },
    ...(current.fit_material === undefined ? {} : { fit_material: current.fit_material }),
    sources: {},
  };
  const keys = [
    ...material.density.cite,
    ...material.strength.cite,
    ...(material.heat_limit?.cite ?? []),
    ...(material.shrinkage?.cite ?? []),
    ...material.min_wall.cite,
  ];
  for (const key of keys) {
    const source = from.map((m) => m.sources[key]).find((s) => s !== undefined);
    if (source) material.sources[key] = source;
  }
  return material;
}

/** Whether two values are equal, whatever the order of their keys, as the core compares materials. */
export function same(a: unknown, b: unknown): boolean {
  if (typeof a !== 'object' || typeof b !== 'object' || a === null || b === null) return a === b;
  if (Array.isArray(a) !== Array.isArray(b)) return false;
  const keys = Object.keys(a);
  const other = b as Record<string, unknown>;
  return (
    keys.length === Object.keys(b).length &&
    keys.every((key) => key in other && same((a as Record<string, unknown>)[key], other[key]))
  );
}

/** A new id for a material the user adds, made from its name, as the rules engine makes it. */
export function newId(name: string, taken: (id: string) => boolean, otherwise = 'material'): string {
  const spelled = name
    .toLowerCase()
    .replace(/ä/g, 'ae')
    .replace(/ö/g, 'oe')
    .replace(/ü/g, 'ue')
    .replace(/ß/g, 'ss')
    .replace(/[^a-z0-9]+/g, '-')
    .replace(/^-+/, '')
    .slice(0, 40)
    .replace(/-+$/, '');
  const base = `${USER_ID_PREFIX}${spelled === '' ? otherwise : spelled}`;
  if (!taken(base)) return base;
  for (let n = 2; ; n += 1) {
    if (!taken(`${base}-${n}`)) return `${base}-${n}`;
  }
}

/** The mocked library database and the materials it keeps. */
export class MockMaterials {
  /** The rows of the library: the user's edits and added materials, by id. */
  private readonly rows = new Map<string, Material>();
  /** Why the library is not open; `null` while it is. */
  private closed: Failure | null = null;

  /** Closes the library with `failure`, as when the file does not open, or opens it again with `null`. */
  close(failure: Failure | null): void {
    this.closed = failure;
  }

  /** The list: the built-in materials with the user's edits, then the added ones by name. */
  private entries(): { id: string; origin: MaterialView['origin']; material: Material }[] {
    // Without the library, its rows are not known.
    const rows = this.closed ? new Map<string, Material>() : this.rows;
    const builtIn = BUILT_IN.map((m) => {
      const edit = rows.get(m.id);
      return { id: m.id, origin: edit ? ('edited' as const) : ('built_in' as const), material: edit ?? m };
    });
    const added = [...rows.values()]
      .filter((m) => !BUILT_IN.some((b) => b.id === m.id))
      .sort((a, b) => a.name.toLowerCase().localeCompare(b.name.toLowerCase()) || a.id.localeCompare(b.id))
      .map((m) => ({ id: m.id, origin: 'added' as const, material: m }));
    return [...builtIn, ...added];
  }

  view(): MaterialsView {
    return {
      materials: this.entries().map(({ id, origin, material }) => ({
        id,
        origin,
        values: valuesOf(material),
        sources: sourcesOf(material),
        fit_material: material.fit_material ?? null,
        error: null,
      })),
      editable: this.closed === null,
      error: this.closed,
    };
  }

  /** Saves the user's values for `id`; answers why not, or `null`. */
  save(id: string, values: MaterialValues): Failure | null {
    const entry = this.entries().find((e) => e.id === id);
    if (!entry) return { code: 'material_unknown', detail: `no material has the id "${id}"` };
    const builtin = BUILT_IN.find((m) => m.id === id);
    const material = edited(entry.material, builtin, values);
    const bad = invalid(material);
    if (bad) return { code: 'material_invalid', detail: `material ${id}: ${bad}` };
    const closed = this.unavailable();
    if (closed) return closed;
    if (builtin && same(builtin, material)) {
      this.rows.delete(id);
    } else {
      this.rows.set(id, material);
    }
    return null;
  }

  /** Adds a copy of `from` named `name`; answers its id, or why not. */
  add(from: string, name: string): string | Failure {
    const source = this.entries().find((e) => e.id === from);
    if (!source) return { code: 'material_unknown', detail: `no material has the id "${from}"` };
    const ids = new Set(this.entries().map((e) => e.id));
    const id = newId(name, (candidate) => ids.has(candidate));
    // It builds with the fit tables of the built-in material it comes from.
    const material = {
      ...structuredClone(source.material),
      id,
      name: name.trim(),
      fit_material: source.material.fit_material ?? source.material.id,
    };
    const bad = invalid(material);
    if (bad) return { code: 'material_invalid', detail: `material ${id}: ${bad}` };
    const closed = this.unavailable();
    if (closed) return closed;
    this.rows.set(id, material);
    return id;
  }

  /** Removes the user's edit or added material `id`; answers why not, or `null`. */
  remove(id: string): Failure | null {
    const entry = this.entries().find((e) => e.id === id);
    if (!entry) return { code: 'material_unknown', detail: `no material has the id "${id}"` };
    if (entry.origin === 'built_in') {
      return { code: 'material_builtin', detail: `${id} is a built-in material without an edit` };
    }
    const closed = this.unavailable();
    if (closed) return closed;
    this.rows.delete(id);
    return null;
  }

  private unavailable(): Failure | null {
    return this.closed
      ? {
          code: 'library_unavailable',
          detail: `the library database cannot keep materials: ${this.closed.detail}`,
        }
      : null;
  }
}

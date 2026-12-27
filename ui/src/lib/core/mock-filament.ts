// The mocked core's answer to which filament suits a part (F-502). The
// rules and their values come from mock-filament.json, which the core's test
// in crates/acw-app/tests/filament.rs writes. The ranking mirrors
// crates/acw-rules/src/filament.rs, and the file holds the core's own
// answers, to which ../filament.test.ts holds this one.
import data from './mock-filament.json';
import type {
  FilamentCare,
  FilamentNeed,
  FilamentObstacle,
  MadeFor,
  MaterialsView,
  MaterialView,
  NeedReason,
  NozzleMaterial,
  PrintersView,
  SuggestedMaterials,
  SuitedMaterial,
  UnprintableMaterial,
} from './types';

/** What `suggest_material` takes. */
export interface FilamentQuestion {
  needs?: FilamentNeed[];
  temperature_c?: number;
  part?: string;
  printer?: string;
  nozzle_mm?: number;
  nozzle_material?: NozzleMaterial;
}

/** What decides which filaments print; `undefined` where it is not known. */
interface MockMachine {
  nozzle_mm: number | undefined;
  nozzle_material: NozzleMaterial | undefined;
  closed: boolean | undefined;
}

/** The printer and the nozzle the question names, or those of the target `made`. */
export function mockMachine(question: FilamentQuestion, made: MadeFor | null, library: PrintersView): MockMachine {
  const target = made?.target;
  const printer = library.printers.find((p) => p.id === (question.printer ?? target?.printer.id));
  return {
    nozzle_mm: question.nozzle_mm ?? target?.nozzle_mm,
    nozzle_material: question.nozzle_material ?? target?.nozzle_material,
    closed: printer?.profile?.enclosure?.enclosed,
  };
}

interface Filament {
  stiffness: { mpa: number; wet_mpa?: number };
  impact?: { kj_per_m2: number };
  wet_strength?: { tensile_z_mpa: number };
  rubbing?: { grade: Grade };
  sun?: { grade: Grade };
  printing: { closed_chamber: boolean; dry: boolean; nozzle: 'any' | 'hard_advised' | 'hard_needed'; min_nozzle_mm?: number };
}
type Grade = NeedReason['grade'];

const LIMITS = data.limits;
const FILAMENT = data.filament as Record<string, Filament>;
const ORDER: FilamentNeed[] = ['heat', 'knocks', 'load', 'stiff', 'flexible', 'rubbing', 'sun', 'lightweight'];
const POINTS: Record<Grade, number> = { good: 2, fair: 1, poor: 0, unknown: 0 };

const atLeast = (value: number, good: number, fair: number): Grade => (value >= good ? 'good' : value >= fair ? 'fair' : 'poor');

/** A dry value, one grade lower where the wet one does worse. */
function wetted(dry: number, wet: number | undefined, limits: { good_mpa: number; fair_mpa: number }): Pick<NeedReason, 'grade' | 'wet_mpa'> {
  const [grade, worse] = [dry, wet ?? dry].map((v) => atLeast(v, limits.good_mpa, limits.fair_mpa)) as [Grade, Grade];
  if (POINTS[worse] >= POINTS[grade]) return { grade };
  return { grade: grade === 'good' ? 'fair' : 'poor', wet_mpa: wet as number };
}

function reasonFor(need: FilamentNeed, { values }: MaterialView, filament: Filament, heat: number | undefined): NeedReason {
  if (!values) return { need, grade: 'unknown' };
  const { mpa, wet_mpa } = filament.stiffness;
  switch (need) {
    case 'heat': {
      const softens = values.heat_limit?.hdt_c;
      if (softens === undefined) return { need, grade: 'unknown' };
      const [good, fair] = heat === undefined ? [LIMITS.heat.good_c, LIMITS.heat.fair_c] : [heat + LIMITS.heat.margin_c, heat];
      return { need, grade: atLeast(softens, good, fair), softens_at_c: softens };
    }
    case 'knocks': {
      const takes = filament.impact?.kj_per_m2;
      if (takes === undefined) return { need, grade: 'unknown' };
      return { need, grade: atLeast(takes, LIMITS.knocks.good_kj_per_m2, LIMITS.knocks.fair_kj_per_m2), impact_kj_per_m2: takes };
    }
    case 'load':
      return { need, ...wetted(values.tensile_z_mpa, filament.wet_strength?.tensile_z_mpa, LIMITS.load), strength_mpa: values.tensile_z_mpa };
    case 'stiff':
      return { need, ...wetted(mpa, wet_mpa, LIMITS.stiff), stiffness_mpa: mpa };
    case 'flexible':
      return { need, grade: atLeast(-mpa, -LIMITS.flexible.good_mpa, -LIMITS.flexible.fair_mpa), stiffness_mpa: mpa };
    case 'rubbing':
      return { need, grade: filament.rubbing?.grade ?? 'unknown' };
    case 'sun':
      return { need, grade: filament.sun?.grade ?? 'unknown' };
    case 'lightweight': {
      const density = values.density_g_per_cm3;
      return { need, grade: atLeast(-density, -LIMITS.light.good_g_per_cm3, -LIMITS.light.fair_g_per_cm3), density_g_per_cm3: density };
    }
  }
}

/** The value of a reason, larger where it is better; none is behind every other. */
function merit(r: NeedReason): number {
  const less = r.need === 'flexible' ? r.stiffness_mpa : r.density_g_per_cm3;
  if (less !== undefined) return -less;
  return r.softens_at_c ?? r.impact_kj_per_m2 ?? r.strength_mpa ?? r.stiffness_mpa ?? -Infinity;
}

/** Below zero where `a` comes first. */
function compare(a: SuitedMaterial, b: SuitedMaterial): number {
  const care = (a.care?.length ?? 0) - (b.care?.length ?? 0);
  const values = a.reasons.reduce((so, r, i) => {
    const [mine, other] = [merit(r), merit(b.reasons[i] as NeedReason)];
    return so || (mine === other ? 0 : other - mine);
  }, 0);
  return poor(a) - poor(b) || unknown(a) - unknown(b) || points(b) - points(a) || (poor(a) === 0 ? care || values : values || care);
}

const poor = (m: SuitedMaterial) => m.reasons.filter((r) => r.grade === 'poor').length + Number(!!m.flexes);
const unknown = (m: SuitedMaterial) => m.reasons.filter((r) => r.grade === 'unknown').length;
const points = (m: SuitedMaterial) => m.reasons.reduce((sum, r) => sum + POINTS[r.grade], 0);

/** `suggest_material`, for a question the core takes. */
export function mockSuggestMaterial(question: FilamentQuestion, library: MaterialsView, machine: MockMachine): SuggestedMaterials {
  const asked = new Set(question.needs ?? []);
  if (question.temperature_c !== undefined) asked.add('heat');
  const needs = ORDER.filter((need) => asked.has(need));
  const { nozzle_material: nozzle } = machine;
  const soft = nozzle === 'stainless_steel' || nozzle === 'brass';
  const hard = nozzle === 'hardened_steel' || nozzle === 'tungsten_carbide';
  const materials: SuitedMaterial[] = [];
  const left_out: UnprintableMaterial[] = [];
  for (const material of library.materials) {
    const filament = FILAMENT[material.fit_material ?? material.id];
    if (!material.values || !filament) continue;
    const { name } = material.values;
    const { closed_chamber, dry, nozzle: wish, min_nozzle_mm: least = 0 } = filament.printing;
    const narrow = (machine.nozzle_mm ?? Infinity) < least;
    const why: FilamentObstacle[] = [
      ...(wish === 'hard_needed' && soft ? (['hard_nozzle'] as const) : []),
      ...(narrow ? (['wider_nozzle'] as const) : []),
      ...(closed_chamber && machine.closed === false ? (['closed_chamber'] as const) : []),
    ];
    if (why.length > 0) {
      left_out.push({ material: material.id, name, why, ...(narrow ? { least_nozzle_mm: least } : {}) });
      continue;
    }
    const care: FilamentCare[] = [
      ...(closed_chamber ? (['closed_chamber'] as const) : []),
      ...(dry ? (['dry'] as const) : []),
      ...(wish !== 'any' && !hard ? (['hard_nozzle'] as const) : []),
    ];
    const flexes = !asked.has('flexible') && !asked.has('stiff') && filament.stiffness.mpa <= LIMITS.flexible.good_mpa;
    materials.push({
      material: material.id,
      name,
      recommended: false,
      reasons: needs.map((need) => reasonFor(need, material, filament, question.temperature_c)),
      ...(flexes ? { flexes } : {}),
      ...(care.length > 0 ? { care } : {}),
    });
  }
  materials.sort(compare);
  const [first] = materials;
  if (first) first.recommended = poor(first) === 0 && unknown(first) === 0;
  return { materials, left_out };
}

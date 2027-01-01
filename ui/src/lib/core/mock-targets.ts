// The mocked core's manufacturing targets (F-800): the choices the core
// offers and what `set_target` makes of a model. The choices come from
// mock-targets.json, which the core's test in crates/acw-app/tests/targets.rs
// writes. The tool mirrors crates/acw-tools/src/target.rs as far as the
// window shows it: pinned values and `refresh` are the core's alone.
import choices from './mock-targets.json';
import { MockPrinters } from './mock-printers';
import type {
  MadeFor,
  MaterialsView,
  PartView,
  PrinterChoice,
  PrintersView,
  TargetChange,
  TargetChoices,
  TargetView,
} from './types';

const BUILT_IN = choices as TargetChoices;

/** The library's printers as the picker offers them: the imported ones too (F-500). */
function printerChoices(library: PrintersView): PrinterChoice[] {
  return library.printers.flatMap(({ id, profile }) => {
    const known = BUILT_IN.printers.find((p) => p.id === id);
    if (known) return [known];
    if (!profile) return [];
    const nozzles = profile.nozzles.map(({ diameter_mm, material, included }) => ({ diameter_mm, material, included }));
    const plates = profile.plates.map((p) => ({ id: p.id, name: p.name, included: p.included }));
    return [{ id, name: profile.name, nozzles, plates }];
  });
}

/**
 * The choices as the core offers them: the library's printers and
 * materials, and the materials that only the targets of `model` still hold.
 */
export function mockTargets(library: PrintersView, materials: MaterialsView, model: Targeted): TargetChoices {
  const offered = materials.materials.flatMap(({ id, values }) => (values ? [{ id, name: values.name }] : []));
  for (const made of [model.made_for, ...model.parts.map((p) => p.made_for)]) {
    const pinned = made?.target?.material;
    if (pinned && !offered.some((m) => m.id === pinned.id)) offered.push(pinned);
  }
  return { printers: printerChoices(library), materials: offered };
}

function made(target: TargetView, own: boolean): MadeFor {
  const nozzle = `${String(target.nozzle_mm).replace('.', '_')}_${target.nozzle_material}`;
  const name = `${target.printer.id}_${nozzle}_${target.plate.id}_${target.material.id}`.replaceAll('-', '_');
  return { name, own, target, error: null, kept: null };
}

/** The target a new project starts with, as the core sets it: for the default printer of `library` (F-500). */
export function mockDefaultTarget(
  material: { id: string; name: string } = { id: 'pla', name: 'PLA' },
  library: PrintersView = new MockPrinters().view(),
): MadeFor {
  const printer = printerChoices(library).find((p) => p.id === library.default) as PrinterChoice;
  const nozzle = printer.nozzles.find((n) => n.included);
  const plate = printer.plates.find((p) => p.included);
  if (!nozzle || !plate) throw new Error('the printer ships with a nozzle and a plate');
  return made(
    {
      printer: { id: printer.id, name: printer.name },
      nozzle_mm: nozzle.diameter_mm,
      nozzle_material: nozzle.material,
      plate: { id: plate.id, name: plate.name },
      material,
      calibrated: false,
    },
    false,
  );
}

/** What `set_target` changes: each part's target, and the project's default. */
export interface Targeted {
  parts: PartView[];
  made_for: MadeFor | null;
}

/**
 * Runs `set_target` on `model`; a refusal names the field and says why.
 * A target the project has already keeps what it pins; `pinNew` says what
 * another one pins, the user's calibration included (F-501).
 */
export function mockSetTarget(
  args: Record<string, unknown>,
  model: Targeted,
  offered: TargetChoices,
  pinNew: (made: MadeFor) => MadeFor,
): { model: Targeted; made: MadeFor } | { field: string; why: string } {
  const part = typeof args.part === 'string' ? args.part : null;
  const current = part === null ? model.made_for : (model.parts.find((p) => p.id === part)?.made_for ?? null);
  if (part !== null && !model.parts.some((p) => p.id === part)) {
    return { field: 'part', why: `there is no part "${part}"` };
  }
  if (args.follow_default === true) {
    if (part === null || !current?.own) return { field: 'follow_default', why: 'the part has no target of its own' };
    if (!model.made_for) return { field: 'follow_default', why: 'the project has no default target to follow' };
    return put(model, part, { ...model.made_for, own: false });
  }
  const was = current?.target;
  const printer = offered.printers.find((p) => p.id === (args.printer ?? was?.printer.id));
  if (!printer) return { field: 'printer', why: `there is no printer "${String(args.printer)}"` };
  const diameter = args.nozzle_mm ?? was?.nozzle_mm ?? printer.nozzles.find((n) => n.included)?.diameter_mm;
  const metal = args.nozzle_material ?? was?.nozzle_material;
  const nozzles = printer.nozzles.filter((n) => n.diameter_mm === diameter);
  const nozzle = nozzles.find((n) => n.material === metal) ?? (args.nozzle_material ? undefined : nozzles[0]);
  if (!nozzle) return { field: 'nozzle_mm', why: `${printer.name} takes no ${String(diameter)} mm nozzle` };
  const plateId = args.plate ?? was?.plate.id ?? printer.plates.find((p) => p.included)?.id;
  const plate = printer.plates.find((p) => p.id === plateId);
  if (!plate) return { field: 'plate', why: `${printer.name} takes no plate "${String(plateId)}"` };
  const material = offered.materials.find((m) => m.id === (args.material ?? was?.material.id));
  if (!material) return { field: 'material', why: `there is no material "${String(args.material)}"` };
  const target: TargetView = {
    printer: { id: printer.id, name: printer.name },
    nozzle_mm: nozzle.diameter_mm,
    nozzle_material: nozzle.material,
    plate: { id: plate.id, name: plate.name },
    material,
    calibrated: false,
  };
  const next = made(target, part !== null);
  const held = [model.made_for, ...model.parts.map((p) => p.made_for)].find((m) => m?.target && m.name === next.name);
  return put(model, part, held ? { ...held, own: next.own } : pinNew(next));
}

/**
 * What a call of `set_target` says of a part that is bought (F-404): the
 * parts with that said, whether the call says no more, or why the core
 * refuses it. `null` for a call that has nothing to do with it.
 */
export function mockSaysBought(args: Record<string, unknown>, parts: PartView[]): { parts: PartView[]; alone: boolean } | { field: string; why: string } | null {
  const part = parts.find((p) => p.id === args.part);
  const names = ['printer', 'nozzle_mm', 'nozzle_material', 'plate', 'material', 'follow_default', 'refresh'].some((field) => field in args);
  if (typeof args.bought !== 'boolean') {
    return part?.not_printed && names ? { field: 'part', why: `${part.id} is bought, so nobody prints it; set_target with bought false makes it a part to print again` } : null;
  }
  const { bought } = args;
  if (!part) return { field: 'part', why: 'name the part that is bought or not' };
  if (bought && names) return { field: 'bought', why: 'nobody prints a part that is bought, so it takes no printer and no material' };
  if (!bought && !part.not_printed) return { field: 'bought', why: `${part.id} is a part to print already` };
  const { not_printed: _, ...printed } = part;
  return { parts: parts.map((p) => (p === part ? (bought ? { ...part, not_printed: true } : printed) : p)), alone: !names };
}

/** `next` as the part's target, or as the project's and that of every part that follows it. */
function put(model: Targeted, part: string | null, next: MadeFor): { model: Targeted; made: MadeFor } {
  const parts = model.parts.map((p) =>
    (part === null ? !p.made_for?.own : p.id === part) ? { ...p, made_for: next } : p,
  );
  return { model: { parts, made_for: part === null ? next : model.made_for }, made: next };
}

/** The targets a waiting change alters, as the core's preview lists them (F-205). */
export function mockTargetChanges(before: Targeted, after: Targeted): TargetChange[] {
  const same = (a: MadeFor | null, b: MadeFor | null) => JSON.stringify(a) === JSON.stringify(b);
  const changes: TargetChange[] = [];
  if (!same(before.made_for, after.made_for)) {
    changes.push({ part: null, before: before.made_for, after: after.made_for });
  }
  for (const part of after.parts) {
    const old = before.parts.find((p) => p.id === part.id);
    const was = old?.made_for ?? null;
    const [bought, wasBought] = [part.not_printed ?? false, old?.not_printed ?? false];
    if (bought !== wasBought || ((was?.own || part.made_for?.own) && !same(was, part.made_for))) {
      changes.push({ part: part.id, before: was, after: part.made_for, ...(bought !== wasBought && { bought }) });
    }
  }
  return changes;
}

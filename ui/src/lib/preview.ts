// The preview's list of changes (F-205): the rows the plan card shows from
// the core's preview slice, each with its value before and after. The core
// compares the two models; this only words and formats what it sent.
// Lengths show to 0.01 mm (NF-21); units come from the message files
// (NF-19).
import { movedParts } from './assembly';
import type { ElementChange, FieldChange, InputValue, InterfaceChange, JointChange, MotionKind, Measured, PartSlicing, PlaceChange, PreviewView, RuleChange, SlicedPart, TargetChange, Valued, Vec3, Weight } from './core';
import { grams } from './mass';
import type { MessageKey } from './i18n/index.svelte';
import { featureName, fullName, partName, placeName } from './names.svelte';
import { liesText, loadText } from './orientation';
import { difference, filament, money, printTime, slicerName, sliceState, whyNotSliced } from './slicing';
import { madeForLine } from './target';

/** One row of the preview's list. */
export interface PreviewRow {
  /** What changed, such as `base_t` or `Motor mount · Base: distance_mm`. */
  label: string;
  /** The value before the change, or `null` for something new. */
  before: string | null;
  /** The value after the change, or `null` for something gone. */
  after: string | null;
  /** A word for what happened, such as "new", "removed" or "moved", or the difference, such as "+43 s". */
  note: string | null;
  /** Set when the row says that something may be wrong. */
  warning?: true;
}

type Translate = (key: MessageKey, params?: Record<string, string | number>) => string;

/** A length, an angle or a count as the app shows it. */
function quantity(field: string, n: number, t: Translate): string {
  if (field.endsWith('_mm')) return t('preview.mm', { value: n.toFixed(2) });
  if (field.endsWith('_deg')) return t('preview.deg', { value: n.toFixed(2) });
  return String(n);
}

function isExpr(value: InputValue): value is { expr: string } {
  return (
    typeof value === 'object' &&
    value !== null &&
    !Array.isArray(value) &&
    Object.keys(value).length === 1 &&
    typeof (value as { expr?: unknown }).expr === 'string'
  );
}

/** A field's value as the list shows it, or `null` for a list or group, which shows as changed. */
function fieldText(field: string, value: InputValue, t: Translate): string | null {
  const name = field.split('.').at(-1) ?? field;
  if (typeof value === 'number') return quantity(name, value, t);
  if (typeof value === 'string') return value;
  if (isExpr(value)) return value.expr;
  return null;
}

/** A parameter's value, or its expression when it does not evaluate. */
function valued(v: Valued): string {
  return v.value ?? v.expression;
}

const AXES = ['X', 'Y', 'Z'] as const;

function length(mm: number, t: Translate): string {
  return t('preview.mm', { value: mm.toFixed(2) });
}

function size(m: Measured, t: Translate): string {
  const [x, y, z] = m.size_mm.map((n) => n.toFixed(2));
  return t('preview.box', { x: x!, y: y!, z: z! });
}

function volume(m: Measured, t: Translate): string {
  return t('preview.cm3', { value: (m.volume_mm3 / 1000).toFixed(2) });
}

/**
 * The estimated mass before and after (F-600), when it is known after the
 * change and differs to 0.1 g. A change of material names the material
 * with each value; otherwise the label names it.
 */
function massRow(part: string, was: Weight | null, now: Weight | null, t: Translate): PreviewRow | null {
  if (!now) return null;
  const same = !was || was.material === now.material;
  const show = (w: Weight) => (same ? t('preview.g', { value: grams(w) }) : t('preview.gOf', { value: grams(w), material: w.material }));
  if (was && show(was) === show(now)) return null;
  const label = same ? t('preview.mass', { part: partName(part), material: now.material }) : t('preview.massOnly', { part: partName(part) });
  return { label, before: was ? show(was) : null, after: show(now), note: null };
}

/**
 * What a part takes to print before and after, as the slicer worked it out
 * (F-510): the time, the filament with the support, and the cost, where they
 * change. It waits until the slicer said both.
 */
function sliceRows(part: string, was: PartSlicing | undefined, now: PartSlicing | undefined, t: Translate): PreviewRow[] {
  if (!now) return [];
  const name = partName(part);
  const time = (note: string): PreviewRow => ({ label: t('preview.printTime', { part: name }), before: null, after: null, note });
  if (sliceState(now) === 'waiting' || (was && sliceState(was) === 'waiting')) return [time(t('preview.slicing'))];
  const [old, next] = [was?.sliced ?? null, now.sliced];
  // A part that had no numbers before says why beside its name in the project panel.
  if (!next) return old && now.not_sliced ? [time(whyNotSliced(now.not_sliced))] : [];
  const row = (label: string, value: (sliced: SlicedPart) => number, text: (n: number) => string): PreviewRow[] => {
    const [a, b] = [old && value(old), value(next)];
    if (a !== null && text(a) === text(b)) return [];
    return [{ label, before: a === null ? null : text(a), after: text(b), note: a === null || text(Math.abs(b - a)) === text(0) ? null : difference(b - a, text) }];
  };
  const { cost } = next;
  return [
    ...row(t('preview.printTimeIn', { part: name, slicer: slicerName(next.profile.slicer) }), (s) => s.time_s, printTime),
    ...row(t('preview.filament', { part: name }), (s) => s.grams, filament),
    // Support that comes or goes is worth a line; a new part without any is not.
    ...(old || next.support_grams > 0 ? row(t('preview.support', { part: name }), (s) => s.support_grams, filament) : []),
    ...(cost && (!old || old.cost) ? row(t('preview.cost', { part: name }), (s) => s.cost?.amount ?? 0, (amount) => money({ ...cost, amount })) : []),
  ];
}

/** What a text says on a mirrored part, by the text's id behind it (F-101). */
const MIRROR_TEXT = 'mirrored.texts.';

/** Where a part is cut, by the cut's id behind it, and of a piece which one it is of its part (F-803). */
const CUT = 'split.';
const PIECE_NUMBER = 'piece.number';

/** A field's row: before and after, or a word when the value is a list. */
function fieldRow(label: string, change: FieldChange, t: Translate): PreviewRow {
  const { field, before, after } = change;
  // How a part lies on the plate, in the words of the Checks tab (F-506).
  if (field === 'orientation.lies') {
    return { label: t('preview.lies', { part: label }), before: liesText(String(before)), after: liesText(String(after)), note: null };
  }
  if (field === 'orientation.load') {
    return { label: t('preview.load', { part: label }), before: loadText(String(before)), after: loadText(String(after)), note: null };
  }
  // What a part or a feature is called (D-03).
  if (field === 'name') {
    return { label: t('preview.name', { name: label }), before: String(before), after: String(after), note: null };
  }
  // Whose mirror image a part is, and what a text says there (F-101).
  if (field === 'mirrored.of') {
    const of = (part: InputValue) => (typeof part === 'string' ? partName(part) : null);
    return { label: t('preview.mirrorOf', { part: label }), before: of(before), after: of(after), note: after === null ? t('preview.ownWay') : null };
  }
  // Where a part is cut, and whose piece one is (F-803).
  if (field.startsWith(CUT)) {
    const said = (at: InputValue) => (at === null ? null : String(at));
    return { label: t('preview.cut', { part: label, cut: field.slice(CUT.length) }), before: said(before), after: said(after), note: null };
  }
  if (field === 'piece.of') {
    const of = (part: InputValue) => (typeof part === 'string' ? partName(part) : null);
    return { label: t('preview.pieceOf', { part: label }), before: of(before), after: of(after), note: null };
  }
  if (field === 'suppressed') {
    const word = (off: InputValue) => t(off === true ? 'preview.suppressed' : 'preview.active');
    return { label, before: word(before), after: word(after), note: null };
  }
  const was = before === null ? null : fieldText(field, before, t);
  const now = after === null ? null : fieldText(field, after, t);
  const listed = (before !== null && was === null) || (after !== null && now === null);
  if (listed) {
    return { label: `${label}: ${field}`, before: null, after: null, note: t('preview.changed') };
  }
  const note = before === null ? t('preview.new') : after === null ? t('preview.removed') : null;
  return { label: `${label}: ${field}`, before: was, after: now, note };
}

/** What a part or the project is made for, before and after (F-800). */
function targetRow({ part, before, after, bought }: TargetChange, t: Translate): PreviewRow {
  // A part that is bought from now on has no target to compare (F-404).
  if (bought && part !== null) return { label: partName(part), before: null, after: t('part.buy'), note: null };
  const label = part === null ? t('target.madeFor') : t('target.madeForOf', { part: partName(part) });
  const was = before && madeForLine(before, t);
  const now = after && madeForLine(after, t);
  if (was !== now) return { label, before: was, after: now, note: null };
  if (bought === false) return { label, before: t('part.buy'), after: now, note: null };
  // The same choices: the part stopped or started following the project,
  // or the target takes newer values.
  const note =
    before?.own === after?.own ? 'preview.targetValues' : after?.own ? 'target.own' : 'preview.targetDefault';
  return { label, before: null, after: now, note: t(note) };
}

/** A point of the project, in mm. */
function pointText([x, y, z]: Vec3, t: Translate): string {
  // Not "-0.00": a turn leaves such a zero.
  const n = (value: number) => (Math.abs(value) < 0.005 ? 0 : value).toFixed(2);
  return t('preview.point', { x: n(x), y: n(y), z: n(z) });
}

/** What an element or a place that comes, goes or moves shows: where it was and where it is then. */
function positionRow(label: string, change: ElementChange['change'], was: Vec3 | null, now: Vec3 | null, t: Translate): PreviewRow {
  const note = change === 'added' ? t('preview.new') : change === 'removed' ? t('preview.removed') : null;
  const before = change === 'added' || !was ? null : pointText(was, t);
  const after = change === 'removed' || !now ? null : pointText(now, t);
  return { label, before, after, note: note ?? (before === null && after === null ? t('preview.changed') : null) };
}

/** An element of the skeleton: where it goes, or the values written otherwise when it stays there (F-117). */
function elementRows(e: ElementChange, t: Translate): PreviewRow[] {
  const label = t('preview.skeleton', { name: e.name });
  const row = positionRow(label, e.change, e.before?.point ?? null, e.after?.point ?? null, t);
  return e.change !== 'changed' || row.before !== row.after || e.fields.length === 0
    ? [row]
    : e.fields.map((field) => fieldRow(label, field, t));
}

/** An interface between parts that comes or goes, or each of its values and holes that are written otherwise (F-118). */
function interfaceRows({ name, change, fields }: InterfaceChange, t: Translate): PreviewRow[] {
  const label = t('preview.interface', { name });
  if (change !== 'changed') return [{ label, before: null, after: null, note: t(change === 'added' ? 'preview.new' : 'preview.removed') }];
  const at = (value: InputValue) => (Array.isArray(value) ? value.map((n) => fieldText('at', n, t)).join(', ') : null);
  return fields.map((field) => {
    // The interface's middle on its plane, which is at 0, 0 unless it says otherwise.
    if (field.field === 'at_mm') {
      const middle = (value: InputValue) => at(value) ?? '0, 0';
      return { label: t('preview.interfaceMiddle', { name }), before: middle(field.before), after: middle(field.after), note: null };
    }
    // The way a hook, a tail or a guide points, which is 0 unless it says otherwise.
    if (field.field.startsWith('toward_deg.')) {
      const way = (value: InputValue) => fieldText('toward_deg', value ?? 0, t);
      return { label: t('preview.interfaceWay', { name, hole: field.field.slice('toward_deg.'.length) }), before: way(field.before), after: way(field.after), note: null };
    }
    if (!field.field.startsWith('holes.')) return fieldRow(label, field, t);
    // One hole of the pattern: where it lies, from that middle.
    const [before, after] = [at(field.before), at(field.after)];
    const note = before === null ? t('preview.new') : after === null ? t('preview.removed') : null;
    return { label: t('preview.interfaceHole', { name, hole: field.field.slice('holes.'.length) }), before, after, note };
  });
}

/** A moving joint that comes or goes, or each of its values that is written otherwise (F-111). */
function jointRows({ joint, kind, moves, change, fields }: JointChange, t: Translate): PreviewRow[] {
  const label = t('preview.joint', { name: joint });
  if (change === 'removed') return [{ label, before: null, after: null, note: t('preview.removed') }];
  if (change === 'added') return [{ label, before: null, after: t('preview.jointMoves', { place: placeName(moves, moves), does: t(`moving.does.${kind}`) }), note: t('preview.new') }];
  return fields.map((field): PreviewRow => {
    if (field.field === 'kind') return { label, before: t(`moving.does.${field.before as MotionKind}`), after: t(`moving.does.${field.after as MotionKind}`), note: null };
    if (!field.field.startsWith('range_')) return fieldRow(label, field, t);
    const ends = (value: InputValue) => (Array.isArray(value) ? value.map((end) => fieldText(field.field, end, t)).join(' … ') : null);
    const [before, after] = [ends(field.before), ends(field.after)];
    // Only a joint that still turns goes all the way round without its range.
    const none = kind === 'revolute' && field.field === 'range_deg' ? t('moving.free') : t('preview.removed');
    return { label: t('preview.jointRange', { name: joint }), before, after, note: after === null ? none : null };
  });
}

/** What the change does to parts it does not write to (F-118, F-119), or `null` when there are none. */
export interface AlsoAffected {
  /** The ids of all of them, the ones with another shape first. */
  parts: string[];
  /** Those that get another shape: they take a size from what changes, such as an interface or a parameter. */
  reshaped: string[];
  /** Those that move, with their places, as `movedParts` words them. */
  moved: string;
}

/**
 * Whether the change has to be looked at where the parts stand: it touches
 * the layout alone, so no part looks different, or it puts parts at several
 * new places, and as modeled they would lie one inside the other.
 */
export function isLaidOut({ parts, meshes, places, skeleton, interfaces, joints }: PreviewView): boolean {
  const alone = parts.length === 0 && meshes.length === 0 && places.length + skeleton.length + interfaces.length + joints.length > 0;
  return alone || places.filter((p) => p.change === 'added').length > 1;
}

/** The bought components the change puts in a place in the project, each a part of its own (F-404). */
export function boughtPlaced({ parts, places }: PreviewView): string[] {
  const bought = (part: string) => parts.some((p) => p.part === part && p.features.length === 1 && p.features[0]?.kind === 'component');
  return places.filter((p) => p.change === 'added' && bought(p.part)).map((p) => p.part);
}

/**
 * The parts the change alters without writing to them: each one that
 * rebuilds, and each one that moves with what it stands on. The part that
 * the change is `about`, such as the one a fix is for, is no other part when
 * it takes its size from a parameter.
 */
export function alsoAffected(preview: PreviewView, about: string | null = null): AlsoAffected | null {
  const rebuilt = new Set(preview.meshes.map((mesh) => mesh.part));
  const written = (part: string) => preview.parts.some((p) => p.part === part && (p.change !== 'changed' || p.fields.length + p.features.length > 0));
  const reshaped = preview.parts.map(({ part }) => part).filter((part) => rebuilt.has(part) && !written(part) && part !== about);
  const moves = preview.places.filter((p) => p.moves && p.change === 'changed' && p.fields.length === 0 && !written(p.part));
  const parts = [...new Set([...reshaped, ...moves.map((p) => p.part)])];
  return parts.length > 0 ? { parts, reshaped, moved: movedParts(moves) } : null;
}

/** A place: where the part's origin goes, that the part turns there, or what is written otherwise (F-111, F-119). */
function placeRows(p: PlaceChange, t: Translate): PreviewRow[] {
  const label = t('preview.place', { name: placeName(p.place, p.part) });
  const row = positionRow(label, p.change, p.before?.move_mm ?? null, p.after?.move_mm ?? null, t);
  if (p.change !== 'changed' || row.before !== row.after) return [row];
  if (p.moves) return [{ label, before: null, after: null, note: t('preview.turned') }];
  return p.fields.length === 0 ? [row] : p.fields.map((field) => fieldRow(label, field, t));
}

/** A rule of the project's layout that the change lets go of, with the reason, or takes up again (F-413). */
function ruleRow({ text, why }: RuleChange, t: Translate): PreviewRow {
  const label = t('preview.rule', { rule: text });
  return { label, before: null, after: null, note: why === null ? t('preview.ruleKept') : t('preview.ruleLeft', { why }), ...(why === null ? {} : { warning: true }) };
}

/** The named parameters that the change adds, removes or gives another value. */
export function parameterRows({ parameters }: Pick<PreviewView, 'parameters'>, t: Translate): PreviewRow[] {
  return parameters.map((p) => {
    let before = p.before ? valued(p.before) : null;
    let after = p.after ? valued(p.after) : null;
    // The same value written another way: show what was written.
    if (p.before && p.after && before === after) {
      before = p.before.expression;
      after = p.after.expression;
    }
    const note = p.before === null ? t('preview.new') : p.after === null ? t('preview.removed') : null;
    return { label: p.name, before, after, note };
  });
}

/**
 * The rows of the preview: the named parameters first, then the rules of
 * the layout that go or come back, then what the project and its parts are
 * made for, then the elements of the skeleton, the
 * interfaces between parts, the moving joints and the places that change or
 * move, then each
 * part with its size along each axis, its volume, its estimated mass and
 * what it takes to print where they change, its own fields and its features.
 * A new part shows its whole size. `slicing` says what the parts take as
 * they are.
 * First of all come the lofts that swing out between two profiles: nothing
 * else in the list shows it (F-101).
 */
export function previewRows(preview: PreviewView, t: Translate, slicing: readonly PartSlicing[] = []): PreviewRow[] {
  const rows: PreviewRow[] = preview.swings.map(({ part, feature, stray_mm, between: [a, b] }) => ({
    label: t('preview.swing', { feature: fullName(part, feature), a: featureName(part, a), b: featureName(part, b) }),
    before: null,
    after: length(stray_mm, t),
    note: t('preview.swingHelp'),
    warning: true,
  }));
  rows.push(...parameterRows(preview, t));
  rows.push(...preview.rules.map((change) => ruleRow(change, t)));
  rows.push(...preview.targets.map((change) => targetRow(change, t)));
  rows.push(...preview.skeleton.flatMap((change) => elementRows(change, t)));
  rows.push(...preview.interfaces.flatMap((change) => interfaceRows(change, t)));
  rows.push(...preview.joints.flatMap((change) => jointRows(change, t)));
  rows.push(...preview.places.flatMap((change) => placeRows(change, t)));
  for (const part of preview.parts) {
    const name = partName(part.part);
    if (part.change !== 'changed') {
      rows.push({
        label: name,
        before: null,
        after: null,
        note: t(part.change === 'added' ? 'preview.newPart' : 'preview.removedPart'),
      });
    }
    if (part.change === 'removed') continue;
    const [was, now] = [part.before, part.after];
    if (now && was) {
      // Only the sizes that change, axis by axis, as the plan's checks name them.
      AXES.forEach((axis, i) => {
        const [a, b] = [length(was.size_mm[i]!, t), length(now.size_mm[i]!, t)];
        if (a !== b) rows.push({ label: t('preview.sizeAlong', { part: name, axis }), before: a, after: b, note: null });
      });
    } else if (now) {
      rows.push({ label: t('preview.size', { part: name }), before: null, after: size(now, t), note: null });
    }
    if (now && (!was || volume(was, t) !== volume(now, t))) {
      rows.push({
        label: t('preview.volume', { part: name }),
        before: was ? volume(was, t) : null,
        after: volume(now, t),
        note: null,
      });
    }
    const mass = massRow(part.part, was?.weight ?? null, now?.weight ?? null, t);
    if (mass) rows.push(mass);
    const sliced = (all: readonly PartSlicing[]) => all.find((s) => s.part === part.part);
    rows.push(...sliceRows(part.part, was ? sliced(slicing) : undefined, sliced(preview.slicing), t));
    const freed = part.fields.some(({ field, after }) => field === 'mirrored.of' && after === null);
    for (const change of part.fields) {
      const { field, before, after } = change;
      // A mirrored part's plane follows from its place, which has a row of its own. One that goes its own way keeps its texts.
      if (field === 'mirrored.plane' || (freed && field.startsWith(MIRROR_TEXT))) continue;
      // A piece is called by its number.
      if (field === PIECE_NUMBER) continue;
      if (field.startsWith(MIRROR_TEXT)) {
        const text = featureName(part.part, field.slice(MIRROR_TEXT.length));
        rows.push({ label: t('preview.mirrorText', { part: name, text }), before: before === null ? null : String(before), after: after === null ? null : String(after), note: null });
      } else {
        rows.push(fieldRow(name, change, t));
      }
    }
    for (const feature of part.features) {
      const label = fullName(part.part, feature.id);
      if (feature.change === 'added' || feature.change === 'removed') {
        const added = feature.change === 'added';
        rows.push({
          label,
          before: added ? null : feature.kind,
          after: added ? feature.kind : null,
          note: t(added ? 'preview.new' : 'preview.removed'),
        });
        continue;
      }
      if (feature.moved) {
        rows.push({ label, before: null, after: null, note: t('preview.moved') });
      }
      for (const field of feature.fields) {
        rows.push(fieldRow(label, field, t));
      }
    }
  }
  return rows;
}

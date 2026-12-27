// What Analyze mode says of the parts it shows (F-600, F-608). Every value
// comes from the core (AD-04); this file words it, and says beside it what
// it assumes and how exact it is. Lengths show to 0.01 mm (NF-21), a mass
// and a centre of mass to 0.1, since both are estimates.
import { analysedOf, comparedNow, overhangLimit, overhangOf, reviewable, reviews, subjectOf, supportFor, toolNow, type Subject } from './analyze';
import { checkName, checksError, resultLabel, statusName } from './checks';
import type { Analysed, CheckName, CheckResult, Measured, MissingMass, PartChecks, PrintCheckStatus, Vec3, Weight } from './core';
import type { CoreState } from './core-state.svelte';
import { locale, t, type MessageKey } from './i18n/index.svelte';
import { partName, partNames } from './names.svelte';
import { liesText } from './orientation';
import { ownParts } from './references';
import { versionName } from './versions';
import type { AnalyzeTool, View } from './view.svelte';

/** A name and its value. */
export type Line = [label: string, value: string];

/** What a tool found, in the order the panel draws it. */
export interface Results {
  title: string;
  /** What it speaks of. */
  subtitle: string;
  main: Line | null;
  /** Why there is no main value. */
  why: string | null;
  lines: Line[];
  /** What the values rest on. */
  assumes: Line[];
  /** How exact they are (F-608); '' without a value. */
  exact: string;
  notes: string[];
}

/** One line of Compare: the same value of both sides. */
export interface ComparedRow {
  label: string;
  values: [string, string];
  /** How each side came out of a check, or `null` for a value that is none. */
  statuses: [PrintCheckStatus | null, PrintCheckStatus | null] | null;
  differs: boolean;
}

/** Two parts, or a part before and after a change, side by side. */
export interface Compared {
  names: [string, string];
  rows: ComparedRow[];
  assumes: Line[];
  exact: string;
}

const NONE = '–';

function number(value: number, digits: number): string {
  // Not "-0.0": a turn leaves such a zero.
  const near = Math.abs(value) < 0.5 * 10 ** -digits ? 0 : value;
  return new Intl.NumberFormat(locale(), { minimumFractionDigits: digits, maximumFractionDigits: digits }).format(near);
}

/** At most `digits` decimals, without zeros at the end. */
function short(value: number, digits = 2): string {
  return new Intl.NumberFormat(locale(), { maximumFractionDigits: digits }).format(value);
}

/** An estimated mass, to 0.1 g. */
export function massText(grams: number): string {
  return t('analyze.massAbout', { mass: number(grams, 1) });
}

/** A centre of mass, to 0.1 mm. */
export function centreText(at: Vec3): string {
  const [x, y, z] = at.map((value) => number(value, 1)) as [string, string, string];
  return t('preview.point', { x, y, z });
}

function sizeText(size: Vec3): string {
  const [x, y, z] = size.map((value) => number(value, 2)) as [string, string, string];
  return t('preview.box', { x, y, z });
}

const volumeText = (mm3: number) => t('preview.cm3', { value: number(mm3 / 1000, 2) });

const MISSING: Record<MissingMass, MessageKey> = {
  waits: 'analyze.missing.waits',
  not_built: 'analyze.missing.notBuilt',
  empty: 'analyze.missing.empty',
  no_target: 'analyze.missing.noTarget',
  refused: 'analyze.missing.refused',
};

const list = (items: string[]) => new Intl.ListFormat(locale(), { type: 'conjunction' }).format(items);

/** What the estimate of a mass took for granted. */
function massAssumes(weight: Weight): Line[] {
  return [
    [t('analyze.material'), materialText(weight)],
    [t('analyze.walls'), t('analyze.wallsOf', { count: weight.wall_count, width: short(weight.line_width_mm) })],
    [t('analyze.infill'), t('analyze.infillOf', { share: short(weight.infill_pct, 1) })],
    [t('analyze.leftOut'), t('analyze.leftOutSupport')],
  ];
}

function materialText({ material, density_g_per_cm3, material_source }: Weight): string {
  const words = { material, density: short(density_g_per_cm3) };
  return t(material_source.startsWith('edited:') ? 'analyze.materialYours' : 'analyze.materialOf', words);
}

/** The same for several parts: each way to print once, with the parts that print so. */
function massesAssume(core: CoreState): Line[] {
  const ways = new Map<string, { weight: Weight; count: number }>();
  for (const { part, count } of core.analysis.parts) {
    const weight = core.parts.find((p) => p.id === part)?.weight;
    if (!weight) continue;
    const way = [materialText(weight), weight.wall_count, weight.line_width_mm, weight.infill_pct].join();
    const known = ways.get(way);
    if (known) known.count += count;
    else ways.set(way, { weight, count });
  }
  if (ways.size === 1) return massAssumes([...ways.values()][0]!.weight);
  return [
    ...[...ways.values()].map(({ weight, count }): Line => [
      materialText(weight),
      t('analyze.wayOf', { walls: weight.wall_count, width: short(weight.line_width_mm), share: short(weight.infill_pct, 1), pieces: pieces(count) }),
    ]),
    [t('analyze.leftOut'), t('analyze.leftOutSupport')],
  ];
}

const pieces = (count: number) => (count === 1 ? t('analyze.piece') : t('analyze.pieces', { count }));

/** How far a slicer's answer may lie from a mass; '' without one. */
function massExact(share: number | null | undefined): string {
  return share == null ? '' : t('analyze.exact.mass', { share: short(share, 0) });
}

/** The parts of the sum that have no mass, each reason once. */
function withoutMass(core: CoreState): string[] {
  const reasons = Object.keys(MISSING) as MissingMass[];
  return reasons.flatMap((reason) => {
    const parts = core.analysis.parts.filter((p) => p.missing === reason).map((p) => p.part);
    return parts.length > 0 ? [t('analyze.without', { parts: list(partNames(parts)), why: t(MISSING[reason]) })] : [];
  });
}

/** The subject holds bought parts, which are not weighed: the value says so. */
function boughtNote(core: CoreState, subject: Subject, key: 'analyze.boughtMass' | 'analyze.boughtCentre'): string[] {
  const holds = core.bought.some(({ at }) => subject.kind !== 'part' || at.some(({ part }) => part === subject.part));
  return holds ? [t(key)] : [];
}

/** A change waits, and the values are those of the model without it. */
function waitingNote(core: CoreState): string[] {
  if (core.versions.comparing !== null) return [t('versions.analyze')];
  return core.pendingChange ? [t(reviewable(core).length > 0 ? 'analyze.waitsCompare' : 'analyze.waits')] : [];
}

function sizeLines(analysed: Analysed | null): Line[] {
  return [
    ...(analysed?.size_mm ? ([[t('analyze.size'), sizeText(analysed.size_mm)]] as Line[]) : []),
    ...(analysed && analysed.volume_mm3 !== null ? ([[t('analyze.volume'), volumeText(analysed.volume_mm3)]] as Line[]) : []),
  ];
}

function massResults(core: CoreState, subject: Subject): Results {
  const title = t('analyze.mass');
  if (subject.kind === 'part') {
    const analysed = analysedOf(core, subject.part);
    const weight = core.parts.find((p) => p.id === subject.part)?.weight ?? null;
    const missing = analysed?.missing ?? null;
    return {
      title,
      subtitle: partName(subject.part),
      main: weight ? [t('analyze.mass'), massText(weight.mass_g)] : null,
      why: weight ? null : t(MISSING[missing ?? 'waits']),
      lines: [
        ...(analysed && analysed.count > 1 && analysed.mass_g !== null
          ? ([[t('analyze.piecesTogether', { count: analysed.count }), massText(analysed.mass_g)]] as Line[])
          : []),
        ...sizeLines(analysed),
      ],
      assumes: weight ? massAssumes(weight) : [],
      exact: massExact(weight?.accuracy_pct),
      notes: [...boughtNote(core, subject, 'analyze.boughtMass'), ...waitingNote(core)],
    };
  }
  const { mass_g, mass_accuracy_pct, pieces: count } = core.analysis;
  return {
    title,
    subtitle: t('analyze.all'),
    main: mass_g === null ? null : [t('analyze.together'), massText(mass_g)],
    why: mass_g === null ? t('analyze.noMass') : null,
    lines: mass_g === null ? [] : [[t('analyze.printedPieces'), String(count)]],
    assumes: mass_g === null ? [] : massesAssume(core),
    exact: massExact(mass_accuracy_pct),
    notes: [...withoutMass(core), ...boughtNote(core, subject, 'analyze.boughtMass'), ...waitingNote(core)],
  };
}

/** How exact a centre of mass is. That of one part was measured beside the masses ({@link Weight.accuracy_pct}): at most 2.5 % off. */
function centreExact(core: CoreState, subject: Subject): string {
  return subject.kind === 'part' ? t('analyze.exact.centrePart') : t('analyze.exact.centreAll', { share: short(core.analysis.mass_accuracy_pct ?? 0, 0) });
}

function centreResults(core: CoreState, subject: Subject): Results {
  const alone = subject.kind === 'part' ? (core.parts.find((p) => p.id === subject.part)?.weight ?? null) : null;
  const { centre_of_mass_mm, centre_mass_g, placed, adrift, mass_g } = core.analysis;
  const at = subject.kind === 'part' ? (alone?.centre_of_mass_mm ?? null) : centre_of_mass_mm;
  const missing = subject.kind === 'part' ? (analysedOf(core, subject.part)?.missing ?? null) : null;
  // Of all parts, the mass that has this centre: not that of parts which stand nowhere yet.
  const mass = subject.kind === 'part' ? alone?.mass_g : centre_mass_g;
  const why = subject.kind === 'part' ? t(MISSING[missing ?? 'waits']) : t(mass_g === null ? 'analyze.noMass' : 'analyze.noPlace');
  return {
    title: t('analyze.centre'),
    subtitle: subject.kind === 'part' ? partName(subject.part) : t('analyze.all'),
    main: null,
    why: at ? null : why,
    lines: at
      ? [
          ...(['X', 'Y', 'Z'] as const).map((axis, i): Line => [axis, t('preview.mm', { value: number(at[i]!, 1) })]),
          ...(mass != null ? ([[t('analyze.mass'), massText(mass)]] as Line[]) : []),
        ]
      : [],
    assumes: at
      ? [
          [t('analyze.measuredFrom'), t(subject.kind === 'part' ? 'analyze.fromPart' : placed ? 'analyze.fromProject' : 'analyze.fromModeled')],
          ...(alone ? massAssumes(alone) : massesAssume(core)),
        ]
      : [],
    exact: at ? centreExact(core, subject) : '',
    notes: [
      ...(subject.kind === 'all' && adrift.length > 0 && at ? [t('analyze.adrift', { parts: list(partNames(adrift)) })] : []),
      ...(subject.kind === 'all' ? withoutMass(core) : []),
      ...boughtNote(core, subject, 'analyze.boughtCentre'),
      ...waitingNote(core),
    ],
  };
}

const checksOf = (core: CoreState, part: string) => core.checks.find((c) => c.part === part);

/** What the row of a part says while its overhang check has no result. */
function noOverhang(checks: PartChecks | undefined): string {
  return checks?.error ? checksError(checks.error) : t('checks.checking');
}

function overhangResults(core: CoreState, subject: Subject): Results {
  const limit = overhangLimit(core);
  const parts = subject.kind === 'part' ? [subject.part] : ownParts(core).map((p) => p.id);
  const found = parts.flatMap((part) => {
    const angle = overhangOf(checksOf(core, part))?.angle_deg;
    return angle === undefined ? [] : [{ part, angle }];
  });
  const worst = found.reduce<{ part: string; angle: number } | null>((most, one) => (most && most.angle >= one.angle ? most : one), null);
  const support = parts.map((part) => supportFor(checksOf(core, part))).filter((needs) => needs !== null);
  const own = subject.kind === 'part' ? checksOf(core, subject.part) : undefined;
  const lies = own?.orientation.face ?? own?.orientation.up ?? null;
  return {
    title: t('analyze.overhang'),
    subtitle: subject.kind === 'part' ? partName(subject.part) : t('analyze.all'),
    main: worst ? [t('analyze.steepest'), angleText(worst.angle)] : null,
    why: worst ? null : subject.kind === 'part' ? noOverhang(own) : t('analyze.noOverhangYet'),
    lines: [
      ...(subject.kind === 'all' && worst && worst.angle > 0 ? ([[t('analyze.steepestAt'), partName(worst.part)]] as Line[]) : []),
      ...(support.length > 0 ? [subject.kind === 'part' ? supportLine(support[0]!) : supportCount(support)] : []),
    ],
    assumes: [
      ...(limit === null ? [] : ([[t('analyze.limit'), t('analyze.limitOf', { limit: short(limit, 1) })]] as Line[])),
      [t('analyze.printsUp'), subject.kind === 'part' ? (lies === null ? NONE : liesText(lies)) : t('analyze.eachItsOwn')],
    ],
    exact: worst ? t('analyze.exact.overhang') : '',
    notes: [
      t('analyze.overhangHoles'),
      ...(subject.kind === 'all' ? leftOut(core, found.map(({ part }) => part)) : []),
      ...waitingNote(core),
    ],
  };
}

/** Whether a part needs support, and for what: a steep wall is not the only reason. */
function supportLine(needs: CheckResult[]): Line {
  return [t('analyze.support'), needs.length > 0 ? t('analyze.supportYes', { findings: list(needs.map(resultLabel)) }) : t('analyze.supportNo')];
}

/** How many of the parts whose checks are known need support. */
function supportCount(parts: CheckResult[][]): Line {
  return [t('analyze.needSupport'), t('analyze.needSupportOf', { count: parts.filter((needs) => needs.length > 0).length, all: parts.length })];
}

/** The parts that `found` leaves out, and why: those the map cannot colour, and those whose overhang check has no result. */
function leftOut(core: CoreState, found: string[]): string[] {
  const grey = noDirection(core);
  // Without any result, the panel says so in place of the values.
  const unknown = found.length === 0 ? [] : ownParts(core).map((p) => p.id).filter((part) => !found.includes(part) && !grey.includes(part));
  return [
    ...(grey.length > 0 ? [t('analyze.noDirection', { parts: list(partNames(grey)) })] : []),
    ...(unknown.length > 0 ? [t('analyze.noOverhang', { parts: list(partNames(unknown)) })] : []),
  ];
}

/** Without a printer, or without a side to lie on, nobody knows how a part prints. */
function noDirection(core: CoreState): string[] {
  return core.meshes
    .filter((mesh) => mesh.bodies.some((body) => !body.standard_part) && !core.plates.some((plate) => plate.part === mesh.part && plate.pose))
    .map((mesh) => mesh.part);
}

const angleText = (angle: number) => t('analyze.degrees', { angle: short(angle, 1) });

/** The results of the tool that shows, or `null` where Compare has its own table. */
export function resultsOf(core: CoreState, view: View): Results | null {
  const subject = subjectOf(core, view);
  if (!subject) return null;
  switch (toolNow(core, view)) {
    case 'mass':
      return massResults(core, subject);
    case 'centre':
      return centreResults(core, subject);
    case 'overhang':
      return overhangResults(core, subject);
    default:
      return null;
  }
}

/** What a side of Compare is made of. */
interface Side {
  measured: Pick<Measured, 'size_mm' | 'volume_mm3' | 'weight'> | null;
  checks: PartChecks | undefined;
}

/** How one side came out of `check`: its label with a finding, the word for a pass, and what it still waits for. */
function checkText(checks: PartChecks | undefined, check: CheckName): string {
  const result = checks?.results.find((r) => r.check === check);
  if (result) return result.status === 'pass' ? statusName('pass') : resultLabel(result);
  if (checks?.not_checked.some((n) => n.check === check)) return t('checks.status.notChecked');
  return checks?.state === 'checked' || checks?.state === 'unchecked' ? NONE : t('checks.checking');
}

const statusOf = (checks: PartChecks | undefined, check: CheckName) => checks?.results.find((r) => r.check === check)?.status ?? null;

/** Each check either side has something to say about, in the order of the Checks tab. */
export function comparedChecks(a: PartChecks | undefined, b: PartChecks | undefined): ComparedRow[] {
  const all = [...new Set([a, b].flatMap((checks) => [...(checks?.results ?? []), ...(checks?.not_checked ?? [])].map((r) => r.check)))];
  return all.map((check) => {
    const values: [string, string] = [checkText(a, check), checkText(b, check)];
    const statuses: ComparedRow['statuses'] = [statusOf(a, check), statusOf(b, check)];
    // A check that still runs says nothing yet.
    const waits = [a, b].some((checks) => checks?.state === 'checking' && statusOf(checks, check) === null);
    return { label: checkName(check), values, statuses, differs: !waits && (values[0] !== values[1] || statuses[0] !== statuses[1]) };
  });
}

function rowsOf(a: Side, b: Side): ComparedRow[] {
  const row = (label: string, of: (side: Side) => string): ComparedRow => {
    const values: [string, string] = [of(a), of(b)];
    return { label, values, statuses: null, differs: values[0] !== values[1] };
  };
  const weighed = (of: (weight: Weight) => string) => (side: Side) => (side.measured?.weight ? of(side.measured.weight) : NONE);
  return [
    row(t('analyze.size'), ({ measured }) => (measured ? sizeText(measured.size_mm) : NONE)),
    row(t('analyze.volume'), ({ measured }) => (measured ? volumeText(measured.volume_mm3) : NONE)),
    row(t('analyze.mass'), weighed((weight) => massText(weight.mass_g))),
    row(t('analyze.material'), weighed(materialText)),
    row(t('analyze.wallsInfill'), weighed((weight) => t('analyze.wallsInfillOf', { count: weight.wall_count, share: short(weight.infill_pct, 1) }))),
    ...comparedChecks(a.checks, b.checks),
  ];
}

/** How exact the sizes are, and the masses where there are any. */
function comparedExact(a: Side, b: Side): string {
  const shares = [a, b].flatMap(({ measured }) => (measured?.weight ? [measured.weight.accuracy_pct] : []));
  return [t('analyze.exact.size'), ...(shares.length > 0 ? [t('analyze.exact.alsoMass', { share: short(Math.max(...shares), 0) })] : [])].join(' ');
}

/** What Compare shows of two parts or of the waiting change, or `null` while the second part is still to be picked. */
export function comparedOf(core: CoreState, view: View): Compared | null {
  const subject = subjectOf(core, view);
  const beside = (a: Side, b: Side, names: [string, string]): Compared => ({
    names,
    rows: rowsOf(a, b),
    assumes: [
      [t('analyze.shownAs'), t(subject?.kind === 'change' ? 'analyze.shownBeforeAfter' : 'analyze.shownSideBySide')],
      [t('analyze.checksOf'), t('analyze.checksOwn')],
    ],
    exact: comparedExact(a, b),
  });
  if (subject?.kind === 'change') {
    const change = reviewable(core).find((c) => c.part === subject.part);
    if (!change) return null;
    const was: Side = { measured: change.before, checks: checksOf(core, subject.part) };
    // A part whose shape and target the change leaves alone has the checks it had.
    const now: Side = { measured: change.after, checks: core.pendingChange?.checks.find((c) => c.part === subject.part) ?? was.checks };
    const kept = core.compared;
    return beside(was, now, kept ? [t('versions.now'), versionName(kept)] : [t('analyze.before'), t('analyze.after')]);
  }
  if (subject?.kind !== 'pair' || subject.b === null) return null;
  const side = (part: string): Side => {
    const analysed = analysedOf(core, part);
    const weight = core.parts.find((p) => p.id === part)?.weight ?? null;
    const known = analysed?.size_mm && analysed.volume_mm3 !== null;
    return { measured: known ? { size_mm: analysed.size_mm!, volume_mm3: analysed.volume_mm3!, weight } : null, checks: checksOf(core, part) };
  };
  return beside(side(subject.a), side(subject.b), [partName(subject.a), partName(subject.b)]);
}

/** What the row of a part says in the panel on the left. */
export interface PartRow {
  value: string;
  /** Why there is no value, or what to know about it. */
  note: string | null;
  /** The note is a finding that the user did not accept. */
  warns: boolean;
}

/** The row of `part` for the tool that shows. */
export function partRow(core: CoreState, view: View, part: string): PartRow {
  const analysed = analysedOf(core, part);
  const weight = core.parts.find((p) => p.id === part)?.weight ?? null;
  const missing = weight ? null : t(MISSING[analysed?.missing ?? 'waits']);
  const tool: AnalyzeTool = toolNow(core, view);
  if (tool === 'compare') return comparedRow(core, view, part);
  if (tool === 'overhang') {
    const checks = checksOf(core, part);
    const result = overhangOf(checks);
    if (result?.angle_deg === undefined) return { value: NONE, note: noOverhang(checks), warns: false };
    const needs = supportFor(checks) ?? [];
    const open = needs.some(({ check }) => !checks?.accepted.some((a) => a.check === check));
    return { value: angleText(result.angle_deg), note: needs.length > 0 ? t(open ? 'analyze.needsSupport' : 'checks.status.accepted') : null, warns: open };
  }
  if (tool === 'centre') return { value: weight ? centreText(weight.centre_of_mass_mm) : NONE, note: missing, warns: false };
  return { value: analysed?.mass_g != null ? massText(analysed.mass_g) : NONE, note: missing, warns: false };
}

/** In Compare, the row says which side the part is on, or that the change alters it. */
function comparedRow(core: CoreState, view: View, part: string): PartRow {
  if (reviews(core, view)) {
    const altered = reviewable(core).some((change) => change.part === part);
    return { value: altered ? t('analyze.altered') : '', note: null, warns: false };
  }
  const side = comparedNow(core, view).indexOf(part);
  return { value: side < 0 ? '' : t(side === 0 ? 'analyze.first' : 'analyze.second'), note: null, warns: false };
}

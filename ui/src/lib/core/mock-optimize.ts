// "Optimize for printing" as the mocked core does it (F-505, F-506), after
// crates/acw-tools/src/optimize.rs and crates/acw-app/src/optimize.rs. The
// mock tries the way a part lies and the best-scored others. It knows a roof
// for a hole on its side and the chamfer at the plate, takes a finding as
// gone where nothing hangs over, and says that every fix takes all support
// away. crates/acw-app/tests/optimize.rs has it on the real kernel.
import { mockFindingFixes } from './mock-fixes';
import type { Laid } from './mock-orientation';
import type { CheckResult, FixAction, LeftAlone, MadeFor, OptimizeChange, OptimizeChoice, OptimizeView, OrientationWay, ParameterView, PartChecks, PartView } from './types';

/** The parts, the parameters and how the parts lie, as the mocked core keeps a model. */
interface Model {
  parts: PartView[];
  parameters: ParameterView[];
  made_for: MadeFor | null;
  laid?: Record<string, Laid>;
}

type Makes<M> = (model: M) => M;

/** One way to lie, and what laying the part so and each change make of a model. */
interface MockChoice<M> {
  view: OptimizeChoice;
  turn: Makes<M> | null;
  makes: Makes<M>[];
}

/** How many other ways are tried, and what one needs over another to be better (crates/acw-tools/src/optimize.rs). */
const WAYS = 3;
const BETTER_BY = 1;
/** The points of the support in the score, and the chamfer at the plate for a 0.4 mm nozzle. */
const SUPPORT = 0.4;
const FOOT_MM = 0.4;

const open = (checks: PartChecks): CheckResult[] =>
  checks.results.filter((r) => (r.status === 'warn' || r.status === 'fail') && !checks.accepted.some((a) => a.check === r.check));

/** The chamfer at the plate, as a feature of `part` that lies as `way`. */
export function mockFoot<M extends Model>(part: string, way: OrientationWay | undefined): { action: FixAction; make: Makes<M> } {
  const intent = 'Takes up the squash of the first layer, so the part keeps its size at the plate';
  return {
    action: { kind: 'foot', edges: 4, mm: FOOT_MM },
    make: (model) => ({
      ...model,
      parts: model.parts.map((p) => {
        if (p.id !== part) return p;
        const like = p.features.at(-1)!;
        const edges = [{ id: 'e1', edge: [way?.face ?? '', ''] }];
        const inputs = { id: 'foot_chamfer', intent, edges, distance_mm: FOOT_MM };
        return { ...p, features: [...p.features, { ...like, id: 'foot_chamfer', name: null, kind: 'chamfer', suppressed: false, inputs }] };
      }),
    }),
  };
}

/** What a way comes to with its changes, with the support it needed taken away. */
function choice<M extends Model>(part: string, way: OrientationWay, findings: CheckResult[], model: M, left: LeftAlone[]): MockChoice<M> {
  const changes: OptimizeChange[] = [];
  const makes: Makes<M>[] = [];
  const rest: CheckResult[] = [];
  for (const finding of findings) {
    const [found] = mockFindingFixes(part, finding, model, []);
    if (found?.fix.kind !== 'roof') {
      rest.push(finding);
      continue;
    }
    const { kind, holes, shape } = found.fix;
    changes.push({ kind, holes, shape, label: `Give ${holes.join(', ')} a teardrop top`, check: finding.check, needs: [] });
    makes.push((on) => ({ ...on, parts: mockFindingFixes(part, finding, on, [])[0]?.model.parts ?? on.parts }));
  }
  const needed = !way.chosen || changes.length > 0;
  const bevel = mockFoot<M>(part, way);
  changes.push({ ...bevel.action, label: `Give the 4 edges the part stands on a chamfer of ${FOOT_MM} mm`, needs: [] });
  makes.push(bevel.make);
  const mended = rest.length === 0;
  const after = mended
    ? { ...way, score: way.score + SUPPORT * (100 - way.support_score), support_score: 100, support_mm3: 0, overhang_deg: Math.min(way.overhang_deg, 45) }
    : way;
  const turn: Makes<M> | null = way.chosen
    ? null
    : (on) => ({ ...on, laid: { ...on.laid, [part]: { ...on.laid?.[part], face: way.face, up: way.face ? undefined : way.up } } });
  return { view: { way, after, turned: turn !== null, needed, changes, left, open: rest }, turn, makes };
}

/** Whether `a` is worth taking instead of `b`. */
function beats({ view: a }: { view: OptimizeChoice }, { view: b }: { view: OptimizeChoice }): boolean {
  const fails = (one: OptimizeChoice) => one.open.filter((r) => r.status === 'fail').length;
  if (fails(a) !== fails(b)) return fails(a) < fails(b);
  const ahead = a.after.score - b.after.score;
  if (Math.abs(ahead) >= BETTER_BY) return ahead > 0;
  return a.open.length < b.open.length;
}

/** The optimization of one part, from the click to Apply or Discard. */
export class MockOptimization<M extends Model> {
  readonly part: string;
  readonly revision: number;
  previewing = false;
  /** Why the search broke off, as the core says it. */
  stopped: string | null = null;
  #model: M;
  #checks: PartChecks;
  #ways: OrientationWay[];
  #left: LeftAlone[];
  #choices: MockChoice<M>[] = [];
  #best = 0;
  #picked = 0;
  #kept: Set<number>[] = [];

  constructor(model: M, revision: number, checks: PartChecks, left: LeftAlone[]) {
    this.part = checks.part;
    this.revision = revision;
    this.#model = model;
    this.#checks = checks;
    this.#left = left;
    const { ways } = checks.orientation;
    const others = ways.filter((way) => !way.chosen && way.fits && way.contact_mm2 > 0).slice(0, WAYS);
    this.#ways = [...ways.filter((way) => way.chosen), ...others];
  }

  get searching(): boolean {
    return this.stopped === null && this.#choices.length < this.#ways.length;
  }

  /** Tries the next way, or breaks off for `reason` once it tried `ways`. The best one is picked at the end, with every change it needs. */
  step(broken: { reason: string; ways: number } | null): void {
    if (broken && this.searching && this.#choices.length >= broken.ways) {
      this.stopped = broken.reason;
      return;
    }
    const way = this.#ways[this.#choices.length];
    if (!way) return;
    const findings = open(this.#checks).filter(() => way.chosen || way.overhang_deg > 45);
    const next = choice(this.part, way, findings, this.#model, way.chosen ? this.#left : []);
    if (this.#choices.length > 0 && beats(next, this.#choices[this.#best]!)) this.#best = this.#choices.length;
    this.#choices.push(next);
    this.#kept.push(new Set(next.view.needed ? next.makes.keys() : []));
    this.#picked = this.#best;
  }

  /** Picks the way at `index`; `false` when there is none. */
  pick(index: number): boolean {
    if (this.searching || !this.#choices[index]) return false;
    this.#picked = index;
    return true;
  }

  /** Keeps the change at `index` of the picked way, or leaves it out; `false` when there is none. */
  keep(index: number, keep: boolean): boolean {
    if (this.searching || !this.#choices[this.#picked]?.makes[index]) return false;
    if (keep) this.#kept[this.#picked]!.add(index);
    else this.#kept[this.#picked]!.delete(index);
    return true;
  }

  /** The model with what is picked, or `null` when that changes nothing. */
  made(): M | null {
    const one = this.#choices[this.#picked];
    if (this.searching || !one) return null;
    const makes = one.makes.filter((_, i) => this.#kept[this.#picked]!.has(i));
    if (!one.turn && makes.length === 0) return null;
    return [...(one.turn ? [one.turn] : []), ...makes].reduce((model, make) => make(model), this.#model);
  }

  view(): OptimizeView {
    const { orientation } = this.#checks;
    return {
      part: this.part,
      searching: this.searching,
      tried: this.#choices.length,
      to_try: this.#ways.length,
      compared: orientation.ways.length,
      now: orientation.ways.find((way) => way.chosen) ?? null,
      findings: open(this.#checks),
      choices: this.#choices.map(({ view }) => view),
      best: this.#best,
      picked: this.#picked,
      kept: [...(this.#kept[this.#picked] ?? [])].sort((a, b) => a - b),
      previewing: this.previewing,
      ...(this.stopped === null ? {} : { stopped: this.stopped }),
    };
  }
}

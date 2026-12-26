// `explain_value` for the mocked core (F-208): why a value is what it is.
// The core puts the answer together from its rules and its records
// (`crates/acw-tools/src/explain.rs`). The sources, the rules and the limits
// of the checks here are the core's own answers in `explained.json`, which a
// test of `acw-tools` writes; the numbers of a hole are those the mock draws
// it with.
import EXPLAINED from '../explained.json';
import type { MockPoint } from './mock-calibration';
import { shrinkAt } from './mock-calibration';
import { namesIn, valueOf } from './mock-model';
import type {
  ChangeSource,
  CheckName,
  EditResult,
  Explanation,
  FeatureView,
  FitTableView,
  FitValue,
  HistoryEntry,
  InputValue,
  ParameterBehind,
  ParameterView,
  PartView,
  SetBy,
  SetByWhom,
  WhyQuestion,
  WorkedNumber,
  WorkedSize,
} from './types';

interface Recorded {
  asked: { check?: string };
  answer: Explanation;
}
const RECORDED = EXPLAINED as Recorded[];

/** What the mock answers from. */
export interface Records {
  parts: PartView[];
  parameters: ParameterView[];
  /** The part's holes as they are drawn, and the table they are drawn with. */
  points: (part: PartView) => MockPoint[];
  table: (part: PartView) => FitTableView | undefined;
  /** Where the values `uses` of the part's table come from. */
  fitSource: (part: PartView, uses: FitValue[]) => string;
  /** The newest step in place that `wanted` picks; `null` when the history does not tell. */
  step: (wanted: (entry: HistoryEntry) => boolean) => HistoryEntry | null;
}

const BY: Record<ChangeSource, SetByWhom> = { hand: 'user', recovery: 'user', ai_turn: 'ai', script: 'script', mcp_client: 'program' };

const recordedRule = (rule: string) => RECORDED.find(({ answer }) => answer.rule === rule)?.answer;

/** The sizes the rules engine works out for a hole by kind; the mock takes the insert's, whose numbers it knows. */
function numbersOf(point: MockPoint | undefined): WorkedNumber[] {
  if (point?.kind !== 'heat_insert') return [];
  const [diameter, depth] = recordedRule('heat_insert')?.numbers ?? [];
  if (!diameter?.from || !depth) return [];
  const [hole, shrink] = diameter.from;
  if (!hole || !shrink) return [];
  const per_side = Math.round(point.per_side * 1000) / 1000;
  return [
    { ...diameter, value_resolved: point.drawn_mm, from: [{ ...hole, value_resolved: point.bare }, { ...shrink, value_resolved: per_side }] },
    // The mock knows the depth of the M3 insert alone.
    ...(point.size === 'M3' ? [depth] : []),
  ];
}

/** What stands in the feature's properties as worked out by the app. */
export function mockWorked(feature: FeatureView, points: MockPoint[]): WorkedSize[] {
  return numbersOf(points.find((p) => p.feature === feature.id)).map(({ name, value_resolved }) => ({ name, value: value_resolved }));
}

/** The value at `path` in a feature's inputs, such as `on.offset_mm` or `entities[r].rect.length_mm`. */
function at(inputs: InputValue, path: string): InputValue | undefined {
  let value: InputValue | undefined = inputs;
  for (const step of path.split(/\.|(?=\[)/)) {
    const entry = /^\[(.+)\]$/.exec(step)?.[1];
    if (entry !== undefined && Array.isArray(value)) {
      const items: InputValue[] = value;
      value = /^\d+$/.test(entry) ? items[Number(entry)] : items.find((one) => (one as { id?: InputValue } | null)?.id === entry);
    } else {
      value = (value as Record<string, InputValue> | undefined)?.[step];
    }
  }
  return value;
}

function refuse(field: string, message: string): EditResult {
  const error = { code: 'INVALID_INPUT', message, tool: 'explain_value@1', field, fixes: [] };
  return { ok: false, measure: {}, warnings: [], affected: [], moves: [], error };
}

export function mockExplain(question: WhyQuestion, records: Records): EditResult {
  const answer = (measure: Explanation, affected: string[] = []): EditResult => ({
    ok: true,
    measure: JSON.parse(JSON.stringify(measure)) as Record<string, unknown>,
    warnings: [],
    affected,
    moves: [],
    error: null,
  });
  const setBy = (wanted: (entry: HistoryEntry) => boolean): SetBy | undefined => {
    const entry = records.step(wanted);
    return entry ? { by: BY[entry.by], at: entry.at } : undefined;
  };
  const behind = (names: string[]): ParameterBehind[] =>
    [...new Set(names)].flatMap((name) => {
      const parameter = records.parameters.find((p) => p.name === name);
      if (!parameter) return [];
      const value = valueOf(name, records.parameters);
      const unit = value?.unit === 'mm' || value?.unit === 'deg' ? value.unit : '1';
      const own: ParameterBehind = {
        name,
        written: parameter.expression,
        ...(value ? { value_resolved: value.n, unit } : {}),
        set_by: setBy((entry) => entry.parameters.includes(name)),
      };
      return [own, ...behind(namesIn({ expr: parameter.expression }))];
    });

  if ('parameter' in question) {
    const [own, ...further] = behind([question.parameter]);
    if (!own) return refuse('parameter', `there is no parameter "${question.parameter}"`);
    const { written, value_resolved, unit, set_by } = own;
    return answer({ written, value_resolved, unit, set_by, parameters: further });
  }
  const part = records.parts.find((p) => p.id === question.part);
  if (!part) return refuse('part', `there is no part "${question.part}"`);
  const target = part.made_for?.target;
  const made_for = target ? [target.printer.name, `${target.nozzle_mm} mm nozzle`, target.material.name, target.plate.name].join(' · ') : undefined;
  if ('check' in question) {
    const check: CheckName = question.check;
    const numbers = RECORDED.find(({ asked }) => asked.check === check)?.answer.numbers;
    return numbers ? answer({ numbers, made_for }, [part.id]) : refuse('check', `${check} has no limit for "${part.id}"`);
  }
  const feature = part.features.find((f) => f.id === question.feature);
  if (!feature) return refuse('feature', `part "${part.id}" has no feature "${question.feature}"`);
  const { field } = question;
  const given = field === undefined ? undefined : at(feature.inputs, field);
  const point = records.points(part).find((p) => p.feature === feature.id);
  const all = field === undefined || ['kind', 'size', 'fit'].includes(field);
  const numbers = numbersOf(point).filter((number) => all || number.name === field);
  if (given === undefined && field !== undefined && numbers.length === 0) return refuse('field', `${feature.id} has no value at ${field}`);
  const names = namesIn(given);
  const measure: Explanation = {
    written: typeof given === 'number' ? `${given}${/_mm$/.test(field ?? '') ? ' mm' : ''}` : typeof given === 'string' ? given : undefined,
    parameters: behind(names),
    set_by: setBy((entry) => entry.parts.some((t) => t.part === part.id && (t.features.length === 0 || t.features.includes(feature.id)))),
  };
  if (given && typeof given === 'object' && 'expr' in given) {
    const value = valueOf('value', [...records.parameters, { name: 'value', expression: String(given.expr), value: null, error: null, used_by: NOBODY }]);
    Object.assign(measure, { written: given.expr, value_resolved: value?.n, unit: 'mm' });
  }
  if (feature.intent) measure.reason = { text: feature.intent.text, by: feature.intent.author, at: feature.intent.at };
  if (numbers.length > 0 && point) {
    const recorded = recordedRule('heat_insert')!;
    const table = records.table(part);
    const [row] = recorded.fits ?? [];
    const standIn = table?.not_measured.hole_shrink;
    const open = standIn === 'peg_room' || standIn === 'default';
    Object.assign(measure, {
      numbers,
      rule: 'heat_insert',
      standard_part: point.size === 'M3' ? recorded.standard_part : point.size,
      made_for,
      fits: row && table ? [{ ...row, table_mm: table.hole_shrink_mm, per_side_mm: Math.round(shrinkAt(table, point.bare) * 1000) / 1000, at_mm: point.bare, not_measured: standIn }] : [],
      fit_source: point.own ? 'fit_report:' : records.fitSource(part, ['hole_shrink']),
      calibrated: (target?.calibrated ?? false) && !open,
      corrected: point.own || undefined,
    });
  }
  return answer(measure, [part.id]);
}

const NOBODY: ParameterView['used_by'] = { features: [], parameters: [], elements: [], places: [] };

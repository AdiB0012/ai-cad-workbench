// Reads a tool's input schema for the right-click menu (F-120) and the
// Design tool bar: whether a value holds for it, what its rules ask, and
// which kind of field each property is. The menu and its forms are built
// from the schemas the core lists, so a tool added to the registry needs no
// code here. The tool itself checks every call again (Appendix A, 2.1).

/** A JSON schema, with its definitions in place as `tools_list` gives them. */
export type Schema = { readonly [keyword: string]: unknown };

/** The keywords {@link holds} checks, and the ones that say nothing about a value. */
export const KEYWORDS = {
  checked: [
    'type', 'const', 'enum', 'pattern', 'minLength', 'maxLength', 'minimum', 'maximum', 'exclusiveMinimum',
    'items', 'minItems', 'maxItems', 'properties', 'required', 'additionalProperties', 'minProperties',
    'maxProperties', 'oneOf', 'anyOf', 'allOf', 'not', 'if', 'then', 'else',
  ],
  silent: ['description', 'format'],
} as const;

function isObject(value: unknown): value is Record<string, unknown> {
  return typeof value === 'object' && value !== null && !Array.isArray(value);
}

function schemas(value: unknown): Schema[] {
  return Array.isArray(value) ? value.filter(isObject) : [];
}

function hasType(value: unknown, type: unknown): boolean {
  switch (type) {
    case 'object':
      return isObject(value);
    case 'array':
      return Array.isArray(value);
    case 'integer':
      return Number.isInteger(value);
    case 'null':
      return value === null;
    default:
      return typeof value === type;
  }
}

/** Whether `value` holds for `schema`, by the keywords the tool catalogue uses (`KEYWORDS`). */
export function holds(schema: Schema, value: unknown): boolean {
  const count = (keyword: string) => schema[keyword] as number | undefined;
  if (schema.type !== undefined) {
    const types = Array.isArray(schema.type) ? schema.type : [schema.type];
    if (!types.some((type) => hasType(value, type))) return false;
  }
  if ('const' in schema && value !== schema.const) return false;
  if (Array.isArray(schema.enum) && !schema.enum.includes(value)) return false;
  if (typeof value === 'string') {
    const length = [...value].length;
    if (length < (count('minLength') ?? 0) || length > (count('maxLength') ?? Infinity)) return false;
    if (typeof schema.pattern === 'string' && !new RegExp(schema.pattern, 'u').test(value)) return false;
  }
  if (typeof value === 'number') {
    if (value < (count('minimum') ?? -Infinity) || value > (count('maximum') ?? Infinity)) return false;
    if (value <= (count('exclusiveMinimum') ?? -Infinity)) return false;
  }
  if (Array.isArray(value)) {
    if (value.length < (count('minItems') ?? 0) || value.length > (count('maxItems') ?? Infinity)) return false;
    const { items } = schema;
    if (isObject(items) && !value.every((item) => holds(items, item))) return false;
  }
  if (isObject(value)) {
    const fields = Object.keys(value);
    if (fields.length < (count('minProperties') ?? 0) || fields.length > (count('maxProperties') ?? Infinity)) return false;
    if (Array.isArray(schema.required) && !schema.required.every((field) => String(field) in value)) return false;
    const known = isObject(schema.properties) ? schema.properties : {};
    for (const field of fields) {
      const own = known[field];
      if (isObject(own) ? !holds(own, value[field]) : schema.additionalProperties === false) return false;
    }
  }
  if (Array.isArray(schema.oneOf) && schemas(schema.oneOf).filter((one) => holds(one, value)).length !== 1) return false;
  if (Array.isArray(schema.anyOf) && !schemas(schema.anyOf).some((any) => holds(any, value))) return false;
  if (!schemas(schema.allOf).every((all) => holds(all, value))) return false;
  if (isObject(schema.not) && holds(schema.not, value)) return false;
  if (isObject(schema.if)) {
    const branch = holds(schema.if, value) ? schema.then : schema.else;
    if (isObject(branch) && !holds(branch, value)) return false;
  }
  return true;
}

/** What a tool's schema asks of its fields: which it needs, which it does not take, and the words a rule leaves a field. */
export interface Rules {
  required: string[];
  refused: string[];
  words: Record<string, string[]>;
}

function named(value: unknown): string[] {
  return Array.isArray(value) ? value.map(String) : [];
}

/**
 * What `schema` asks of its fields while the input is `input`: its own
 * `required`, and what the `if`, `then` and `else` rules beside it add for
 * this input. A hole of kind `plain` needs a diameter and takes no size, for
 * example, and every other kind the other way round. A screw takes the styles
 * of its head, and a nut others.
 */
export function rulesOf(schema: Schema, input: Record<string, unknown>): Rules {
  const required = new Set(named(schema.required));
  const refused = new Set<string>();
  const words: Record<string, string[]> = {};
  for (const rule of [schema, ...schemas(schema.allOf)]) {
    if (!isObject(rule.if)) continue;
    const branch = holds(rule.if, input) ? rule.then : rule.else;
    if (!isObject(branch)) continue;
    named(branch.required).forEach((field) => required.add(field));
    const not = isObject(branch.not) ? named(branch.not.required) : [];
    // "Not these together" refuses a field only where it names one.
    if (not.length === 1) refused.add(not[0]!);
    for (const [field, own] of Object.entries(propertiesOf(branch))) {
      // A switch that has to stay off, as the bridge of a tapped hole does.
      if (isObject(own) && own.const === false) refused.add(field);
      const left = isObject(own) ? wordsOf(own) : null;
      if (left) words[field] = left.filter((word) => words[field]?.includes(word) ?? true);
    }
  }
  return { required: [...required], refused: [...refused], words };
}

/** The fields the schema's rules ask about: their value decides which others the tool takes. */
export function deciding(schema: Schema): string[] {
  return [schema, ...schemas(schema.allOf)].flatMap((rule) =>
    isObject(rule.if) && isObject(rule.if.properties) ? Object.keys(rule.if.properties) : [],
  );
}

/** How a form asks for a field. */
export type FieldKind =
  /** A number in the field's unit or an expression, or one of `words`, such as `through`. */
  | { kind: 'quantity'; words: string[] }
  /** One of a few words. */
  | { kind: 'choice'; options: string[] }
  | { kind: 'switch' }
  /** A word the user types, such as a screw size. */
  | { kind: 'text' }
  /** A sketch of the part, by its id. */
  | { kind: 'sketch' }
  /** Features of the part, by their ids. */
  | { kind: 'features' }
  /** A bought component of the library, by its id (F-404). */
  | { kind: 'component' }
  /** An interface between parts, by its name (F-118). */
  | { kind: 'interface' }
  /** Positions in the frame of the selected face, each as X and Y, or with `component` the points of a component in the part, such as its mounting holes. */
  | { kind: 'position'; component: boolean }
  /** The one position of a tool that takes no list of them, such as a text's, as X and Y. */
  | { kind: 'point' }
  /** Two or more sketches of the part, by their ids, in the order the user picks them. */
  | { kind: 'sketches' }
  /** Faces or edges the user picks in the view while the form is open, `many` at once. */
  | { kind: 'pick'; takes: Picked; many: boolean }
  /** A base axis or plane by its word, which the tool takes as `key`, or an edge or a face picked in the view. */
  | { kind: 'base'; key: string; words: string[]; takes: Picked };

/** What a click in the view picks for a form. */
export type Picked = 'face' | 'edge';

/** Fields that name a sketch of the part (Appendix B, 4). Their schema only says it is an id. */
const SKETCH_FIELDS = ['profile', 'path'];

/** The schemas `schema` chooses from: its `oneOf`, also one inside another, or itself. */
function options(schema: Schema): Schema[] {
  return Array.isArray(schema.oneOf) ? schemas(schema.oneOf).flatMap(options) : [schema];
}

function propertiesOf(schema: unknown): Record<string, unknown> {
  return isObject(schema) && isObject(schema.properties) ? schema.properties : {};
}

/** Whether `schema` names one of `fields` in what it takes, by itself or in a list. An object of any fields names none. */
export function namesField(schema: Schema, fields: string[]): boolean {
  return options(schema).some(
    (way) => fields.some((field) => field in propertiesOf(way)) || (isObject(way.items) && namesField(way.items, fields)),
  );
}

/** The words `schema` takes, when it takes nothing else. */
function wordsOf(schema: Schema): string[] | null {
  const words = 'const' in schema ? [schema.const] : schema.enum;
  // An optional choice also lists null; the form leaves the field out instead.
  return Array.isArray(words) ? words.filter((word) => typeof word === 'string') : null;
}

/** The fields of a tool or a group, such as a pattern's `linear`: its own, and those of the schemas it chooses from. */
export function fieldsWithin(schema: Schema): Record<string, Schema> {
  return Object.assign({}, propertiesOf(schema), ...options(schema).map(propertiesOf)) as Record<string, Schema>;
}

/** The way `schema` takes an object that holds `field`, such as an axis along an `edge`. */
export function wayWith(schema: Schema, field: string): Schema | undefined {
  return options(schema).find((way) => field in propertiesOf(way));
}

/**
 * How a form that stays open beside the view asks for a field that takes a
 * face or an edge: for a pick, or for a base plane or axis too where the
 * field takes one. `null` when it takes neither.
 */
export function pickKind(schema: Schema): Extract<FieldKind, { kind: 'pick' | 'base' }> | null {
  const takes = (['edge', 'face'] as const).find((what) => namesField(schema, [what]));
  if (takes === undefined) {
    return null;
  }
  for (const way of options(schema)) {
    for (const [key, own] of Object.entries(propertiesOf(way))) {
      const words = key !== takes && isObject(own) && ['axis', 'plane'].includes(key) ? wordsOf(own) : null;
      if (words && words.length > 0) return { kind: 'base', key, words, takes };
    }
  }
  return { kind: 'pick', takes, many: options(schema).some((way) => way.type === 'array') };
}

/** How a form asks for the field `name`, or `null` when a short form cannot. */
export function fieldKind(name: string, schema: Schema): FieldKind | null {
  const ways = options(schema);
  const words = ways.flatMap((way) => wordsOf(way) ?? []);
  const others = ways.filter((way) => wordsOf(way) === null);
  const isNumber = (way: Schema) => way.type === 'number' || way.type === 'integer';
  const isExpression = (way: Schema) => Object.keys(propertiesOf(way)).join() === 'expr';
  if (others.length === 0) {
    return words.length > 0 ? { kind: 'choice', options: words } : null;
  }
  if (others.some(isNumber) && others.every((way) => isNumber(way) || isExpression(way))) {
    return { kind: 'quantity', words };
  }
  if (ways.some((way) => way.type === 'array' && Object.keys(propertiesOf(way.items)).sort().join() === 'at_mm,id')) {
    return { kind: 'position', component: ways.some((way) => 'component' in propertiesOf(way)) };
  }
  // A tool with two such fields, such as a dovetail's run from one point to
  // another, asks for more than a position.
  if (name === 'at_mm' && ways.every((way) => way.type === 'array' && way.minItems === 2 && way.maxItems === 2)) {
    return { kind: 'point' };
  }
  if (ways.length !== 1) {
    return null;
  }
  if (schema.type === 'boolean') {
    return { kind: 'switch' };
  }
  if (schema.type === 'array' && name === 'features') {
    return { kind: 'features' };
  }
  if (schema.type === 'array' && name === 'profiles') {
    return { kind: 'sketches' };
  }
  if (schema.type === 'string' && (name === 'component' || name === 'interface')) {
    return { kind: name };
  }
  if (schema.type === 'string') {
    return SKETCH_FIELDS.includes(name) ? { kind: 'sketch' } : { kind: 'text' };
  }
  return null;
}

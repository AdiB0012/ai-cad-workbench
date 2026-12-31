// What the command palette finds (spec section 7): the model's parts,
// features and parameters by name or id, and the library's components,
// beside the actions (NF-20). Picking one goes to it: a part is selected and
// the view turns to it, a feature and a parameter get the focus in the
// project tree, and a component opens in the library (F-400).
import type { Actions } from './actions';
import { categoryOf, nameOf } from './component-list';
import type { CoreState } from './core-state.svelte';
import type { MessageKey } from './i18n/index.svelte';
import { readable } from './names.svelte';
import { fold, paletteEntries, spellings, type PaletteEntry } from './palette';
import { openPart } from './project-tree';
import type { View } from './view.svelte';

/** Where picking a found thing leads. */
export type Place = { part: string; feature?: string } | { parameter: string } | { component: string };

/** A part, feature, parameter or component in the palette's list. */
export interface FoundEntry extends PaletteEntry {
  /** What it is, such as "extrude in Floor". */
  note: string;
  place: Place;
  /** The id, for a part or a feature whose name does not say it (D-03). */
  alias?: string;
  /** The action that does the same, which the list then leaves out. */
  twin?: string;
}

export interface SearchResult {
  entries: (PaletteEntry | FoundEntry)[];
  /** How many more parts, features and parameters match than the list shows. */
  more: number;
}

type Translate = (key: MessageKey, params?: Record<string, string>) => string;
type Model = Pick<CoreState, 'parts' | 'parameters' | 'components'>;

/** The most parts, features and parameters the list shows: a letter may match hundreds. */
export const MOST_FOUND = 50;

/** Names as people type them: "front wing" finds `front_wing`. */
const spoken = (text: string, folded = fold) => folded(text).replace(/_/g, ' ');

/** What a found part or feature is, with its id where its name does not read so. */
const about = (what: string, name: string, id: string) => (readable(id) === name ? what : `${what} · ${id}`);

/** Everything in the model and the library that has a name, parts first. */
function named(model: Model, t: Translate): FoundEntry[] {
  return [
    ...model.parts.map(({ id, name }) => ({
      id: `find.part.${id}`,
      title: name,
      alias: id,
      note: about(t('palette.part'), name, id),
      enabled: true,
      place: { part: id },
      twin: `selection.part.${id}`,
    })),
    // A mirrored part has its original's features, which are found there (F-101).
    ...model.parts.filter(({ follows }) => follows === undefined).flatMap((part) =>
      part.features.map(({ id, name, kind }) => ({
        id: `find.feature.${part.id}.${id}`,
        title: name,
        alias: id,
        note: about(t('palette.feature', { kind, part: part.name }), name, id),
        enabled: true,
        place: { part: part.id, feature: id },
      })),
    ),
    ...model.parameters.map(({ name, value, expression }) => ({
      id: `find.parameter.${name}`,
      title: name,
      note: t('palette.parameter', { value: value ?? expression }),
      enabled: true,
      place: { parameter: name },
    })),
    ...model.components.components.map((component) => ({
      id: `find.component.${component.id}`,
      title: nameOf(component),
      note: t('palette.component', { category: t(`components.category.${categoryOf(component)}`) }),
      enabled: true,
      place: { component: component.id },
    })),
  ];
}

/**
 * What the palette lists for `query`, best first: the model's own names and
 * ids that read exactly so, then what starts with the query, then the other names and
 * the other actions that hold its words, then features found through their
 * kind or part, and last the actions that cannot run now. An action that
 * starts with a name from the model, as German ones do, comes after the
 * thing itself. Without a query it lists the actions alone.
 */
export function searchEntries(actions: Actions, model: Model, query: string, t: Translate, locale: string): SearchResult {
  const matching = paletteEntries(actions, query, t, locale);
  const words = spoken(query).split(/\s+/).filter(Boolean);
  if (words.length === 0) return { entries: matching, more: 0 };
  const start = words.join(' ');

  /** How well a name or an id fits: 0 exactly, 1 its start, 2 it holds the words, 3 only with its kind or part. */
  const rank = (entry: FoundEntry): number | null => {
    const names = [spoken(entry.title), ...(entry.alias === undefined ? [] : [spoken(entry.alias)])];
    if (names.includes(start)) return 0;
    if (names.some((name) => name.startsWith(start))) return 1;
    const holding = [entry.title, entry.alias ?? ''].map((name) => spoken(name, spellings));
    if (holding.some((name) => words.every((w) => name.includes(w)))) return 2;
    const all = `${holding.join(' ')} ${spoken(entry.note, spellings)}`;
    return words.every((w) => all.includes(w)) ? 3 : null;
  };
  const found = named(model, t)
    .map((entry, at) => ({ entry, at, rank: rank(entry) }))
    .filter((f): f is typeof f & { rank: number } => f.rank !== null)
    .sort((a, b) => a.rank - b.rank || a.at - b.at);
  const shown = found.slice(0, MOST_FOUND);
  const ranked = (n: number) => shown.filter((f) => f.rank === n).map((f) => f.entry);

  const twins = new Set(shown.map((f) => f.entry.twin));
  const listed = matching.filter((action) => !twins.has(action.id));
  const begins = ({ id, enabled }: PaletteEntry) => {
    const action = actions.get(id);
    return enabled && fold(t((action.title ?? action.label)())).startsWith(start);
  };
  return {
    entries: [
      ...ranked(0),
      ...listed.filter(begins),
      ...ranked(1),
      ...ranked(2),
      ...listed.filter((action) => action.enabled && !begins(action)),
      ...ranked(3),
      ...listed.filter((action) => !action.enabled),
    ],
    more: found.length - shown.length,
  };
}

/** Goes to what the user picked: selects it and brings it into view. */
export function goTo(core: CoreState, view: View, place: Place): void {
  if ('parameter' in place) {
    view.show({ parameter: place.parameter });
    return;
  }
  if ('component' in place) {
    view.openLibrary(place.component);
    return;
  }
  const { part, feature } = place;
  if (feature === undefined) {
    void core.selectTarget({ part: { part } }, false);
  } else {
    openPart(core, view, part);
    core.select(part, feature);
    view.show({ part, feature });
  }
  view.frame(part, null);
}

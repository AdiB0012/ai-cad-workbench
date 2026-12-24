// The actions of Assemble mode (F-111, F-117): add an element to the
// skeleton, place a part, and open the form of each element, place and
// parameter the layout hangs on. The palette lists them in every mode, and
// each one switches to Assemble mode (NF-20).
import type { Actions } from './actions';
import { layoutParameters, unplaced } from './assembly';
import type { CoreState } from './core-state.svelte';
import type { LayoutForm, View } from './view.svelte';
import { partName, placeName } from './names.svelte';

/** Whether `form` is the one open. */
function isOpen(view: View, form: LayoutForm): boolean {
  const now = view.layoutForm;
  if (now?.kind !== form.kind) return false;
  if (form.kind === 'place') return now.kind === 'place' && now.place === form.place && now.part === form.part;
  return now.kind !== 'place' && now.name === form.name;
}

/** Registers the tool bar's two actions, which make something new. */
export function registerLayoutActions(actions: Actions, core: CoreState, view: View): void {
  const ready = () => core.project !== null && core.recovery === null;
  actions.register({
    id: 'layout.addElement',
    label: () => 'layout.addElement',
    title: () => 'layout.addElementTitle',
    enabled: ready,
    pressed: () => isOpen(view, { kind: 'element', name: null }),
    run: () => view.openLayout({ kind: 'element', name: null }),
  });
  actions.register({
    id: 'layout.addPlace',
    label: () => 'layout.addPlace',
    title: () => 'layout.addPlaceTitle',
    enabled: () => ready() && core.parts.length > 0,
    run: () => view.openLayout({ kind: 'place', place: null, part: null, face: null }),
  });
}

/** Registers the row of each element, place, part without a place and parameter of the layout. */
export function registerLayoutRows(actions: Actions, core: CoreState, view: View): () => void {
  const row = (id: string, label: 'layout.elementTitle' | 'layout.parameter' | 'layout.place' | 'layout.placePart', name: string, form: LayoutForm) =>
    actions.register({
      id,
      label: () => label,
      params: () => ({ name }),
      pressed: () => isOpen(view, form),
      // A second click on a row closes its form.
      run: () => (view.mode === 'assemble' && isOpen(view, form) ? (view.layoutForm = null) : view.openLayout(form)),
    });
  const removes = [
    ...layoutParameters(core.parameters, core.skeleton, core.places).map(({ name }) =>
      row(`layout.parameter.${name}`, 'layout.parameter', name, { kind: 'parameter', name }),
    ),
    ...core.skeleton.map(({ name }) => row(`layout.element.${name}`, 'layout.elementTitle', name, { kind: 'element', name })),
    ...core.places.map(({ place, part }) => row(`layout.place.${place}`, 'layout.place', placeName(place, part), { kind: 'place', place, part, face: null })),
    ...unplaced(core.parts, core.places).map(({ id }) =>
      row(`layout.part.${id}`, 'layout.placePart', partName(id), { kind: 'place', place: null, part: id, face: null }),
    ),
  ];
  return () => removes.forEach((remove) => remove());
}

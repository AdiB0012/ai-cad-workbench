// The actions of Assemble mode (F-111, F-117, F-118): the buttons of its tool
// bar, the tabs of its panel on the right, and the form of each element,
// interface, joint, place and parameter the layout hangs on. The palette lists them
// in every mode, and each one switches to Assemble mode (NF-20), but for the
// guides, which are grey elsewhere since only that mode draws them.
import type { Actions } from './actions';
import { ASSEMBLY, layoutParameters, unplaced } from './assembly';
import type { CoreState } from './core-state.svelte';
import { t, type MessageKey } from './i18n/index.svelte';
import { asText } from './menu/imports';
import { partName, placeName } from './names.svelte';
import { wayShown } from './on-the-way';
import type { LayoutForm, View } from './view.svelte';
import { piecesOf, standsOf } from './viewport/stands';

/** Whether `form` is the one open. */
function isOpen(view: View, form: LayoutForm): boolean {
  const now = view.layoutForm;
  if (now?.kind !== form.kind) return false;
  if (form.kind === 'scale' || now.kind === 'scale') return true;
  if (form.kind === 'place') return now.kind === 'place' && now.place === form.place && now.part === form.part;
  return now.kind !== 'place' && now.name === form.name;
}

/** Why the parts cannot come apart in the view now, or `null` when they can (F-109). */
export function whyNotApart(core: CoreState, view: View): MessageKey | null {
  // A change that waits shows against the model as it stands.
  if (core.waits !== null) return core.waits;
  const pieces = piecesOf(standsOf('assemble', core.meshes, core.places).filter((stand) => !view.hidden.has(stand.part)));
  return pieces.length > 1 ? null : 'layout.explodeWhy';
}

/** Registers the tool bar's buttons and the tabs of the panel on the right. */
export function registerLayoutActions(actions: Actions, core: CoreState, view: View): void {
  const ready = () => core.project !== null && core.recovery === null;
  /** There is something to place: a part, or a component of the library that comes by itself (F-404). */
  const placeable = () => core.parts.length > 0 || core.components.components.some((c) => c.spec !== null);
  const noProject = (): MessageKey | null => (core.project ? null : 'bar.noProject');
  actions.register({
    id: 'layout.addElement',
    label: () => 'layout.addElement',
    title: () => 'layout.addElementTitle',
    enabled: ready,
    why: noProject,
    pressed: () => isOpen(view, { kind: 'element', name: null }),
    run: () => {
      // A thing that waits for something to stand on comes back to its form.
      const now = view.layoutForm;
      const waits = now?.kind === 'place' && now.place === null && core.skeleton.length === 0;
      view.openLayout({ kind: 'element', name: null, ...(waits ? { then: { ...now } } : {}) });
    },
  });
  /** Why the guides cannot be switched now: none would show or go. */
  const noGuides = (): MessageKey | null => {
    if (core.project === null) return 'bar.noProject';
    if (view.mode !== 'assemble') return 'layout.guidesMode';
    if (core.skeleton.length === 0) return 'layout.noSkeleton';
    return view.apart === null ? null : 'layout.guidesApart';
  };
  actions.register({
    id: 'layout.guides',
    label: () => 'layout.guides',
    title: () => 'layout.guidesTitle',
    shortcut: 'G',
    enabled: () => ready() && noGuides() === null,
    why: noGuides,
    pressed: () => view.guides,
    run: () => (view.guides = !view.guides),
  });
  actions.register({
    id: 'layout.scale',
    label: () => 'scale.action',
    title: () => 'scale.actionTitle',
    params: () => ({ one_to: asText(core.imports.one_to) }),
    enabled: ready,
    why: noProject,
    pressed: () => isOpen(view, { kind: 'scale' }),
    // A second click on it closes the form.
    run: () => (view.mode === 'assemble' && isOpen(view, { kind: 'scale' }) ? (view.layoutForm = null) : view.openLayout({ kind: 'scale' })),
  });
  actions.register({
    id: 'layout.addPlace',
    label: () => 'layout.addPlace',
    title: () => 'layout.addPlaceTitle',
    enabled: () => ready() && placeable(),
    why: () => noProject() ?? (placeable() ? null : 'prep.whyNoPart'),
    run: () => view.openLayout({ kind: 'place', place: null, part: null, face: null }),
  });
  // Every part where it stands, as one file for a program that makes
  // pictures (F-703). The panel says below its sections how it went.
  const placed = (): MessageKey | null => noProject() ?? (core.places.length > 0 ? null : 'layout.exportWhy');
  actions.register({
    id: 'layout.export',
    label: () => 'layout.export',
    title: () => 'layout.exportTitle',
    enabled: () => ready() && core.exporting === null && placed() === null,
    why: () => placed() ?? (core.exporting === null ? null : 'bar.exporting'),
    run: () => {
      view.planOpen = false;
      view.mode = 'assemble';
      view.expand('project');
      void core.exportAssembly(t('layout.export'));
    },
  });
  actions.register({
    id: `export.show.${ASSEMBLY}`,
    label: () => 'export.show',
    title: () => 'layout.exportShow',
    palette: false,
    enabled: () => core.exportedFile(ASSEMBLY) !== null,
    run: () => {
      const file = core.exportedFile(ASSEMBLY);
      if (file !== null) void core.showExport(file);
    },
  });
  actions.register({
    id: 'layout.interface',
    label: () => 'layout.interface',
    title: () => 'layout.interfaceTitle',
    enabled: ready,
    why: noProject,
    pressed: () => isOpen(view, { kind: 'interface', name: null }),
    run: () => view.openLayout({ kind: 'interface', name: null }),
  });
  actions.register({
    id: 'layout.joint',
    label: () => 'layout.joint',
    title: () => 'moving.jointTitle',
    enabled: () => ready() && core.places.length > 0,
    why: () => noProject() ?? (core.places.length > 0 ? null : 'moving.noPlace'),
    pressed: () => isOpen(view, { kind: 'joint', name: null }),
    run: () => view.openLayout({ kind: 'joint', name: null }),
  });
  actions.register({
    id: 'layout.steering',
    label: () => 'steering.add',
    title: () => 'steering.addTitle',
    enabled: ready,
    why: noProject,
    pressed: () => isOpen(view, { kind: 'steering', name: null }),
    run: () => view.openLayout({ kind: 'steering', name: null }),
  });
  actions.register({
    id: 'layout.jointsBack',
    label: () => 'moving.back',
    title: () => 'moving.backTitle',
    enabled: () => view.moved.length > 0,
    why: () => 'moving.backWhy',
    run: () => {
      // What two parts do on the way shows only with the joints there.
      if (wayShown(core, view)) view.clash = null;
      view.moved = [];
    },
  });
  actions.register({
    id: 'layout.interference',
    label: () => 'layout.interference',
    title: () => 'layout.interferenceTitle',
    // The core compares the parts by itself: the button shows what it found.
    enabled: () => ready() && core.collisions.state !== 'nothing',
    why: () => noProject() ?? 'layout.interferenceWhy',
    run: () => {
      view.mode = 'assemble';
      view.show('collisions');
    },
  });
  actions.register({
    id: 'layout.rules',
    label: () => 'layouts.showRules',
    enabled: () => core.layout !== null,
    why: () => noProject() ?? 'layouts.none',
    run: () => view.show('rules'),
  });
  actions.register({
    id: 'clash.done',
    label: () => 'clash.done',
    title: () => 'clash.doneTitle',
    // The button that shows a collision ends it too, and the palette has that one.
    palette: false,
    run: () => {
      if (wayShown(core, view)) view.moved = [];
      view.clash = null;
    },
  });
  actions.register({
    id: 'layout.explode',
    label: () => 'layout.explode',
    title: () => 'layout.explodeTitle',
    // It also ends the exploded view, whatever is left in view.
    enabled: () => ready() && (view.apart !== null || whyNotApart(core, view) === null),
    why: () => noProject() ?? whyNotApart(core, view),
    pressed: () => view.apart !== null,
    run: () => {
      view.mode = 'assemble';
      view.clash = null;
      view.moved = [];
      view.apart = view.apart === null ? 1 : null;
    },
  });
  actions.register({
    id: 'layout.together',
    label: () => 'layout.together',
    title: () => 'layout.togetherTitle',
    // The palette has the button of the tool bar, which does the same.
    palette: false,
    run: () => (view.apart = null),
  });

  actions.register({
    id: 'layout.showInspector',
    label: () => 'inspector.title',
    title: () => 'inspector.show',
    enabled: () => core.project !== null,
    pressed: () => view.showsInspector,
    run: () => view.showInspector(),
  });
  actions.register({
    id: 'layout.showAssistant',
    // Behind the inspector, the tab says that the assistant waits for the user.
    label: () => (view.showsInspector && core.chat.waiting !== null ? 'prep.tab.assistantWaits' : 'panel.assistant'),
    palette: false,
    pressed: () => !view.showsInspector,
    run: () => view.showAssistant(),
  });
}

/** Registers the row of each element, interface, joint, steering, place, part without a place and parameter of the layout. */
export function registerLayoutRows(actions: Actions, core: CoreState, view: View): () => void {
  const row = (id: string, label: 'layout.elementTitle' | 'layout.interfaceRow' | 'moving.row' | 'steering.row' | 'layout.parameter' | 'layout.place' | 'layout.placePart', name: string, form: LayoutForm) =>
    actions.register({
      id,
      label: () => label,
      params: () => ({ name }),
      pressed: () => isOpen(view, form),
      // A second click on a row closes its form.
      run: () => (view.mode === 'assemble' && isOpen(view, form) ? (view.layoutForm = null) : view.openLayout(form)),
    });
  const removes = [
    ...layoutParameters(core).map(({ name }) =>
      row(`layout.parameter.${name}`, 'layout.parameter', name, { kind: 'parameter', name }),
    ),
    ...core.skeleton.map(({ name }) => row(`layout.element.${name}`, 'layout.elementTitle', name, { kind: 'element', name })),
    ...core.interfaces.map(({ name }) => row(`layout.interface.${name}`, 'layout.interfaceRow', name, { kind: 'interface', name })),
    ...core.joints.map(({ joint }) => row(`layout.joint.${joint}`, 'moving.row', joint, { kind: 'joint', name: joint })),
    ...core.steering.map(({ name }) => row(`layout.steering.${name}`, 'steering.row', name, { kind: 'steering', name })),
    ...core.places.map(({ place, part }) => row(`layout.place.${place}`, 'layout.place', placeName(place, part), { kind: 'place', place, part, face: null })),
    ...unplaced(core.parts, core.places).map(({ id }) =>
      row(`layout.part.${id}`, 'layout.placePart', partName(id), { kind: 'place', place: null, part: id, face: null }),
    ),
  ];
  return () => removes.forEach((remove) => remove());
}

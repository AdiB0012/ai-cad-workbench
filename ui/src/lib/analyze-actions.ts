// The actions of Analyze mode (F-600): the buttons of its tool bar, the
// tabs of its panel on the right, and the row of each part. The palette
// lists them in every mode, and each one switches to Analyze mode (NF-20).
// None of them changes the model, and none needs a connected model. What
// Balance lets the user change is in its own panel (F-406).
import type { Actions } from './actions';
import { comparedNow, comparedWith, openTool, reviewable, reviews, subjectOf, supportFor, toolNow } from './analyze';
import type { CoreState } from './core-state.svelte';
import type { MessageKey } from './i18n/index.svelte';
import { partName } from './names.svelte';
import { ANALYZE_TOOLS, type AnalyzeTool, type View } from './view.svelte';

/** Why `tool` has nothing to show, or `null` when it has. */
function whyNot(core: CoreState, tool: AnalyzeTool): MessageKey | null {
  if (!core.project || core.parts.length === 0) return 'analyze.whyNoPart';
  if (tool === 'compare' && core.parts.length < 2 && reviewable(core).length === 0) return 'analyze.whyOnePart';
  return null;
}

/** Registers the tool bar's buttons, the tabs of the panel on the right and what the results offer. */
export function registerAnalyzeActions(actions: Actions, core: CoreState, view: View): void {
  const tool = (id: AnalyzeTool) =>
    actions.register({
      id: `analyze.${id}`,
      label: () => `analyze.${id}`,
      title: () => `analyze.${id}Title`,
      enabled: () => whyNot(core, id) === null && core.recovery === null,
      why: () => whyNot(core, id),
      pressed: () => view.mode === 'analyze' && toolNow(core, view) === id,
      run: () => openTool(core, view, id),
    });
  ANALYZE_TOOLS.forEach(tool);
  // How a part holds under load is to come: its button says so.
  actions.register({
    id: 'analyze.strength',
    label: () => 'analyze.strength',
    enabled: () => false,
    why: () => 'analyze.strengthLater',
    run: () => {},
  });

  // Nothing selected is all parts, so this lets go of what is.
  actions.register({
    id: 'analyze.all',
    label: () => 'analyze.all',
    title: () => 'analyze.allTitle',
    enabled: () => core.parts.length > 1,
    why: () => 'analyze.whyOnePart',
    pressed: () => view.mode === 'analyze' && subjectOf(core, view)?.kind === 'all',
    run: () => {
      if (toolNow(core, view) === 'compare') openTool(core, view, 'mass');
      view.mode = 'analyze';
      core.dropPick();
      if (core.selectedRefs.length > 0) void core.clearSelection();
    },
  });

  // Compare shows two parts, or the change that waits.
  actions.register({
    id: 'analyze.twoParts',
    label: () => 'analyze.twoParts',
    title: () => 'analyze.twoPartsTitle',
    palette: false,
    enabled: () => core.parts.length > 1,
    why: () => 'analyze.whyOnePart',
    pressed: () => !reviews(core, view),
    run: () => {
      view.analyzeTool = 'compare';
      view.reviewing = false;
    },
  });
  actions.register({
    id: 'analyze.review',
    label: () => 'analyze.review',
    title: () => 'analyze.reviewTitle',
    enabled: () => reviewable(core).length > 0,
    why: () => 'analyze.whyNoChange',
    pressed: () => reviews(core, view),
    run: () => openTool(core, view, 'compare'),
  });
  actions.register({
    id: 'analyze.openCheck',
    label: () => 'analyze.openCheck',
    title: () => 'analyze.openCheckTitle',
    palette: false,
    run: () => {
      const subject = subjectOf(core, view);
      if (subject?.kind !== 'part') return;
      // What needs support may be a hole or a bridge where no wall is too steep.
      const needs = supportFor(core.checks.find((c) => c.part === subject.part));
      view.show({ part: subject.part, check: needs?.[0]?.check ?? 'overhang' });
    },
  });

  actions.register({
    id: 'analyze.showResults',
    label: () => 'analyze.results',
    title: () => 'analyze.resultsTitle',
    enabled: () => core.project !== null,
    pressed: () => view.showsResults,
    run: () => view.showResults(),
  });
  actions.register({
    id: 'analyze.showAssistant',
    // Behind the results, the tab says that the assistant waits for the user.
    label: () => (view.showsResults && core.chat.waiting !== null ? 'prep.tab.assistantWaits' : 'panel.assistant'),
    palette: false,
    pressed: () => !view.showsResults,
    run: () => view.showAssistant(),
  });
}

/** Registers the row of each part, and returns what takes them out again. */
export function registerAnalyzeRows(actions: Actions, core: CoreState, view: View): () => void {
  const removes = core.parts.map(({ id }) =>
    actions.register({
      id: `analyze.part.${id}`,
      label: () => 'analyze.part',
      params: () => ({ part: partName(id) }),
      pressed: () => {
        const subject = view.mode === 'analyze' ? subjectOf(core, view) : null;
        if (subject?.kind === 'pair') return comparedNow(core, view).includes(id);
        return (subject?.kind === 'part' || subject?.kind === 'change') && subject.part === id;
      },
      run: () => {
        const compares = view.mode === 'analyze' && toolNow(core, view) === 'compare';
        view.mode = 'analyze';
        if (compares && reviews(core, view)) {
          // The parts the change leaves alone have nothing to compare.
          if (reviewable(core).some((change) => change.part === id)) view.reviewed = id;
        } else if (compares) {
          view.compared = comparedWith(comparedNow(core, view), id);
        } else {
          // Balance knows the whole car alone, so one part shows with its mass.
          if (view.analyzeTool === 'balance') openTool(core, view, 'mass');
          void core.selectTarget({ part: { part: id } }, false);
        }
      },
    }),
  );
  return () => removes.forEach((remove) => remove());
}

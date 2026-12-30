// Where a click on a blocker of a part's next step leads (F-906): a finding
// to its row in the issues panel and its faces, the checks without a result
// to the part's checks, as does a rebuild that stopped, since they say why;
// a part that does not rebuild to its fixes, a missing target to the picker,
// a print to its record, and a piece of a split part to that piece. A running rebuild leads nowhere: the user waits
// it out. The bottom panel's bar and the start page of a project both go this
// way, and a part that was hidden shows again (F-109).
import type { Actions } from './actions';
import { showFaces } from './checks';
import type { CoreState } from './core-state.svelte';
import type { BlockerEntry } from './next-step';
import type { View } from './view.svelte';

export function goToBlocker(tools: { actions: Actions; core: CoreState; view: View }, part: string, entry: BlockerEntry): void {
  const { actions, core, view } = tools;
  switch (entry.kind) {
    case 'fixes':
      view.setHidden([part], false);
      void core.searchFixes(part);
      break;
    case 'target':
      view.setHidden([part], false);
      if (actions.has(`target.choose.${part}`)) actions.run(`target.choose.${part}`);
      break;
    case 'finding': {
      const result = core.checks.find((c) => c.part === part)?.results.find((r) => r.check === entry.check);
      view.show({ part, check: result?.check ?? null });
      if (result?.faces?.length) void showFaces(core, view, part, result.faces);
      break;
    }
    case 'checks':
    case 'stopped':
      view.show({ part, check: null });
      break;
    case 'print':
      view.show({ part, print: entry.print });
      break;
    case 'piece':
      // Its own next step says what it still needs (F-803).
      view.setHidden([entry.part], false);
      void core.selectTarget({ part: { part: entry.part } }, false);
      break;
    case 'building':
      break;
  }
}

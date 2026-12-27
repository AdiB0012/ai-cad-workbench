// The programs from outside that work in the app, such as the user's own
// Claude Code (F-310, NF-15): the switch, the way to cut them off, and how
// the window names them.
import type { Actions } from './actions';
import type { ChatView, ClientView } from './core';
import type { CoreState } from './core-state.svelte';
import { locale } from './i18n/index.svelte';
import type { View } from './view.svelte';

/** The names of the programs that are connected, each once, as a list in the user's language. */
export function programNames(connected: ClientView[]): string {
  return new Intl.ListFormat(locale(), { type: 'conjunction' }).format(new Set(connected.map((client) => client.name)));
}

/** Whether what the user says now has somebody to answer it: the connected model, or a program that waits for them. */
export function answers(chat: ChatView): boolean {
  return chat.model !== null || chat.program !== null;
}

/** Registers the switch of the settings, the button that cuts every program off, and the one in the status bar. */
export function registerProgramActions(actions: Actions, state: CoreState, view: View): void {
  actions.register({
    id: 'programs.switch',
    label: () => 'programs.switch',
    title: () => 'programs.switchTitle',
    pressed: () => state.clients.on,
    run: () => void state.setOutsidePrograms(!state.clients.on),
  });
  actions.register({
    id: 'programs.cutOff',
    label: () => 'programs.cutOff',
    title: () => 'programs.cutOffTitle',
    enabled: () => state.clients.connected.length > 0,
    run: () => void state.setOutsidePrograms(false),
  });
  actions.register({
    id: 'status.programs',
    label: () => (state.clients.connected.length === 1 ? 'status.programs.one' : 'status.programs.some'),
    title: () => 'status.programsTitle',
    params: () => ({ program: state.clients.connected[0]?.name ?? '', count: String(state.clients.connected.length), programs: programNames(state.clients.connected) }),
    palette: false,
    enabled: () => state.clients.connected.length > 0,
    run: () => view.openSettings('programs'),
  });
}

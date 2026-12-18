import type {
  AppInfo,
  Applied,
  CommandName,
  Commands,
  Core,
  EventName,
  Events,
  Failure,
  History,
  ParameterView,
  PartView,
  Patch,
  RecoveryView,
  SliceName,
  Slices,
  Snapshot,
} from './types';

/** A call the mocked core received. */
export interface MockCall {
  command: CommandName;
  args: unknown;
}

/** A project folder the mocked core knows. */
export interface MockProject {
  name: string;
  parts: PartView[];
  parameters: ParameterView[];
  history: History;
  /**
   * Each parameter as it was before the history step `Set <name>`. Undo and
   * redo swap it in and out. Values are not evaluated again.
   */
  before?: Record<string, ParameterView>;
  /** Set when a crash left edits that wait for the user (F-115). */
  recovery?: Pick<RecoveryView, 'edits' | 'damaged' | 'can_discard'>;
}

/** A mocked core that records every call and that tests can steer. */
export interface MockCore extends Core {
  readonly calls: readonly MockCall[];
  /** The folder the next folder picker returns; `null` cancels it. */
  pickFolder(folder: string | null): void;
  /** Makes `command` take `ms` milliseconds, like a busy core. */
  slow(command: CommandName, ms: number): void;
  /** Loses the next `count` patches on the way, so the UI sees a gap. */
  dropPatches(count: number): void;
  /** Makes the open project's autosave fail with `failure`, or work again with `null`. */
  failSaves(failure: Failure | null): void;
}

export const MOCK_APP_INFO: AppInfo = {
  name: 'AI CAD Workbench',
  version: '0.1.0',
  os: 'linux',
  arch: 'x86_64',
  start_ms: null,
};

/** The folders the mocked core can open. Every other folder is no project. */
export function mockProjects(): Record<string, MockProject> {
  const gearbox: MockProject = {
    name: 'gearbox',
    parts: [
      {
        id: 'motor_mount',
        features: [
          { id: 'base', kind: 'extrude' },
          { id: 'bolt_holes', kind: 'hole' },
        ],
      },
      { id: 'spur_gear', features: [{ id: 'blank', kind: 'extrude' }] },
    ],
    parameters: [
      { name: 'base_t', expression: '4 mm', value: '4.00 mm', error: null },
      { name: 'plate_h', expression: 'base_t * 12', value: '48.00 mm', error: null },
      { name: 'wall_t', expression: 'shell_t + 1 mm', value: null, error: 'unknown parameter shell_t' },
    ],
    history: { undo: ['Set plate_h', 'Set base_t'], redo: [] },
    before: {
      plate_h: { name: 'plate_h', expression: 'base_t * 10', value: '40.00 mm', error: null },
      base_t: { name: 'base_t', expression: '3 mm', value: '3.00 mm', error: null },
    },
  };
  return {
    '/projects/gearbox': gearbox,
    '/projects/crashed': {
      ...gearbox,
      name: 'crashed',
      history: { undo: [], redo: [] },
      recovery: { edits: ['Set base_t', 'Set plate_h'], damaged: false, can_discard: true },
    },
    '/projects/cut-off': {
      ...gearbox,
      name: 'cut-off',
      history: { undo: [], redo: [] },
      recovery: { edits: ['Set base_t'], damaged: true, can_discard: false },
    },
  };
}

function emptySlices(): Slices {
  return { project: null, parts: [], parameters: [], history: { undo: [], redo: [] }, recovery: null };
}

function fail(code: string, detail: string): Promise<never> {
  return Promise.reject({ code, detail } satisfies Failure);
}

/**
 * Answers the core's commands without a core, for UI tests and for running
 * the UI in a plain browser (docs/architecture.md, "Tests"). It keeps one
 * project open at a time and sends patches like the core does. A patch
 * arrives after the answer of the command that caused it: Tauri does not
 * promise the order, and this is the harder one for the UI.
 */
export function createMockCore(
  info: AppInfo = MOCK_APP_INFO,
  now: () => number = () => 0,
  projects: Record<string, MockProject> = mockProjects(),
): MockCore {
  const calls: MockCall[] = [];
  const handlers = new Set<(patch: Patch) => void>();
  const delays = new Map<CommandName, number>();
  let startMs: number | null = null;
  let picked: string | null = null;
  let dropping = 0;

  let revision = 0;
  let shown = emptySlices();
  let state = emptySlices();
  let folder: string | null = null;
  let modelRevision = 0;
  // Each open of a project starts from its files.
  let open: MockProject | null = null;

  /** Sends the slices that changed since the last patch, as the core does. */
  function publish(): void {
    const set: Partial<Record<SliceName, unknown>> = {};
    for (const key of Object.keys(state) as SliceName[]) {
      if (JSON.stringify(state[key]) !== JSON.stringify(shown[key])) {
        set[key] = structuredClone(state[key]);
      }
    }
    if (Object.keys(set).length === 0) {
      return;
    }
    const patch: Patch = { base: revision, revision: revision + 1, set: set as Partial<Slices> };
    revision += 1;
    shown = structuredClone(state);
    if (dropping > 0) {
      dropping -= 1;
      return;
    }
    setTimeout(() => {
      for (const handler of handlers) {
        handler(structuredClone(patch));
      }
    }, 0);
  }

  /** A change that worked: its patch goes out, and the answer names its revision. */
  function applied(): Promise<Applied> {
    publish();
    return Promise.resolve({ revision });
  }

  function showOpen(project: MockProject, at: string, saved: boolean): void {
    state = {
      project: { name: project.name, folder: at, revision: modelRevision, saved, save_error: null },
      parts: structuredClone(project.parts),
      parameters: structuredClone(project.parameters),
      history: structuredClone(project.history),
      recovery: null,
    };
  }

  function openFolder(at: string): Promise<Applied> {
    if (at === folder) {
      return applied();
    }
    const project = projects[at];
    if (!project) {
      return fail('not_a_project', `${at} holds no project`);
    }
    // The open project is saved first.
    if (state.project) {
      state.project.saved = true;
    }
    folder = at;
    open = structuredClone(project);
    modelRevision = 0;
    if (open.recovery) {
      state = { ...emptySlices(), recovery: { name: open.name, folder: at, ...open.recovery } };
    } else {
      showOpen(open, at, true);
    }
    return applied();
  }

  function step(from: 'undo' | 'redo', based_on: number): Promise<Applied> {
    if (state.recovery) {
      return fail('recovery_waiting', 'decide about the recovered edits first');
    }
    if (!state.project) {
      return fail('no_project', 'no project is open');
    }
    const [label, ...rest] = state.history[from];
    if (label === undefined) {
      return fail(from === 'undo' ? 'nothing_to_undo' : 'nothing_to_redo', `there is nothing to ${from}`);
    }
    if (based_on !== modelRevision) {
      return fail('stale', `the command was made on revision ${based_on}, but the model is at ${modelRevision} now`);
    }
    const to = from === 'undo' ? 'redo' : 'undo';
    state.history = { ...state.history, [from]: rest, [to]: [label, ...state.history[to]] } as History;
    const name = label.replace(/^Set /, '');
    const index = state.parameters.findIndex((p) => p.name === name);
    const other = open?.before?.[name];
    if (open?.before && other && index >= 0) {
      open.before[name] = state.parameters[index] as ParameterView;
      state.parameters = state.parameters.map((p, i) => (i === index ? other : p));
    }
    modelRevision += 1;
    state.project = { ...state.project, revision: modelRevision, saved: false };
    return applied();
  }

  type Answer<C extends CommandName> = (args: Commands[C]['args']) => Promise<Commands[C]['result']>;
  const answers: { [C in CommandName]: Answer<C> } = {
    app_info: () => Promise.resolve({ ...info, start_ms: startMs }),
    ui_ready: () => {
      startMs ??= Math.round(now());
      return Promise.resolve(startMs);
    },
    project_snapshot: () => Promise.resolve({ revision, slices: structuredClone(shown) } satisfies Snapshot),
    project_pick_folder: () => {
      const answer = picked;
      picked = null;
      return Promise.resolve(answer);
    },
    project_create: ({ folder: at }) => {
      if (projects[at]) {
        return fail('not_empty', `${at} is not empty`);
      }
      const name = at.split('/').filter(Boolean).pop() ?? 'project';
      projects[at] = { name, parts: [], parameters: [], history: { undo: [], redo: [] } };
      return openFolder(at);
    },
    project_open: ({ folder: at }) => openFolder(at),
    project_recover: ({ restore }) => {
      const recovery = state.recovery;
      if (!recovery || !open || folder === null) {
        return fail('no_recovery', 'no recovery is waiting');
      }
      if (!restore && !recovery.can_discard) {
        return fail('must_restore', 'the last save was cut off, so only restoring makes the files whole');
      }
      // Restored edits are in the files now; either way the journal is empty.
      const history = restore ? { undo: [...recovery.edits].reverse(), redo: [] } : { undo: [], redo: [] };
      delete open.recovery;
      delete projects[folder]?.recovery;
      open.history = history;
      showOpen(open, folder, true);
      return applied();
    },
    project_close: () => {
      folder = null;
      open = null;
      state = emptySlices();
      return applied();
    },
    edit_undo: ({ based_on }) => step('undo', based_on),
    edit_redo: ({ based_on }) => step('redo', based_on),
  };

  return {
    calls,
    pickFolder(folder) {
      picked = folder;
    },
    slow(command, ms) {
      delays.set(command, ms);
    },
    dropPatches(count) {
      dropping = count;
    },
    failSaves(failure) {
      if (state.project) {
        state.project = { ...state.project, save_error: failure, saved: failure ? false : state.project.saved };
        publish();
      }
    },
    async invoke(command, args) {
      calls.push({ command, args: args ?? {} });
      const answer = answers[command] as Answer<typeof command> | undefined;
      if (!answer) {
        throw new Error(`Command ${String(command)} not found`);
      }
      const delay = delays.get(command);
      if (delay) {
        await new Promise((resolve) => setTimeout(resolve, delay));
      }
      // The core sends the patch, also after a failure, then answers.
      try {
        return await answer((args ?? {}) as Commands[typeof command]['args']);
      } finally {
        publish();
      }
    },
    listen<E extends EventName>(event: E, handler: (payload: Events[E]) => void) {
      if (event !== 'state:patch') {
        return Promise.resolve(() => {});
      }
      const wrapped = handler as (patch: Patch) => void;
      handlers.add(wrapped);
      return Promise.resolve(() => handlers.delete(wrapped));
    },
  };
}

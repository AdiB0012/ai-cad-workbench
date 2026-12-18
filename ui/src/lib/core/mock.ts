import type { AppInfo, CommandName, Commands, Core } from './types';

/** A call the mocked core received. */
export interface MockCall {
  command: CommandName;
  args: unknown;
}

/** A mocked core that also records every call it receives. */
export interface MockCore extends Core {
  readonly calls: readonly MockCall[];
}

export const MOCK_APP_INFO: AppInfo = {
  name: 'AI CAD Workbench',
  version: '0.1.0',
  os: 'linux',
  arch: 'x86_64',
  start_ms: null,
};

/**
 * Answers the core's commands without a core, for UI tests and for running
 * the UI in a plain browser (docs/architecture.md, "Tests").
 */
export function createMockCore(info: AppInfo = MOCK_APP_INFO, now: () => number = () => 0): MockCore {
  const calls: MockCall[] = [];
  let startMs: number | null = null;
  const answers: { [C in CommandName]: () => Commands[C]['result'] } = {
    app_info: () => ({ ...info, start_ms: startMs }),
    ui_ready: () => {
      startMs ??= Math.round(now());
      return startMs;
    },
  };
  return {
    calls,
    invoke(command, args) {
      calls.push({ command, args: args ?? {} });
      const answer = answers[command];
      if (!answer) {
        return Promise.reject(new Error(`Command ${String(command)} not found`));
      }
      return Promise.resolve(answer() as Commands[typeof command]['result']);
    },
  };
}

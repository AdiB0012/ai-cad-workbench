import { invoke } from '@tauri-apps/api/core';
import type { Core } from './types';

/** The real core, through Tauri IPC. */
export const tauriCore: Core = {
  invoke: (command, args) => invoke(command, args),
};

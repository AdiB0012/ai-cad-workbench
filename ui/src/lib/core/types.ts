// What the core answers through Tauri `invoke`. Every name and shape here
// mirrors crates/acw-app/src/commands.rs.

/** `app_info`: name, version and platform of the running app. */
export interface AppInfo {
  name: string;
  version: string;
  /** `windows`, `linux` or `macos`. */
  os: string;
  arch: string;
  /** Start time until the UI was usable (NF-06), once it reported ready. */
  start_ms: number | null;
}

/** Every command, with its arguments and result. */
export interface Commands {
  app_info: { args: Record<string, never>; result: AppInfo };
  ui_ready: { args: Record<string, never>; result: number };
}

export type CommandName = keyof Commands;

/** The UI's only way to the core (docs/architecture.md, "Talking to the core"). */
export interface Core {
  invoke<C extends CommandName>(command: C, args?: Commands[C]['args']): Promise<Commands[C]['result']>;
}

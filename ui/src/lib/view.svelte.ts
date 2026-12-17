// View state: which mode, panels and theme the window shows. It holds no
// model data (AD-01): the model's state comes only from the core.
import type { ModeId } from './modes';

/** A side or bottom panel: open, minimized to a rail, or hidden. */
export type PanelState = 'open' | 'minimized' | 'hidden';
export type PanelId = 'project' | 'assistant' | 'checks';
export type Theme = 'light' | 'dark';
export type BottomTab = 'checks' | 'history';

export class View {
  mode = $state<ModeId>('design');
  theme = $state<Theme>('light');
  bottomTab = $state<BottomTab>('checks');
  panels = $state<Record<PanelId, PanelState>>({
    project: 'open',
    assistant: 'open',
    checks: 'open',
  });

  constructor(theme: Theme = 'light') {
    this.theme = theme;
  }

  /** The header button: shows a hidden or minimized panel, hides an open one. */
  togglePanel(panel: PanelId): void {
    this.panels[panel] = this.panels[panel] === 'open' ? 'hidden' : 'open';
  }

  minimize(panel: PanelId): void {
    this.panels[panel] = 'minimized';
  }

  expand(panel: PanelId): void {
    this.panels[panel] = 'open';
  }

  toggleTheme(): void {
    this.theme = this.theme === 'dark' ? 'light' : 'dark';
  }
}

/** The system's colour scheme, as the starting theme. */
export function systemTheme(): Theme {
  return typeof matchMedia === 'function' && matchMedia('(prefers-color-scheme: dark)').matches
    ? 'dark'
    : 'light';
}

// View state: which mode, panels and theme the window shows. It holds no
// model data (AD-01): the model's state comes only from the core.
import type { ModeId } from './modes';

/** A side or bottom panel: open, minimized to a rail, or hidden. */
export type PanelState = 'open' | 'minimized' | 'hidden';
export type PanelId = 'project' | 'assistant' | 'checks';
export const THEMES = ['light', 'dark'] as const;
export type Theme = (typeof THEMES)[number];
export type BottomTab = 'checks' | 'history';
/**
 * A modal dialog over the window. One at a time. A recovery waiting for the
 * user's answer comes before every other dialog (F-115).
 */
export type Dialog = 'palette' | 'settings' | 'recovery';

/** The sections of the settings dialog (spec section 7, "Settings"). */
export const SETTINGS_SECTIONS = ['providers', 'printers', 'materials', 'components', 'privacy', 'appearance'] as const;
export type SettingsSection = (typeof SETTINGS_SECTIONS)[number];

export class View {
  mode = $state<ModeId>('design');
  theme = $state<Theme>('light');
  bottomTab = $state<BottomTab>('checks');
  panels = $state<Record<PanelId, PanelState>>({
    project: 'open',
    assistant: 'open',
    checks: 'open',
  });
  dialog = $state<Dialog | null>(null);
  settingsSection = $state<SettingsSection>('providers');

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

  /** Opens the settings dialog, at `section` if given. */
  openSettings(section?: SettingsSection): void {
    if (section) {
      this.settingsSection = section;
    }
    this.dialog = 'settings';
  }

  /** Opens the command palette, or closes it when it is open. */
  togglePalette(): void {
    this.dialog = this.dialog === 'palette' ? null : 'palette';
  }

  closeDialog(): void {
    this.dialog = null;
  }

  setTheme(theme: Theme): void {
    this.theme = theme;
  }

}

/** The system's colour scheme, as the starting theme. */
export function systemTheme(): Theme {
  return typeof matchMedia === 'function' && matchMedia('(prefers-color-scheme: dark)').matches
    ? 'dark'
    : 'light';
}

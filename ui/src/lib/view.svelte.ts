// View state: which mode, panels and theme the window shows. It holds no
// model data (AD-01): the model's state comes only from the core.
import type { ModeId } from './modes';

/** A side or bottom panel: open, minimized to a rail, or hidden. */
export type PanelState = 'open' | 'minimized' | 'hidden';
export type PanelId = 'project' | 'assistant' | 'checks';
/** The panels beside the viewport, which the user can make wider or narrower. */
export type SidePanelId = 'project' | 'assistant';
/**
 * Each side panel's width in CSS pixels: the first one, and the limits a
 * drag or a key stays within. The viewport takes what is left.
 */
export const PANEL_WIDTHS: Record<SidePanelId, { initial: number; min: number; max: number }> = {
  project: { initial: 260, min: 200, max: 560 },
  assistant: { initial: 340, min: 280, max: 720 },
};
/** How far one arrow key moves a panel's edge; Shift moves it four times as far. */
export const RESIZE_STEP = 16;
export const THEMES = ['light', 'dark'] as const;
export type Theme = (typeof THEMES)[number];
export type BottomTab = 'checks' | 'history';
/**
 * A modal dialog over the window. One at a time. A recovery waiting for the
 * user's answer comes before every other dialog (F-115).
 */
export type Dialog = 'palette' | 'settings' | 'recovery';

/** The sections of the settings dialog (spec section 7, "Settings"). */
export const SETTINGS_SECTIONS = ['general', 'providers', 'printers', 'materials', 'components', 'privacy'] as const;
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
  settingsSection = $state<SettingsSection>('general');
  /** The side panels' widths in CSS pixels, while the window runs. */
  widths = $state<Record<SidePanelId, number>>({
    project: PANEL_WIDTHS.project.initial,
    assistant: PANEL_WIDTHS.assistant.initial,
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

  /** Sets a side panel's width, kept within its limits. */
  resize(panel: SidePanelId, width: number): void {
    const { min, max } = PANEL_WIDTHS[panel];
    this.widths[panel] = Math.round(Math.min(max, Math.max(min, width)));
  }

  /** Puts both side panels back to their first width. */
  resetWidths(): void {
    this.widths.project = PANEL_WIDTHS.project.initial;
    this.widths.assistant = PANEL_WIDTHS.assistant.initial;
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

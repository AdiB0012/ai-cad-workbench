// Actions on the project: new, open, close, undo and redo, suppressing and
// moving the picked feature, and the answer to a crash recovery. Each sends
// a command to the core and waits for its patch; none changes the window's
// state itself (F-107).
import type { Actions } from './actions';
import type { ExportKind, ModelProvider, ModelsView } from './core';
import type { CoreState } from './core-state.svelte';
import { t, type MessageKey } from './i18n/index.svelte';
import type { EditMenu } from './menu/edit-menu.svelte';
import { targetOf } from './menu/forms';
import { fullName, partName } from './names.svelte';
import { printsInPieces } from './pieces';
import type { View } from './view.svelte';

/** The providers that take an API key, as the core's keys slice lists them (F-300, F-306). */
export const KEY_PROVIDERS = ['anthropic', 'openai_compatible'] as const;

/**
 * The adapters the assistant can talk through (F-300, F-313), in the order
 * the model menu and the settings show them: Claude on the user's plan,
 * Claude with an API key, then a local model or another server.
 */
export const MODEL_PROVIDERS: readonly ModelProvider[] = ['claude_code', 'anthropic', 'openai_compatible'];

/** The name of a provider that takes a key, as the keys show it. */
export function providerName(provider: string): MessageKey {
  return provider === 'anthropic' ? 'keys.provider.anthropic' : 'keys.provider.openai_compatible';
}

/** Where a provider's model runs, as the model menu names it: the OpenAI-compatible one is local or a server. */
export function sourceName(models: ModelsView, provider: ModelProvider): MessageKey {
  if (provider === 'openai_compatible') {
    return models.openai_compatible.local ? 'model.source.local' : 'model.source.server';
  }
  return provider === 'anthropic' ? 'model.source.anthropic' : 'model.source.claude_code';
}

/** A model's name as the window shows it: a Claude model's short name, such as Sonnet 5.5, or its id. */
export function modelLabel(models: ModelsView, id: string): string {
  return models.claude_models.find((m) => m.id === id)?.label ?? id;
}

/**
 * Whether local-only mode keeps `provider` from its model (F-304): Claude
 * runs in the cloud, and a server that is not this computer is out of reach.
 */
export function cutOff(models: ModelsView, provider: ModelProvider, localOnly: boolean): boolean {
  return localOnly && (provider !== 'openai_compatible' || !models.openai_compatible.local);
}

/**
 * What a part exports to, as the menu lists them, and what each is for: the
 * 3MF for the slicer, on its target's plate (F-509), then the formats of
 * `export`: the part (F-702), its glTF for pictures, and the outline of the
 * picked flat face (F-703).
 */
export const EXPORT_KINDS: readonly { id: ExportKind; name: MessageKey; use: MessageKey; ofFace?: true }[] = [
  { id: 'slicer', name: 'export.name.slicer', use: 'export.use.slicer' },
  { id: '3mf', name: 'export.name.3mf', use: 'export.use.3mf' },
  { id: 'step', name: 'export.name.step', use: 'export.use.step' },
  { id: 'stl', name: 'export.name.stl', use: 'export.use.stl' },
  { id: 'glb', name: 'export.name.glb', use: 'export.use.glb' },
  { id: 'dxf', name: 'export.name.dxf', use: 'export.use.dxf', ofFace: true },
  { id: 'svg', name: 'export.name.svg', use: 'export.use.svg', ofFace: true },
];

/** The flat face of `part`'s own bodies that is all the user picked, or `null` (F-703): a DXF or an SVG holds its outline. */
export function pickedFlatFace(state: CoreState, menu: EditMenu, part: string): string | null {
  const target = targetOf(state.selectedRefs, state.meshes);
  const picked = target?.part === part && target.body !== null ? menu.flatFace(target) : null;
  return picked && 'face' in picked ? picked.face : null;
}

/** The entry of the menu of a flat face: its outline as a DXF. The part's export menu has it as an SVG too. */
export function outlineEntries(state: CoreState, menu: EditMenu): string[] {
  const part = state.selectedRefs[0]?.part;
  return part !== undefined && pickedFlatFace(state, menu, part) !== null ? [`export.dxf.${part}`] : [];
}

/** The words of the button that opens a part in the slicer in use, such as "Open in Bambu Studio" (F-509). */
export function openInSlicerText(state: CoreState): string {
  const slicer = state.slicer.in_use;
  return slicer === null ? t('slicer.open') : t('slicer.openIn', { slicer });
}

/** Lets the user point at their slicer's program (F-509). Resolves to whether they picked one that can be used. */
export function pickSlicer(state: CoreState): Promise<boolean> {
  return state.pickSlicer(t('slicer.pickTitle'), t('slicer.pickFilter'));
}

/**
 * Registers the exports of `part`, one action per kind, with the ones that
 * open it in the slicer and show its last file (F-509), and returns what
 * takes them out again. The palette lists them whatever the panels show
 * (NF-20). The part's row says how an export went, so the project panel
 * opens for it.
 */
export function registerExportActions(actions: Actions, state: CoreState, view: View, menu: EditMenu, part: string): () => void {
  // The slicer's name comes from the program the user picked, so it is a
  // parameter, never part of a key.
  const openLabel = (): MessageKey => (state.slicer.in_use === null ? 'slicer.openPart' : 'slicer.openPartIn');
  const openParams = () => ({ part: partName(part), slicer: state.slicer.in_use ?? '' });
  const showRow = () => {
    view.expand('project');
    view.fold('parts', false);
  };
  // A slicer file holds what goes onto the plate: the pieces of a split part, not the part (F-803).
  const notOnPlate = (): MessageKey | null => (printsInPieces(state, part) ? 'split.whyPieces' : null);
  const open = () => {
    showRow();
    void state.openInSlicer(part, t(openLabel(), openParams()));
  };
  const removes = EXPORT_KINDS.map((kind) => {
    const label: MessageKey = kind.id === 'slicer' ? 'export.forSlicer' : kind.ofFace ? 'export.outlineAs' : 'export.as';
    const face = () => (kind.ofFace ? pickedFlatFace(state, menu, part) : null);
    const why = (): MessageKey | null => {
      if (kind.id === 'slicer') return notOnPlate();
      return kind.ofFace && face() === null ? 'export.needsFace' : null;
    };
    const params = () => ({ part: partName(part), format: t(kind.name) });
    return actions.register({
      id: `export.${kind.id}.${part}`,
      label: () => (kind.ofFace ? 'menu.outline' : label),
      title: () => label,
      params,
      enabled: () => why() === null,
      why,
      run: () => {
        const outlined = face();
        showRow();
        void state.exportPart(part, kind.id, t(label, params()), outlined);
      },
    });
  });
  removes.push(
    actions.register({
      id: `slicer.open.${part}`,
      label: openLabel,
      params: openParams,
      // A second click while the first writes the file would open it twice.
      enabled: () => state.exporting === null && notOnPlate() === null,
      why: () => (state.exporting === null ? notOnPlate() : 'bar.exporting'),
      run: open,
    }),
    // The row offers it when no slicer opened the file: the pick, then the part in it.
    actions.register({
      id: `slicer.pick.${part}`,
      label: () => 'slicer.pick',
      title: () => 'slicer.pickFor',
      params: () => ({ part: partName(part) }),
      palette: false,
      enabled: () => state.exporting === null,
      run: () =>
        void pickSlicer(state).then((picked) => {
          if (picked) open();
        }),
    }),
    actions.register({
      id: `export.show.${part}`,
      label: () => 'export.show',
      title: () => 'export.showTitle',
      params: () => ({ part: partName(part) }),
      enabled: () => state.exportedFile(part) !== null,
      run: () => {
        const file = state.exportedFile(part);
        if (file !== null) void state.showExport(file);
      },
    }),
  );
  return () => removes.forEach((remove) => remove());
}

/** Registers the button that closes the note on how the last run ended (F-121), and returns what takes it out again. */
export function registerLastRunAction(actions: Actions, state: CoreState): () => void {
  return actions.register({
    id: 'lastRun.dismiss',
    label: () => 'lastRun.dismiss',
    run: () => void state.dismissLastRun(),
  });
}

/** Registers the project actions on `actions`. */
export function registerProjectActions(actions: Actions, state: CoreState, view: View): void {
  // While a recovery waits, nothing else happens to a project (F-115).
  const free = () => state.recovery === null;
  // F-304: a toggle in Settings, Privacy; the status bar shows it while on.
  actions.register({
    id: 'privacy.localOnly',
    label: () => 'privacy.localOnly',
    title: () => 'privacy.localOnlyTitle',
    pressed: () => state.privacy.local_only,
    run: () => void state.setLocalOnly(!state.privacy.local_only),
  });
  // F-206: a toggle in Settings, AI providers.
  actions.register({
    id: 'assistant.looks',
    label: () => 'looks.switch',
    title: () => 'looks.switchTitle',
    pressed: () => state.chat.looks,
    run: () => void state.setLooks(!state.chat.looks),
  });
  // F-313: whether Claude Code is on this computer and signed in. It runs
  // no program in local-only mode, so it cannot run then (F-304).
  actions.register({
    id: 'model.check',
    label: () => 'model.check',
    title: () => 'model.checkTitle',
    enabled: () => !state.privacy.local_only,
    run: () => void state.checkClaudeCode(),
  });
  // F-300: the models the OpenAI-compatible server in use offers, for the
  // model menu. A server that is not this computer is out of reach in
  // local-only mode.
  actions.register({
    id: 'model.discover',
    label: () => 'model.discover',
    title: () => 'model.discoverTitle',
    enabled: () => !cutOff(state.models, 'openai_compatible', state.privacy.local_only),
    run: () => void state.discoverModels(state.models.openai_compatible.base_url),
  });
  // F-306: removing a provider's key from the keychain. Saving one needs
  // its field, so that action lives with the field in Settings, AI providers.
  for (const provider of KEY_PROVIDERS) {
    actions.register({
      id: `keys.remove.${provider}`,
      label: () => 'keys.remove',
      title: () => 'keys.removeTitle',
      params: () => ({ provider: t(providerName(provider)) }),
      enabled: () => state.keys.providers.find((k) => k.provider === provider)?.saved === true,
      run: () => void state.removeKey(provider),
    });
  }
  actions.register({
    id: 'project.new',
    label: () => 'project.new',
    title: () => 'project.new.title',
    shortcut: 'Ctrl+N',
    // F-413: what it starts from comes first, then its folder.
    run: () => {
      view.dialog = 'newProject';
    },
    enabled: () => free() && view.dialog !== 'newProject',
  });
  actions.register({
    id: 'project.open',
    label: () => 'project.open',
    title: () => 'project.open.title',
    shortcut: 'Ctrl+O',
    run: () => void state.pickAndOpen(t('project.pickOpen')),
    enabled: free,
  });
  actions.register({
    id: 'project.close',
    label: () => 'project.close',
    run: () => void state.run('project_close'),
    enabled: () => state.project !== null,
  });
  // Undo and redo go to the core's transaction manager (F-205).
  actions.register({
    id: 'edit.undo',
    label: () => 'action.undo',
    shortcut: 'Ctrl+Z',
    run: () => void state.undo(),
    enabled: () => state.project !== null && state.history.undo.length > 0,
  });
  actions.register({
    id: 'edit.redo',
    label: () => 'action.redo',
    shortcut: 'Ctrl+Shift+Z',
    alsoShortcut: 'Ctrl+Y',
    run: () => void state.redo(),
    enabled: () => state.project !== null && state.history.redo.length > 0,
  });
  // Hand edits of the picked feature, through set_feature (F-107, F-902).
  const picked = () => (state.recovery === null ? state.selection : null);
  actions.register({
    id: 'feature.suppress',
    label: () => 'feature.suppress',
    title: () => 'feature.suppress.title',
    run: () => {
      const sel = picked();
      if (sel) {
        const suppressed = !sel.feature.suppressed;
        const label = t(suppressed ? 'edit.suppress' : 'edit.unsuppress', { feature: fullName(sel.part, sel.feature.id) });
        void state.edit('set_feature', { part: sel.part, id: sel.feature.id, suppressed }, label);
      }
    },
    enabled: () => picked() !== null,
    pressed: () => picked()?.feature.suppressed ?? false,
  });
  actions.register({
    id: 'feature.moveUp',
    label: () => 'feature.moveUp',
    title: () => 'feature.moveUp.title',
    run: () => {
      const sel = picked();
      if (sel && sel.index > 0) {
        // Behind the feature two places up, or to the start (Appendix A, 2.1).
        const after = sel.index >= 2 ? (sel.features[sel.index - 2]?.id ?? 'start') : 'start';
        const label = t('edit.move', { feature: fullName(sel.part, sel.feature.id) });
        void state.edit('set_feature', { part: sel.part, id: sel.feature.id, move_after: after }, label);
      }
    },
    enabled: () => (picked()?.index ?? 0) > 0,
  });
  actions.register({
    id: 'feature.moveDown',
    label: () => 'feature.moveDown',
    title: () => 'feature.moveDown.title',
    run: () => {
      const sel = picked();
      const next = sel?.features[sel.index + 1];
      if (sel && next) {
        const label = t('edit.move', { feature: fullName(sel.part, sel.feature.id) });
        void state.edit('set_feature', { part: sel.part, id: sel.feature.id, move_after: next.id }, label);
      }
    },
    enabled: () => {
      const sel = picked();
      return sel !== null && sel.index < sel.features.length - 1;
    },
  });
  actions.register({
    id: 'recovery.restore',
    label: () => 'recovery.restore',
    run: () => void state.run('project_recover', { restore: true }),
    enabled: () => state.recovery !== null,
  });
  actions.register({
    id: 'recovery.discard',
    label: () => 'recovery.discard',
    run: () => void state.run('project_recover', { restore: false }),
    enabled: () => state.recovery?.can_discard ?? false,
  });
  actions.register({
    id: 'notice.dismiss',
    label: () => 'notice.dismiss',
    title: () => 'notice.dismiss.title',
    run: () => state.dismissFailure(),
    enabled: () => state.failure !== null,
  });
}

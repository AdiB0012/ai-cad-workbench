<script lang="ts">
  import type { Snippet } from 'svelte';
  import { getContext } from 'svelte';
  import type { Actions } from '../lib/actions';
  import { t } from '../lib/i18n/index.svelte';
  import { ariaShortcut, shortcutText } from '../lib/shortcuts';

  let {
    id,
    variant = 'icon',
    tone,
    role,
    popup,
    children,
  }: {
    /** The registered action this button runs. */
    id: string;
    /** `icon`: a square icon button; `text`: a button with a visible label. */
    variant?: 'icon' | 'text';
    /**
     * A framed text button, as the mockups draw a decision: `primary` is
     * filled, for the step that goes on; `secondary` is outlined. Without
     * one the button is plain text.
     */
    tone?: 'primary' | 'secondary';
    /** `tab` for a tab in a tab list; `aria-selected` then shows the state. */
    role?: 'tab';
    /** For a button that opens a menu: whether the menu is open. */
    popup?: boolean;
    children?: Snippet;
  } = $props();

  const actions = getContext<Actions>('actions');
  const action = $derived(actions.get(id));
  const label = $derived(t(action.label(), action.params?.()));
  const enabled = $derived(action.enabled?.() ?? true);
  // The tooltip says what the action does and names its shortcut, or why it
  // cannot run now.
  const tooltip = $derived.by(() => {
    const why = enabled ? null : action.why?.();
    if (why) return t(why);
    const title = t((action.title ?? action.label)(), action.params?.());
    return action.shortcut ? t('shortcut.hint', { title, shortcut: shortcutText(action.shortcut, t) }) : title;
  });
  const pressed = $derived(action.pressed?.());
  /** Every shortcut of the action, for a screen reader. */
  const keys = $derived([action.shortcut, action.alsoShortcut].flatMap((s) => (s ? [ariaShortcut(s)] : [])).join(' '));
</script>

<button
  type="button"
  class={[variant === 'icon' ? 'ib' : 'tb', tone && 'btn', tone === 'primary' && 'primary']}
  data-action={id}
  {role}
  aria-label={variant === 'icon' ? label : undefined}
  title={tooltip}
  aria-keyshortcuts={keys || undefined}
  aria-haspopup={popup === undefined ? undefined : 'menu'}
  aria-expanded={popup}
  aria-pressed={role === 'tab' ? undefined : pressed}
  aria-selected={role === 'tab' ? (pressed ?? false) : undefined}
  disabled={!enabled}
  onclick={() => actions.run(id)}
>
  {#if children}{@render children()}{:else}{label}{/if}
</button>

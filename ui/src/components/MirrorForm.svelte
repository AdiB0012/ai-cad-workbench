<script lang="ts">
  // The form that makes a part the mirror image of another one, which it then
  // follows (F-101, F-111; docs/architecture.md, "Mirrored parts"): what it
  // is called, the plane between the two, and what each text says on the other
  // side, as a text is never mirrored. For a part that follows one already it
  // changes the plane and the texts. The view shows the image as a ghost
  // meanwhile. It makes the same call as the AI (AC-23).
  import { getContext, onMount, untrack } from 'svelte';
  import type { Actions } from '../lib/actions';
  import type { CoreState } from '../lib/core-state.svelte';
  import { t } from '../lib/i18n/index.svelte';
  import { Draft } from '../lib/menu/draft.svelte';
  import type { EditMenu } from '../lib/menu/edit-menu.svelte';
  import { mirrorCall, planesOf, startMirror, textsOf, type MirrorValues, type Pair } from '../lib/menu/mirror';
  import { BASE_PLANES } from '../lib/menu/shapes';
  import { NAME_MAX, nameTaken, partName, tidied } from '../lib/names.svelte';
  import ToolAnswer from './ToolAnswer.svelte';
  import ToolField from './ToolField.svelte';
  import ToolPanel from './ToolPanel.svelte';

  let { of, image }: Pair = $props();

  const actions = getContext<Actions>('actions');
  const core = getContext<CoreState>('core');
  const menu = getContext<EditMenu>('menu');

  let typed = $state.raw<Partial<MirrorValues>>({});
  let frame = $state<HTMLElement>();
  let foot = $state(0);

  const pair = $derived({ of, image });
  const values = $derived(startMirror(typed, pair, core, (name) => t('mirror.called', { part: name }), t('mirror.reason', { part: of.name })));
  const texts = $derived(textsOf(of));
  const taken = $derived(image === null && nameTaken(core.parts, null, values.name) !== null);
  const call = $derived(mirrorCall(values, pair, core));
  const draft = new Draft(core, menu, () => call && [call]);
  /** Where the original stands decides where the image does. Without a place, the plane is one of the part's own. */
  const stands = $derived(core.places.some(({ part }) => part === of.id));
  const planes = $derived(planesOf(core));
  const isBase = (plane: string): plane is (typeof BASE_PLANES)[number] => (BASE_PLANES as readonly string[]).includes(plane);

  function cancel(): void {
    if (!menu.sending) menu.bar = null;
  }

  async function apply(): Promise<void> {
    const part = (call?.input as { part?: string } | undefined)?.part;
    if (part === undefined) return;
    const name = image?.name ?? tidied(values.name);
    if (!(await draft.send(t(image ? 'edit.setMirror' : 'edit.addMirror', { part: name, of: of.name })))) return;
    if (!image) await core.selectTarget({ part: { part } }, false);
    menu.bar = null;
  }

  $effect.pre(() => {
    const removes = [
      actions.register({ id: 'mirror.apply', label: () => (image ? 'layout.apply' : 'form.add'), palette: false, enabled: () => draft.ready, run: () => void apply() }),
      actions.register({ id: 'mirror.cancel', label: () => 'form.cancel', palette: false, enabled: () => !menu.sending, run: cancel }),
    ];
    return () => removes.forEach((remove) => remove());
  });

  onMount(() => untrack(() => frame?.querySelector<HTMLElement>('input, select')?.focus()));

  function onkeydown(event: KeyboardEvent): void {
    if (event.key === 'Enter' && !event.isComposing && event.target instanceof HTMLInputElement) {
      event.preventDefault();
      actions.run('mirror.apply');
    }
  }
</script>

<ToolPanel title={image ? t('mirror.titleOf', { part: image.name }) : t('mirror.title')} oncancel={cancel}>
  <p class="about">{t('mirror.about', { part: partName(of.id) })}</p>
  <!-- svelte-ignore a11y_no_static_element_interactions -->
  <div class="fields" bind:this={frame} style:--foot="{foot}px" {onkeydown}>
    {#if !image}
      <ToolField name={t('part.name')} control="mirror-name" now={taken} hint={taken ? t('part.taken', { name: tidied(values.name) }) : ''}>
        <input
          id="mirror-name"
          type="text"
          spellcheck="false"
          autocomplete="off"
          maxlength={NAME_MAX}
          aria-invalid={taken}
          value={values.name}
          oninput={(event) => (typed = { ...typed, name: event.currentTarget.value })}
        />
      </ToolField>
    {/if}
    {#if !image || stands}
      <ToolField name={t('field.across')} control="mirror-across">
        <select id="mirror-across" value={values.across} onchange={(event) => (typed = { ...typed, across: event.currentTarget.value })}>
          {#if values.across === ''}<option value="" disabled>{t('mirror.nowhere')}</option>{/if}
          {#each planes as plane (plane)}<option value={plane}>{isBase(plane) ? t(`mirror.across.${plane}`) : plane}</option>{/each}
        </select>
      </ToolField>
    {/if}
    {#if texts.length > 0}
      <div class="group" role="group" aria-label={t('mirror.texts')}>
        <p class="about">{t('mirror.textsHint')}</p>
        {#each texts as text (text.id)}
          <ToolField name={text.name} control={`mirror-text-${text.id}`} now hint={t('mirror.textThere', { part: of.name, text: text.says })}>
            <input
              id={`mirror-text-${text.id}`}
              type="text"
              spellcheck="false"
              autocomplete="off"
              value={values.texts[text.id]}
              oninput={(event) => (typed = { ...typed, texts: { ...typed.texts, [text.id]: event.currentTarget.value } })}
            />
          </ToolField>
        {/each}
      </div>
    {/if}
    {#if !image}
      <div class="group">
        <ToolField name={t('field.intent')} control="mirror-intent">
          <input id="mirror-intent" type="text" autocomplete="off" value={values.intent} oninput={(event) => (typed = { ...typed, intent: event.currentTarget.value })} />
        </ToolField>
      </div>
    {/if}
  </div>
  <ToolAnswer {draft} of="mirror" bind:height={foot} />
</ToolPanel>

<style>
  .fields,
  .group {
    display: flex;
    flex-direction: column;
    gap: 8px;
  }
  .group {
    padding-top: 8px;
    border-top: 1px solid var(--divider);
  }
  .about {
    margin: 0;
    font-size: 12px;
    color: var(--muted);
    overflow-wrap: anywhere;
  }
</style>

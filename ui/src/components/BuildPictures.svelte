<script lang="ts">
  // The pictures of a build that waits for the user's decision (F-206): the
  // same ones the assistant gets to look at, drawn by the core, with a word
  // on whether it looked. One picture shows large, the others below it pick
  // which. Part names come from the model and show as text (F-810).
  import { getContext, onMount } from 'svelte';
  import type { Actions } from '../lib/actions';
  import type { BuildPictures, ChatPlan, PartPicture } from '../lib/core';
  import type { CoreState } from '../lib/core-state.svelte';
  import { t } from '../lib/i18n/index.svelte';
  import { partName, partNames } from '../lib/names.svelte';

  let { plan }: { plan: ChatPlan } = $props();

  const core = getContext<CoreState>('core');
  const actions = getContext<Actions>('actions');

  /** `undefined` while the core draws them, `null` when it could not. */
  let drawn = $state.raw<BuildPictures | null | undefined>(undefined);
  onMount(() => void core.buildPictures().then((pictures) => (drawn = pictures)));

  const shots = $derived(
    (drawn?.parts ?? []).flatMap(({ part, pictures }) =>
      pictures.map((picture) => ({ id: `pictures.show.${part}.${picture.view}`, part, picture })),
    ),
  );
  let picked = $state<string | null>(null);
  /** The large one: at first the one that shows the most of a part. */
  const large = $derived(
    shots.find((s) => s.id === picked) ?? shots.find((s) => s.picture.view === 'isometric') ?? shots[0],
  );

  $effect.pre(() => {
    const removes = shots.map(({ id, part, picture }) =>
      actions.register({
        id,
        label: () => 'pictures.show',
        params: () => ({ part: partName(part), view: named(picture) }),
        pressed: () => large?.id === id,
        run: () => (picked = id),
      }),
    );
    return () => removes.forEach((remove) => remove());
  });

  function named({ view, cut }: PartPicture): string {
    return t(`pictures.view.${view}`, cut ? { axis: cut.axis, at: Number(cut.at_mm.toFixed(2)) } : {});
  }
  const source = (picture: PartPicture) => `data:image/png;base64,${picture.png}`;
</script>

{#if drawn === undefined}
  <p class="pictures drawing" role="status">{t('pictures.drawing')}</p>
{:else if drawn === null || (!large && drawn.others.length > 0)}
  <div class="pictures">
    <p class="note">{t('pictures.failed')}</p>
    {#if drawn}<p class="note">{t('pictures.others', { parts: partNames(drawn.others).join(', ') })}</p>{/if}
  </div>
{:else if large}
  <section class="pictures" aria-label={t('pictures.title')}>
    <figure>
      <img src={source(large.picture)} alt={t('pictures.show', { part: partName(large.part), view: named(large.picture) })} />
      <figcaption>{t('pictures.show', { part: partName(large.part), view: named(large.picture) })}</figcaption>
    </figure>
    {#each drawn.parts as { part } (part)}
      <div class="strip" role="group" aria-label={partName(part)}>
        {#each shots.filter((s) => s.part === part) as { id, picture } (id)}
          <button
            type="button"
            data-action={id}
            aria-pressed={large.id === id}
            aria-label={t('pictures.show', { part: partName(part), view: named(picture) })}
            title={named(picture)}
            onclick={() => actions.run(id)}
          >
            <img src={source(picture)} alt="" />
          </button>
        {/each}
      </div>
    {/each}
    {#if drawn.others.length > 0}<p class="note">{t('pictures.others', { parts: partNames(drawn.others).join(', ') })}</p>{/if}
    <p class="note" data-testid="pictures-seen">
      {t(plan.seen === null ? 'pictures.unseen' : plan.seen ? 'pictures.seen' : 'pictures.changed')}
    </p>
  </section>
{/if}

<style>
  .pictures {
    display: flex;
    flex-direction: column;
    gap: 8px;
    margin: 0;
    padding: 8px 12px;
    border-top: 1px solid var(--divider);
  }
  /* As high as the pictures, so the card does not jump when they come. */
  .drawing {
    min-height: 330px;
    align-items: center;
    justify-content: center;
  }
  .drawing,
  .note {
    font-size: 12px;
    color: var(--muted);
  }
  .note {
    margin: 0;
    overflow-wrap: anywhere;
  }
  figure {
    margin: 0;
    display: flex;
    flex-direction: column;
    gap: 4px;
  }
  /* The pictures have a light ground of their own, in the dark theme too. */
  figure img {
    width: 100%;
    height: 240px;
    object-fit: contain;
    border: 1px solid var(--card-line);
    border-radius: 6px;
    box-sizing: border-box;
    background: #fcfcfd;
  }
  figcaption {
    font-size: 12px;
    text-align: center;
    overflow-wrap: anywhere;
  }
  .strip {
    display: grid;
    grid-template-columns: repeat(5, 1fr);
    gap: 6px;
  }
  .strip button {
    display: block;
    min-width: 0;
    padding: 0;
    border: 1px solid var(--card-line);
    border-radius: 6px;
    overflow: hidden;
    background: #fcfcfd;
    cursor: pointer;
  }
  .strip button:hover {
    border-color: var(--input-border);
  }
  .strip button[aria-pressed='true'] {
    border-color: var(--accent);
    box-shadow: 0 0 0 1px var(--accent);
  }
  .strip button:focus-visible {
    outline: 2px solid var(--accent);
    outline-offset: 2px;
  }
  .strip img {
    display: block;
    width: 100%;
    aspect-ratio: 1;
  }
</style>

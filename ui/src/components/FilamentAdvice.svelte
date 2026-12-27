<script lang="ts">
  // Which filament suits the part, in the target picker (F-502): the user
  // ticks what the part has to stand, and the core ranks the library's
  // filaments for the printer and the nozzle picked now, each with its
  // reasons (`suggest_material`). A click on one picks it in the form; the
  // picker's own Change button sets it.
  import { getContext, untrack } from 'svelte';
  import type { EditResult, FilamentNeed, SuggestedMaterials } from '../lib/core';
  import type { CoreState } from '../lib/core-state.svelte';
  import { careLine, heatWrong, leftOutLine, NEEDS, question, reasonLine, withNeed } from '../lib/filament';
  import { t } from '../lib/i18n/index.svelte';
  import type { TargetPick } from '../lib/target';
  import EditResultLine from './EditResultLine.svelte';

  let {
    part,
    pick,
    onpick,
  }: {
    /** The part the target is for, or `null` for the project's default. */
    part: string | null;
    /** The choices of the form now. */
    pick: TargetPick;
    onpick: (material: string) => void;
  } = $props();

  const core = getContext<CoreState>('core');

  let needs = $state<FilamentNeed[]>([]);
  let heat = $state('');
  let answer = $state.raw<EditResult | null>(null);
  /** The core did not answer the newest question. */
  let failed = $state(false);
  /** Counts the questions, so only the newest answer shows. */
  let asked = 0;

  const wrong = $derived(needs.includes('heat') && heatWrong(heat));
  const input = $derived(wrong ? null : question({ needs, heat }, part, pick, core.targets));
  const ranked = $derived(input && answer?.ok ? (answer.measure as unknown as SuggestedMaterials) : null);

  $effect(() => {
    // The library's own materials count, so an edit of one asks again.
    void core.materials;
    const wanted = JSON.stringify(input);
    untrack(() => void ask(wanted));
  });

  async function ask(wanted: string): Promise<void> {
    const ticket = (asked += 1);
    const about = JSON.parse(wanted) as Record<string, unknown> | null;
    const result = about ? await core.read('suggest_material', about) : null;
    if (ticket !== asked) return;
    answer = result;
    failed = about !== null && result === null;
  }
</script>

<section class="advice" aria-labelledby="filament-stands">
  <h4 id="filament-stands">{t(part === null ? 'filament.standsProject' : 'filament.stands')}</h4>
  <div class="needs" role="group" aria-labelledby="filament-stands">
    {#each NEEDS as need (need)}
      <label class:on={needs.includes(need)}>
        <input
          type="checkbox"
          checked={needs.includes(need)}
          onchange={(event) => (needs = withNeed(needs, need, event.currentTarget.checked))}
        />
        {t(`filament.need.${need}`)}
      </label>
    {/each}
  </div>
  {#if needs.includes('heat')}
    <div class="heat">
      <label for="filament-heat">{t('filament.heat')}</label>
      <input
        id="filament-heat"
        type="text"
        inputmode="decimal"
        autocomplete="off"
        bind:value={heat}
        aria-invalid={wrong}
        aria-describedby="filament-heat-hint"
      />
      <p id="filament-heat-hint" class={wrong ? 'bad' : 'note'}>{t(wrong ? 'filament.heatNumber' : 'filament.heatHint')}</p>
    </div>
  {/if}
  {#if ranked}
    {#if !ranked.materials.some((m) => m.recommended)}<p role="status">{t('filament.none')}</p>{/if}
    <ol aria-label={t('filament.list')}>
      {#each ranked.materials as suited (suited.material)}
        <li>
          <button
            type="button"
            data-filament={suited.material}
            aria-pressed={pick.material === suited.material}
            onclick={() => onpick(suited.material)}
          >
            <span class="name">
              {suited.name}
              {#if suited.recommended}<span class="best">{t('filament.best')}</span>{/if}
            </span>
            {#each suited.reasons as reason (reason.need)}
              <span class="reason {reason.grade}">{reasonLine(reason)}</span>
            {/each}
            {#if suited.flexes}<span class="reason poor">{t('filament.flexes')}</span>{/if}
            {#if careLine(suited)}<span class="care">{careLine(suited)}</span>{/if}
          </button>
        </li>
      {/each}
    </ol>
    {#if ranked.left_out.length > 0}
      <div class="left-out">
        <h4 id="filament-left-out">{t('filament.leftOutTitle')}</h4>
        <ul aria-labelledby="filament-left-out">
          {#each ranked.left_out as out (out.material)}<li>{leftOutLine(out)}</li>{/each}
        </ul>
      </div>
    {/if}
    <p class="note">{t('filament.source')}</p>
  {:else if input && answer}
    <EditResultLine result={answer} />
  {:else if input && failed}
    <p class="bad" role="alert">{t('filament.noAnswer')}</p>
  {/if}
</section>

<style>
  .advice {
    display: flex;
    flex-direction: column;
    gap: 8px;
    padding-top: 10px;
    border-top: 1px solid var(--divider);
  }
  h4 {
    margin: 0;
    font-size: 12px;
    font-weight: 600;
  }
  p {
    margin: 0;
  }
  .needs {
    display: flex;
    flex-wrap: wrap;
    gap: 4px;
  }
  .needs label {
    position: relative;
    padding: 3px 9px;
    border: 1px solid var(--input-border);
    border-radius: 999px;
    cursor: pointer;
  }
  .needs label.on {
    border-color: var(--accent);
    background: var(--accent-soft);
  }
  /* The box covers its pill, unseen: a click and the keys reach it, and the pill's frame shows it. */
  .needs input {
    position: absolute;
    inset: 0;
    width: 100%;
    height: 100%;
    margin: 0;
    opacity: 0;
    cursor: inherit;
  }
  .needs label:focus-within:has(:focus-visible) {
    outline: 2px solid var(--accent);
    outline-offset: 1px;
  }
  .heat {
    display: grid;
    grid-template-columns: auto 72px 1fr;
    align-items: center;
    gap: 4px 10px;
  }
  .heat label {
    color: var(--muted);
  }
  .heat input {
    box-sizing: border-box;
    min-width: 0;
    font: inherit;
    color: var(--text);
    padding: 4px 6px;
    background: var(--card);
    border: 1px solid var(--input-border);
    border-radius: 6px;
  }
  .heat input:focus-visible {
    outline: 2px solid var(--accent);
    outline-offset: -1px;
  }
  .heat p {
    grid-column: 1 / -1;
  }
  .note {
    color: var(--muted);
  }
  .bad {
    color: var(--bad);
  }
  ol,
  ul {
    margin: 0;
    padding: 0;
    list-style: none;
    display: flex;
    flex-direction: column;
    gap: 6px;
  }
  button {
    width: 100%;
    box-sizing: border-box;
    display: flex;
    flex-direction: column;
    gap: 2px;
    padding: 7px 9px;
    font: inherit;
    color: var(--text);
    text-align: left;
    background: none;
    border: 1px solid var(--card-line);
    border-radius: 8px;
    cursor: pointer;
  }
  button:hover {
    border-color: var(--accent);
  }
  button[aria-pressed='true'] {
    border-color: var(--accent);
    background: var(--accent-soft);
  }
  button:focus-visible {
    outline: 2px solid var(--accent);
    outline-offset: 1px;
  }
  .name {
    display: flex;
    align-items: center;
    gap: 8px;
    font-weight: 600;
    overflow-wrap: anywhere;
  }
  .best {
    padding: 0 7px;
    border-radius: 999px;
    font-size: 11px;
    background: var(--accent-fill);
    color: var(--on-accent);
  }
  /* The line says how well it stands the need; its dot shows it at a glance. */
  .reason {
    position: relative;
    padding-left: 13px;
  }
  .reason::before {
    content: '';
    position: absolute;
    left: 0;
    top: 0.45em;
    width: 7px;
    height: 7px;
    border-radius: 50%;
    background: var(--muted);
  }
  .reason.good::before {
    background: var(--ok);
  }
  .reason.fair::before {
    background: var(--warn);
  }
  .reason.poor::before {
    background: var(--bad);
  }
  .reason.unknown::before {
    background: none;
    border: 1px solid var(--muted);
    box-sizing: border-box;
  }
  .care {
    color: var(--muted);
  }
  .left-out {
    display: flex;
    flex-direction: column;
    gap: 4px;
  }
  .left-out ul {
    gap: 2px;
    color: var(--muted);
  }
</style>

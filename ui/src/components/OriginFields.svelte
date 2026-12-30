<script lang="ts">
  // Where an imported file comes from and what its license lets the user do
  // with it (F-709): the last fields of the import forms, and the form of
  // the list of imported files. The app cannot know either, so it asks.
  import { t } from '../lib/i18n/index.svelte';
  import { isDrawing, TEXT_CHARS, type Origin } from '../lib/menu/imports';

  let {
    origin,
    onchange,
    id,
    file,
  }: {
    origin: Origin;
    onchange: (change: Partial<Origin>) => void;
    id: string;
    /** The file by its name in the project. A part keeps the outlines of a drawing, and nothing of any other. */
    file: string;
  } = $props();
</script>

<div class="origin">
  {#each [['source', origin.source], ['license', origin.license]] as const as [field, text] (field)}
    <div class="field">
      <label for={`${id}-${field}`}>{t(`import.${field}`)}</label>
      <input
        id={`${id}-${field}`}
        type="text"
        data-optional=""
        autocomplete="off"
        spellcheck="false"
        maxlength={TEXT_CHARS}
        placeholder={t(`import.${field}Example`)}
        value={text}
        oninput={(event) => onchange({ [field]: event.currentTarget.value })}
      />
    </div>
  {/each}
  <label class="tick">
    <input type="checkbox" checked={origin.may_share} onchange={(event) => onchange({ may_share: event.currentTarget.checked })} />
    <span>{t('import.mayShare')}</span>
  </label>
  <p class="hint">{t(origin.may_share ? 'import.sharedHint' : isDrawing(file) ? 'drawing.keptHint' : 'import.keptHint')}</p>
</div>

<style>
  .origin {
    display: flex;
    flex-direction: column;
    gap: 8px;
  }
  .field {
    display: grid;
    grid-template-columns: var(--label, 64px) minmax(0, 1fr);
    align-items: center;
    gap: 2px 10px;
  }
  .field label {
    color: var(--muted);
  }
  input[type='text'] {
    min-width: 0;
    box-sizing: border-box;
    font: inherit;
    padding: 4px 8px;
    border: 1px solid var(--input-border);
    border-radius: 6px;
    background: var(--card);
    color: var(--text);
    scroll-margin-bottom: var(--foot, 0);
  }
  .tick {
    display: flex;
    align-items: baseline;
    gap: 6px;
  }
  .tick input {
    margin: 0;
    transform: translateY(1px);
  }
  .hint {
    margin: -4px 0 0;
    font-size: 11px;
    color: var(--muted);
  }
</style>

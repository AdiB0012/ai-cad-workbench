<script lang="ts">
  // What the core answered for an edit or its preview: the refusal, the
  // warnings, the measurements that say what changed (Appendix A, 2.2), and
  // the parts it moves (F-119). When not the input but the kernel or its
  // process failed, it offers a problem report (NF-16); two sides that meet
  // only along an edge are the input's.
  // Text from the core is shown as text, never as HTML (F-810).
  import type { EditResult } from '../lib/core';
  import { movedParts } from '../lib/assembly';
  import { touchingFaces } from '../lib/fixes';
  import { t } from '../lib/i18n/index.svelte';
  import { featureName, pathName, readable } from '../lib/names.svelte';
  import ReportLink from './ReportLink.svelte';

  let {
    result,
    layout = false,
  }: {
    result: EditResult;
    /** Whether the change is one of the layout: it then says so when it moves nothing. */
    layout?: boolean;
  } = $props();

  const BROKEN = ['KERNEL_FAILED', 'WORKER_CRASHED', 'LIMIT_EXCEEDED'];
  const broken = $derived(result.error !== null && BROKEN.includes(result.error.code) && touchingFaces(result.error).length === 0);

  const lines = $derived.by(() => {
    const out: { text: string; bad: boolean }[] = [];
    if (result.error) {
      const { part, feature, field } = result.error;
      const called = feature && (part ? featureName(part, feature) : readable(feature));
      const where = [called, field].filter(Boolean).join(' · ');
      const message = where ? `${result.error.message} (${where})` : result.error.message;
      out.push({ text: t('edit.refused', { message }), bad: true });
      return out;
    }
    for (const warning of result.warnings) {
      out.push({ text: t('edit.warning', { code: warning.code, message: warning.message ?? '' }), bad: true });
    }
    const m = result.measure;
    if (typeof m.volume_mm3 === 'number' && typeof m.volume_change_mm3 === 'number') {
      out.push({
        text: t('edit.volume', { volume: m.volume_mm3.toFixed(1), change: m.volume_change_mm3.toFixed(1) }),
        bad: false,
      });
    }
    if (Array.isArray(m.used_by)) {
      const used = m.used_by.map((user) => pathName(String(user)));
      // The layout may use it alone: then the line below says what it does.
      if (used.length > 0) out.push({ text: t('edit.usedBy', { features: used.join(', ') }), bad: false });
      else if (result.moves.length === 0) out.push({ text: t('edit.unused'), bad: false });
    }
    if (result.moves.length > 0) {
      out.push({ text: t('edit.moves', { parts: movedParts(result.moves) }), bad: false });
    } else if (layout) {
      out.push({ text: t('edit.movesNone'), bad: false });
    }
    return out;
  });
</script>

{#if lines.length > 0}
  <ul class="result" role="status">
    {#each lines as line, i (i)}
      <li class:bad={line.bad}>{line.text}</li>
    {/each}
  </ul>
{/if}
{#if broken}<ReportLink />{/if}

<style>
  .result {
    list-style: none;
    margin: 2px 0 0;
    padding: 0;
    font-size: 12px;
    color: var(--muted);
    overflow-wrap: anywhere;
  }
  .bad {
    color: var(--bad);
  }
</style>

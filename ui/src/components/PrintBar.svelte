<script lang="ts">
  // Print prep's tool bar above the plate, as the mockup draws it (spec
  // section 7, "Modes"): the steps of the part on the plate, from how it
  // prints best (F-505, F-506) to how its print fits (F-904). Plate arranges
  // the parts that are ready on plates (F-511), and Split prints one that is
  // too big in pieces (F-803).
  // "Open in Bambu Studio", "Print…" and "Mark as printed…" are not in the
  // mockup: with them no step needs another mode. While a build plate shows, its own bar
  // has them for all that lies on it.
  import { getContext } from 'svelte';
  import type { BarButton } from '../lib/bar-tools';
  import type { CoreState } from '../lib/core-state.svelte';
  import { t } from '../lib/i18n/index.svelte';
  import { partOnPlate, plateShown } from '../lib/print-prep';
  import { openInSlicerText } from '../lib/project-actions';
  import type { View } from '../lib/view.svelte';
  import ToolBar from './ToolBar.svelte';

  const core = getContext<CoreState>('core');
  const view = getContext<View>('view');

  const part = $derived(plateShown(core, view) ? null : partOnPlate(core, view));

  /** The buttons that speak of one part alone. */
  const ofPart = (id: string): BarButton[] => [
    { tool: 'export', action: `export.slicer.${id}`, name: t('prep.export') },
    { tool: 'open', action: `slicer.open.${id}`, name: openInSlicerText(core) },
    { tool: 'print', action: `print.dialog.${id}` },
    { tool: 'mark', action: `print.record.${id}` },
  ];
</script>

<ToolBar
  label={t('prep.tools')}
  buttons={[
    { tool: 'optimize', action: 'prep.optimize' },
    { tool: 'orient', action: 'prep.orient' },
    { tool: 'split', action: 'prep.split' },
    { tool: 'plate', action: 'prep.plate' },
    ...(part ? ofPart(part.id) : []),
    { tool: 'report', action: 'prep.report' },
  ]}
/>

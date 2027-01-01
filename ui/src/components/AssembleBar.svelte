<script lang="ts">
  // The tool bar of Assemble mode, with the six buttons of the mockup (F-111,
  // F-117) and Guides, which switches the lines of the skeleton in the view.
  // Place, Joint, Interface and Skeleton open their form in the project
  // panel, Interference shows which parts run into each other (F-112), and
  // Explode moves the parts apart in the view (F-109).
  import { t } from '../lib/i18n/index.svelte';
  import ToolBar from './ToolBar.svelte';
</script>

<ToolBar
  label={t('layout.bar')}
  buttons={[
    { tool: 'place', action: 'layout.addPlace' },
    { tool: 'joint', action: 'layout.joint' },
    { tool: 'interface', action: 'layout.interface' },
    { tool: 'skeleton', action: 'layout.addElement' },
    { tool: 'guides', action: 'layout.guides' },
    { tool: 'interference', action: 'layout.interference' },
    { tool: 'explode', action: 'layout.explode' },
  ]}
/>

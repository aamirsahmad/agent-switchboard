<script lang="ts">
	import { config, configState, updateConfig } from '#lib/config.svelte.js';
	import { sessionTitle } from '#lib/session-actions.svelte.js';
	import type { Entry } from '#lib/sessions.js';
	import { Button } from '#lib/components/ui/button/index.js';
	import PinIcon from '@lucide/svelte/icons/pin';

	let { entry }: { entry: Entry } = $props();
	const pinned = $derived(config.pinned_sessions.includes(entry.key));
	const action = $derived(pinned ? 'Unpin' : 'Pin');
	const label = $derived(sessionTitle(entry.key, entry.title));
</script>

<Button
	variant="ghost"
	size="icon"
	class={['size-10 sm:size-8', pinned ? 'text-foreground' : 'text-muted-foreground']}
	aria-label={`${action} ${label}`}
	title={entry.id ? `${action} session` : 'Waiting for a session ID'}
	disabled={!configState.loaded || configState.saving || !entry.id}
	onclick={() => updateConfig({ pin: { key: entry.key, pinned: !pinned } })}
>
	<PinIcon class={pinned ? 'fill-current' : ''} />
</Button>

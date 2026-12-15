<script lang="ts">
	import { page } from '$app/state';
	import type { Agent } from '#lib/api.svelte.js';
	import Chat from './chat.svelte';

	const params = $derived((page.shallow?.url ?? page.url).searchParams);
	// A chat starts from a run (new session) or from a saved session. When a
	// new session gets its ID, the address changes but `page.state.chat` keeps
	// the key, so the chat is not made again.
	const key = $derived(
		page.state.chat ?? params.get('run') ?? `${params.get('agent')}:${params.get('id')}`
	);
</script>

{#key key}
	<Chat
		chatKey={key}
		agent={params.get('agent') as Agent | null}
		sessionId={params.get('id')}
		runId={params.get('run') ? Number(params.get('run')) : null}
		searchQuery={params.get('q') ?? ''}
		searchHints={params.get('match') ?? ''}
	/>
{/key}

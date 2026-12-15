<script lang="ts">
	import { AGENTS, type Agent } from '#lib/api.svelte.js';

	let { agent, pulse = false }: { agent: Agent; pulse?: boolean } = $props();
	const info = $derived(AGENTS.find((a) => a.id === agent)!);
	const color = $derived(`var(--agent-${agent})`);
</script>

<span class="relative flex size-2 shrink-0" title={info.name}>
	{#if pulse}
		<span
			class="absolute inline-flex size-full animate-ping rounded-full opacity-75"
			style:background-color={color}
		></span>
	{/if}
	<span class="relative inline-flex size-2 rounded-full" style:background-color={color}></span>
</span>

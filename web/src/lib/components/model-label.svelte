<script lang="ts">
	import type { ModelInfo } from '#lib/api.svelte.js';

	let { info, full = false }: { info: ModelInfo; full?: boolean } = $props();
	const model = $derived(full ? info.model : info.model?.split('/').at(-1));
	const effort = $derived(info.effort === 'xhigh' ? 'extra high' : info.effort);
</script>

{#if model || full}
	<span class={['flex min-w-0 items-center gap-2 text-xs text-muted-foreground', full && 'flex-wrap']}>
		<span class={full ? 'wrap-anywhere' : 'truncate'} title={info.model}>
			<span class="sr-only">Model: </span>{model || 'Model not reported'}
		</span>
		{#if effort}
			<span class="shrink-0 border-l pl-2 font-medium text-foreground" title="Reasoning effort">
				<span class="sr-only">Reasoning effort: </span>{effort}{full ? ' effort' : ''}
			</span>
		{:else if full && model}
			<span class="border-l pl-2">Effort not reported</span>
		{/if}
	</span>
{/if}

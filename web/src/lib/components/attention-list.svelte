<script lang="ts">
	import type { Snippet } from 'svelte';
	import { CATEGORIES, type AttentionItem } from '#lib/attention.js';
	import SessionLabel from './session-label.svelte';

	let { items, empty, actions, onnavigate }: {
		items: AttentionItem[];
		empty: string;
		actions?: Snippet<[AttentionItem]>;
		onnavigate?: () => void;
	} = $props();
</script>

<ul class="divide-y">
	{#each items as item, i (item.entry.key)}
		{#if item.category !== items[i - 1]?.category}
			<li class="bg-muted/30 px-3 py-1 text-xs font-medium text-muted-foreground">
				{CATEGORIES[item.category]}
			</li>
		{/if}
		<li class="flex items-center gap-1 pr-1 hover:bg-foreground/5">
			<a
				class="flex min-w-0 flex-1 flex-col gap-1 py-2 pl-3 focus-visible:outline-2 focus-visible:-outline-offset-2"
				href={item.entry.href}
				onclick={onnavigate}
			>
				{#if item.pending}
					<span class="truncate text-xs text-muted-foreground" title={item.pending.summary}>
						{item.pending.summary || item.pending.name}
					</span>
				{/if}
				<SessionLabel entry={item.entry} detail={item.category === 'failed' ? item.entry.run?.detail : undefined} />
			</a>
			{@render actions?.(item)}
		</li>
	{:else}
		<li class="px-3 py-4 text-sm text-muted-foreground">{empty}</li>
	{/each}
</ul>

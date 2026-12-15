<script lang="ts">
	import { AGENTS, age, shortPath, type SnippetPart } from '#lib/api.svelte.js';
	import type { Entry } from '#lib/sessions.js';
	import AgentDot from './agent-dot.svelte';
	import ModelLabel from './model-label.svelte';
	import SessionStatus from './session-status.svelte';

	let { entry, snippet = [], detail, columns = false }: {
		entry: Entry;
		snippet?: SnippetPart[];
		detail?: string;
		columns?: boolean;
	} = $props();
	const name = $derived(AGENTS.find((a) => a.id === entry.agent)?.name);
	const path = $derived(shortPath(entry.cwd) || 'No directory');
</script>

{#snippet agent()}
	<span class="flex shrink-0 items-center gap-2">
		<AgentDot agent={entry.agent} />
		{name}
	</span>
{/snippet}

<span class="flex min-w-0 flex-1 flex-col gap-1">
	<span class="line-clamp-2 text-sm font-medium wrap-anywhere sm:line-clamp-1" title={entry.title}>
		{entry.title}
	</span>
	{#if detail}
		<span class="truncate text-xs text-destructive" title={detail}>{detail}</span>
	{/if}
	{#if snippet.length}
		<span class="line-clamp-2 text-xs wrap-anywhere text-muted-foreground">
			{#each snippet as part, i (i)}{#if part.hit}<mark
						class="rounded-xs bg-(--search-hit-bg) text-(--search-hit-fg)"
						>{part.text}</mark
					>{:else}{part.text}{/if}{/each}
		</span>
	{/if}
	<span class={['flex min-w-0 flex-col gap-1', columns && 'md:flex-row md:items-center md:gap-4']}>
		<span class={['flex min-w-0 items-center gap-2 text-xs text-muted-foreground', columns && 'md:order-last md:flex-1']}>
			<span class={['shrink-0', columns && 'md:hidden']}>{@render agent()}</span>
			<span class="truncate" title={entry.cwd}>{path}</span>
		</span>
		<ModelLabel info={entry} />
	</span>
</span>
{#if columns}
	<span class="hidden w-35 shrink-0 text-sm md:block">{@render agent()}</span>
{/if}
<span class={['flex shrink-0 flex-col items-end gap-1 sm:flex-row sm:items-center sm:gap-3', columns && 'md:w-36 md:justify-between']}>
	<SessionStatus status={entry.status} />
	<time
		datetime={new Date(entry.updated * 1000).toISOString()}
		title={new Date(entry.updated * 1000).toLocaleString()}
		class="text-right text-xs text-muted-foreground tabular-nums sm:w-10"
	>
		{age(entry.updated)}
	</time>
</span>

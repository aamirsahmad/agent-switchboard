<script lang="ts">
	import type { Block } from '#lib/api.svelte.js';
	import BlockView from '#lib/components/block-view.svelte';
	import * as Trace from '#lib/components/ui/trace/index.js';
	import { toolHeadline } from '#lib/tool-summary.js';
	import CircleIcon from '@lucide/svelte/icons/circle';
	import { useChatMemory } from '#lib/chat-memory.svelte.js';

	let { blocks }: { blocks: Block[] } = $props();

	const memory = useChatMemory();
	let localOpen = $state(false);
	const open = $derived(memory?.state.expanded[`tools:${blocks[0]?.id}`] ?? localOpen);

	const activeBlock = $derived(
		blocks.findLast((b) => b.tool?.state === 'running') ?? blocks.at(-1)
	);

	const status = $derived.by(() => {
		if (blocks.some((b) => b.tool?.state === 'running')) return 'running' as const;
		if (blocks.some((b) => b.tool?.state === 'error')) return 'error' as const;
		return undefined;
	});

	const headline = $derived(toolHeadline(activeBlock?.tool));
</script>

<Trace.Root>
	<Trace.Collapsible {open} onOpenChange={(value) => {
		localOpen = value;
		memory?.setOpen(`tools:${blocks[0]?.id}`, value);
	}}>
		<Trace.CollapsibleTrigger>
			<Trace.Line {status}>
				<Trace.Icon><CircleIcon class="size-2.5" /></Trace.Icon>
				<Trace.Title class="shrink-0 font-medium">{blocks.length} tool calls</Trace.Title>
				{#if headline}
					<Trace.Description class="min-w-0 shrink truncate">· {headline}</Trace.Description>
				{/if}
			</Trace.Line>
		</Trace.CollapsibleTrigger>
		<Trace.CollapsibleContent class="flex flex-col gap-2">
			{#if open}
				{#each blocks as block (block.id)}
					<BlockView {block} />
				{/each}
			{/if}
		</Trace.CollapsibleContent>
	</Trace.Collapsible>
</Trace.Root>

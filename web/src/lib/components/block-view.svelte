<script lang="ts">
	import type { Block } from '#lib/api.svelte.js';
	import * as Bubble from '#lib/components/ui/bubble/index.js';
	import * as CodeBlock from '#lib/components/ui/code-block/index.js';
	import * as Message from '#lib/components/ui/message/index.js';
	import * as Trace from '#lib/components/ui/trace/index.js';
	import { toolCommand, toolSummary } from '#lib/tool-summary.js';
	import BrainIcon from '@lucide/svelte/icons/brain';
	import FileIcon from '@lucide/svelte/icons/file-text';
	import GlobeIcon from '@lucide/svelte/icons/globe';
	import SearchIcon from '@lucide/svelte/icons/search';
	import TerminalIcon from '@lucide/svelte/icons/terminal';
	import WrenchIcon from '@lucide/svelte/icons/wrench';
	import { Streamdown } from 'svelte-streamdown';
	import { useChatMemory } from '#lib/chat-memory.svelte.js';

	let { block, forceOpen = false }: { block: Block; forceOpen?: boolean } = $props();
	const memory = useChatMemory();

	// `undefined` until the user opens or closes the block.
	let userOpen = $state<boolean>();
	// Reasoning is open while it streams. Tools are closed.
	const open = $derived(forceOpen || (memory?.state.expanded[block.id] ?? userOpen ??
		(block.kind === 'reasoning' && block.streaming)));
	function setOpen(value: boolean) {
		userOpen = value;
		memory?.setOpen(block.id, value);
	}

	const input = $derived((block.tool?.input ?? {}) as Record<string, unknown>);
	const command = $derived(toolCommand(block.tool));
	const summary = $derived(toolSummary(block.tool));

	const ToolIcon = $derived.by(() => {
		const name = block.tool?.name.toLowerCase() ?? '';
		if (command !== undefined) return TerminalIcon;
		if (/search|grep|glob|find/.test(name)) return SearchIcon;
		if (/web|fetch|browser/.test(name)) return GlobeIcon;
		if (/read|write|edit|patch|file|view/.test(name)) return FileIcon;
		return WrenchIcon;
	});

	const inputText = $derived(
		command ?? (typeof block.tool?.input === 'string' ? block.tool.input : JSON.stringify(input, null, 2))
	);
</script>

{#if block.kind === 'user'}
	<Message.Root align="end">
		<Message.Content>
			<Bubble.Root align="end" variant="muted">
				<Bubble.Content class="wrap-break-word whitespace-pre-wrap">{block.text}</Bubble.Content>
			</Bubble.Root>
		</Message.Content>
	</Message.Root>
{:else if block.kind === 'text'}
	<div class="min-w-0 text-sm leading-relaxed wrap-break-word [&_h1]:text-xl [&_h2]:text-lg [&_h3]:text-base">
		<Streamdown content={block.text} baseTheme="shadcn" parseIncompleteMarkdown={block.streaming} />
	</div>
{:else if block.kind === 'reasoning'}
	<Trace.Root>
		<Trace.Collapsible {open} onOpenChange={setOpen}>
			<Trace.CollapsibleTrigger>
				<Trace.Line status={block.streaming ? 'running' : undefined}>
					<Trace.Icon><BrainIcon /></Trace.Icon>
					<Trace.Title>{block.streaming ? 'Thinking' : 'Thought'}</Trace.Title>
				</Trace.Line>
			</Trace.CollapsibleTrigger>
			<Trace.CollapsibleContent class="text-sm whitespace-pre-wrap">{block.text}</Trace.CollapsibleContent>
		</Trace.Collapsible>
	</Trace.Root>
{:else if block.kind === 'tool' && block.tool}
	{@const tool = block.tool}
	<Trace.Root>
		<Trace.Collapsible {open} onOpenChange={setOpen}>
			<Trace.CollapsibleTrigger>
				<Trace.Line status={tool.state === 'done' ? undefined : tool.state}>
					<Trace.Icon><ToolIcon /></Trace.Icon>
					<Trace.Title class="shrink-0 font-medium">{tool.name}</Trace.Title>
					<Trace.Description class="min-w-0 shrink truncate">{summary}</Trace.Description>
				</Trace.Line>
			</Trace.CollapsibleTrigger>
			<Trace.CollapsibleContent class="flex flex-col gap-2">
				<!-- Make the content only when it is open. A long session has many tool calls. -->
				{#if open}
					<CodeBlock.Root size="sm">
						<CodeBlock.Content wrap class="max-h-48" code={inputText} />
					</CodeBlock.Root>
					{#if tool.output}
						<CodeBlock.Root size="sm" variant={tool.state === 'error' ? 'destructive' : 'default'}>
							<CodeBlock.Content wrap class="max-h-72" code={tool.output} />
						</CodeBlock.Root>
					{/if}
				{/if}
			</Trace.CollapsibleContent>
		</Trace.Collapsible>
	</Trace.Root>
{:else if block.kind === 'notice'}
	<p class="rounded-lg border border-destructive/30 px-3 py-2 text-sm whitespace-pre-wrap text-destructive">
		{block.text}
	</p>
{/if}

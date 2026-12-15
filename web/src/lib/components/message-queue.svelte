<script lang="ts">
	import { MODES, type MessageQueue, type Mode, type QueuedMessage } from '#lib/api.svelte.js';
	import { effortLabel } from '#lib/presets.js';
	import { updateQueue, type QueuePatch } from '#lib/queues.svelte.js';
	import { queueStatus } from '#lib/queues.js';
	import { Button } from '#lib/components/ui/button/index.js';
	import { Badge } from '#lib/components/ui/badge/index.js';
	import { Textarea } from '#lib/components/ui/textarea/index.js';
	import ArrowUpIcon from '@lucide/svelte/icons/arrow-up';
	import ArrowDownIcon from '@lucide/svelte/icons/arrow-down';
	import PencilIcon from '@lucide/svelte/icons/pencil';
	import XIcon from '@lucide/svelte/icons/x';
	import PauseIcon from '@lucide/svelte/icons/pause';
	import PlayIcon from '@lucide/svelte/icons/play';

	let { queue }: { queue: MessageQueue } = $props();
	let busy = $state(false);
	let error = $state('');
	let editing = $state<number>();
	let text = $state('');
	let mode = $state<Mode>('edit');

	async function change(patch: QueuePatch) {
		if (busy) return;
		busy = true;
		error = '';
		try {
			await updateQueue(queue.id, patch);
			if (patch.edit || patch.remove === editing) editing = undefined;
		} catch (e) {
			error = (e as Error).message;
		} finally {
			busy = false;
		}
	}

	async function edit(item: QueuedMessage) {
		if (busy) return;
		busy = true;
		error = '';
		try {
			const paused = await updateQueue(queue.id, { paused: true });
			if (!paused.items.some((entry) => entry.id === item.id)) {
				error = 'This message has already started. The remaining queue is paused.';
				return;
			}
			editing = item.id;
			text = item.prompt;
			mode = item.mode;
		} catch (e) {
			error = (e as Error).message;
		} finally {
			busy = false;
		}
	}
</script>

{#if queue.items.length || queue.paused || error}
	<section aria-label="Message queue" class="overflow-hidden rounded-lg border bg-card text-card-foreground">
		<div class="flex items-center gap-2 border-b px-3 py-2">
			<h2 class="text-xs font-semibold whitespace-nowrap">Queued messages</h2>
			<Badge variant="secondary" class="rounded-md tabular-nums">{queue.items.length}</Badge>
			<span class={['text-xs', queue.restored ? 'font-medium text-foreground' : 'hidden text-muted-foreground sm:inline']}>{queueStatus(queue)}</span>
			<Button
				variant="ghost"
				size="sm"
				class="ml-auto"
				disabled={busy}
				onclick={() => change({ paused: !queue.paused })}
			>
				{#if queue.paused}<PlayIcon /> Resume queue{:else}<PauseIcon /> Pause queue{/if}
			</Button>
		</div>
		{#if queue.error || error}
			<p role="alert" class="px-3 py-2 text-xs whitespace-pre-wrap text-destructive">{error || queue.error}</p>
		{/if}
		<ol class="max-h-52 divide-y overflow-y-auto">
			{#each queue.items as item, index (item.id)}
				<li class="px-3 py-2">
					{#if editing === item.id}
						<form class="grid gap-2" onsubmit={(e) => {
							e.preventDefault();
							if (text.trim()) void change({ edit: { id: item.id, prompt: text.trim(), mode, model: item.model, effort: item.effort } });
						}}>
							<p class="text-xs text-muted-foreground">Queue paused while editing. Resume when ready.</p>
							<Textarea bind:value={text} aria-label="Edit queued message" rows={2} class="text-sm" />
							<div class="flex flex-wrap items-center gap-2">
								<select bind:value={mode} aria-label="Queued permission mode" class="mr-auto rounded border bg-background px-2 py-1 text-xs">
									{#each MODES as mode}<option value={mode.id}>{mode.name}</option>{/each}
								</select>
								<Button variant="ghost" size="sm" onclick={() => (editing = undefined)}>Cancel edit</Button>
								<Button type="submit" size="sm" disabled={busy || !text.trim()}>Save message</Button>
							</div>
						</form>
					{:else}
						<div class="flex items-start gap-2">
							<span class="pt-0.5 text-xs text-muted-foreground tabular-nums">{index + 1}.</span>
							<div class="min-w-0 flex-1">
								<p class="line-clamp-2 text-sm whitespace-pre-wrap wrap-anywhere" title={item.prompt}>{item.prompt}</p>
								<p class="mt-1 text-xs text-muted-foreground">{MODES.find((mode) => mode.id === item.mode)?.name}{#if item.model} · {item.model}{/if}{#if item.effort} · {effortLabel(item.effort)}{/if}</p>
							</div>
							<div class="flex shrink-0 items-center">
								<Button variant="ghost" size="icon-sm" disabled={busy || index === 0} aria-label={`Move queued message ${index + 1} up`} title="Move up" onclick={() => change({ move: { id: item.id, before: queue.items[index - 1].id } })}><ArrowUpIcon /></Button>
								<Button variant="ghost" size="icon-sm" disabled={busy || index === queue.items.length - 1} aria-label={`Move queued message ${index + 1} down`} title="Move down" onclick={() => change({ move: { id: item.id, before: queue.items[index + 2]?.id } })}><ArrowDownIcon /></Button>
								<Button variant="ghost" size="icon-sm" disabled={busy} aria-label={`Edit queued message ${index + 1}`} title="Edit" onclick={() => edit(item)}><PencilIcon /></Button>
								<Button variant="ghost" size="icon-sm" disabled={busy} aria-label={`Remove queued message ${index + 1}`} title="Remove" onclick={() => change({ remove: item.id })}><XIcon /></Button>
							</div>
						</div>
					{/if}
				</li>
			{:else}
				<li class="px-3 py-2 text-xs text-muted-foreground">No pending messages.</li>
			{/each}
		</ol>
	</section>
{/if}

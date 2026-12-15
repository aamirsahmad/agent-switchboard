<script lang="ts">
	import { shortPath } from '#lib/api.svelte.js';
	import { config } from '#lib/config.svelte.js';
	import { directory } from '#lib/directory.svelte.js';
	import type { Entry } from '#lib/sessions.js';
	import { createdWorktree, removeCommand, runsInCheckout } from '#lib/worktrees.js';
	import CopyIcon from '@lucide/svelte/icons/clipboard-copy';

	let { entry }: { entry?: Entry } = $props();

	const busy = $derived(runsInCheckout(directory.entries, entry?.project?.worktree, entry?.key));
	const worktree = $derived(createdWorktree(config.worktrees, entry?.project));
	let copied = $state('');

	async function copy(path: string) {
		try {
			await navigator.clipboard.writeText(removeCommand(path));
			copied = 'Copied.';
		} catch {
			copied = 'Could not copy.';
		}
	}
</script>

{#if busy.length}
	<p role="status" class="text-xs text-amber-600 dark:text-amber-400">
		{busy.length === 1 ? 'Another Switchboard run is' : `${busy.length} Switchboard runs are`} active in this checkout.
		Changes can conflict.
	</p>
{/if}
{#if worktree}
	<p class="flex min-w-0 items-center gap-2 text-xs text-muted-foreground">
		<span class="truncate" title={worktree}>Switchboard worktree: {shortPath(worktree)}</span>
		<button
			type="button"
			class="flex shrink-0 items-center gap-1 rounded px-1 hover:text-foreground"
			title={removeCommand(worktree)}
			onclick={() => copy(worktree)}
		>
			<CopyIcon class="size-3.5" />{copied || 'Copy remove command'}
		</button>
	</p>
{/if}

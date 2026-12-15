<script lang="ts">
	import { goto } from '$app/navigation';
	import { Command, Dialog } from 'bits-ui';
	import SearchIcon from '@lucide/svelte/icons/search';
	import XIcon from '@lucide/svelte/icons/x';
	import { config } from '#lib/config.svelte.js';
	import { directory } from '#lib/directory.svelte.js';
	import SessionLabel from './session-label.svelte';

	let query = $state('');
	let input = $state<HTMLInputElement | null>(null);
	let previous: HTMLElement | null;

	const matches = $derived.by(() => {
		const terms = query.toLowerCase().trim().split(/\s+/);
		const pins = new Set(config.pinned_sessions);
		// Search the whole directory, but mount only the best matches in large histories.
		return (directory.entries ?? [])
			.filter((entry) => {
				const text = [entry.title, entry.cwd, entry.key, entry.model, entry.effort].join(' ').toLowerCase();
				return terms.every((term) => text.includes(term));
			})
			.sort((a, b) => Number(pins.has(b.key)) - Number(pins.has(a.key)))
			.slice(0, 40);
	});
</script>

<Dialog.Root bind:open={directory.switcher}>
	<Dialog.Portal>
		<Dialog.Overlay class="fixed inset-0 z-50 bg-black/40" />
		<Dialog.Content
			class="fixed top-[clamp(6dvh,50dvh-18rem,22dvh)] left-1/2 z-50 flex max-h-[88dvh] w-[min(38rem,94vw)] -translate-x-1/2 flex-col overflow-hidden rounded-lg bg-popover text-popover-foreground shadow-sm ring-1 ring-border motion-safe:animate-in motion-safe:fade-in motion-safe:duration-150"
			onOpenAutoFocus={(event) => {
				event.preventDefault();
				previous = document.activeElement as HTMLElement;
				input?.focus();
			}}
			onCloseAutoFocus={(event) => {
				event.preventDefault();
				query = '';
				previous?.focus();
			}}
		>
			<Command.Root label="Switch session" shouldFilter={false} loop vimBindings={false} class="flex min-h-0 flex-col">
				<div class="flex items-center justify-between px-4 pt-2">
					<Dialog.Title class="text-sm font-semibold">Switch session</Dialog.Title>
					<Dialog.Close aria-label="Close" class="rounded-md p-2 hover:bg-muted">
						<XIcon class="size-4" />
					</Dialog.Close>
				</div>
				<div class="flex items-center gap-2 border-b px-4 focus-within:border-ring">
					<SearchIcon class="size-4 shrink-0 text-muted-foreground" />
					<Command.Input
						bind:ref={input}
						bind:value={query}
						placeholder="Title, agent or directory"
						class="h-11 min-w-0 flex-1 text-base outline-none sm:text-sm"
					/>
				</div>
				<Command.List class="max-h-[min(55dvh,28rem)] overflow-y-auto p-1">
					<Command.Viewport>
						{#if directory.error}
							<p role="alert" class="p-3 text-sm text-destructive">{directory.error}</p>
						{:else if !matches.length}
							<p role="status" class="p-3 text-sm text-muted-foreground">
								{directory.entries ? 'No matching sessions.' : 'Loading sessions...'}
							</p>
						{/if}
						{#each matches as entry (entry.key)}
							<Command.Item
								value={entry.key}
								onSelect={() => {
									directory.switcher = false;
									void goto(entry.href);
								}}
								class="flex cursor-pointer items-center gap-3 rounded-md border-l-2 border-transparent px-3 py-2 data-selected:border-primary data-selected:bg-foreground/10"
							>
								<SessionLabel {entry} />
							</Command.Item>
						{/each}
					</Command.Viewport>
				</Command.List>
			</Command.Root>
			<Dialog.Description class="flex gap-4 border-t px-4 py-3 text-xs text-muted-foreground max-sm:sr-only">
				<span><kbd class="text-foreground">↑↓</kbd> Navigate</span>
				<span><kbd class="text-foreground">Enter</kbd> Open</span>
				<span><kbd class="text-foreground">Esc</kbd> Close</span>
			</Dialog.Description>
		</Dialog.Content>
	</Dialog.Portal>
</Dialog.Root>

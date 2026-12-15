<script lang="ts">
	import { Popover } from 'bits-ui';
	import BellIcon from '@lucide/svelte/icons/bell';
	import { directory } from '#lib/directory.svelte.js';
	import { Button } from '#lib/components/ui/button/index.js';
	import { Badge } from '#lib/components/ui/badge/index.js';
	import AttentionList from './attention-list.svelte';

	let open = $state(false);
	const count = $derived(directory.attention.length);
	const label = $derived(count === 1 ? '1 session needs attention' : `${count} sessions need attention`);
</script>

<Popover.Root bind:open>
	<Popover.Trigger>
		{#snippet child({ props })}
			<Button {...props} aria-label={label} title={label} variant="ghost" size="icon" class="relative">
				<BellIcon />
				{#if count}
					<Badge
						aria-hidden="true"
						class="absolute -top-1 -right-1 h-4 min-w-4 bg-destructive px-1 text-[10px] text-destructive-foreground tabular-nums ring-2 ring-background"
					>
						{count}
					</Badge>
				{/if}
			</Button>
		{/snippet}
	</Popover.Trigger>
	<Popover.Portal>
		<Popover.Content
			align="end"
			sideOffset={6}
			class="z-50 flex max-h-[min(28rem,var(--bits-popover-content-available-height))] w-[min(22rem,calc(100vw-1rem))] flex-col overflow-hidden rounded-lg bg-popover text-popover-foreground shadow-md ring-1 ring-foreground/10"
		>
			<div class="flex items-center justify-between border-b px-3 py-2">
				<h2 class="text-sm font-semibold">Needs attention</h2>
				<a href="/#attention" class="text-xs text-muted-foreground hover:text-foreground" onclick={() => (open = false)}>
					Open inbox
				</a>
			</div>
			<div class="min-h-0 overflow-y-auto">
				<AttentionList
					items={directory.attention}
					empty="No questions, approvals, results, or failures."
					onnavigate={() => (open = false)}
				/>
			</div>
		</Popover.Content>
	</Popover.Portal>
</Popover.Root>

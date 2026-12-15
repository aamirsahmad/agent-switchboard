<script lang="ts">
	import BellIcon from '@lucide/svelte/icons/bell';
	import { directory } from '#lib/directory.svelte.js';
	import { Button } from '#lib/components/ui/button/index.js';
	import { Badge } from '#lib/components/ui/badge/index.js';

	const count = $derived(directory.attention.length);
	const label = $derived(count === 1 ? '1 session needs attention' : `${count} sessions need attention`);
</script>

<Button
	href="/#attention"
	aria-label={label}
	title={label}
	variant="ghost"
	size="icon"
	class="relative"
>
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

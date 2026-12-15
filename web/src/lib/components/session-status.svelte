<script lang="ts">
	import { Badge } from '#lib/components/ui/badge/index.js';
	import { STATUS, type Status } from '#lib/sessions.js';
	import CircleAlertIcon from '@lucide/svelte/icons/circle-alert';
	import CheckIcon from '@lucide/svelte/icons/check';
	import SquareIcon from '@lucide/svelte/icons/square';

	let { status }: { status: Status } = $props();

	const icons = { error: CircleAlertIcon, done: CheckIcon, stopped: SquareIcon };
</script>

<Badge
	variant={status === 'error' ? 'destructive' : 'secondary'}
	class={[
		'h-6 gap-1.5 rounded-md px-1.5 text-xs',
		status === 'running' && 'bg-emerald-500/10 text-emerald-800 dark:text-emerald-300',
		status === 'idle' && 'bg-transparent font-normal text-muted-foreground',
		status === 'error' && 'text-foreground'
	]}
>
	{#if status === 'running'}
		<span class="size-1.5 rounded-full bg-current"></span>
	{:else if status !== 'idle'}
		{@const Icon = icons[status]}
		<Icon class={status === 'error' ? 'text-destructive' : 'text-muted-foreground'} />
	{/if}
	{STATUS[status]}
</Badge>

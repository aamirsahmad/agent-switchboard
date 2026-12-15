<script lang="ts">
	import { goto } from '$app/navigation';
	import {
		AGENTS,
		api,
		shortPath,
		type Agent,
		type Mode,
		type Run
	} from '#lib/api.svelte.js';
	import AttentionBell from '#lib/components/attention-bell.svelte';
	import { directory } from '#lib/directory.svelte.js';
	import AgentDot from '#lib/components/agent-dot.svelte';
	import Composer from '#lib/components/composer.svelte';
	import DirInput from '#lib/components/dir-input.svelte';
	import { Button } from '#lib/components/ui/button/index.js';
	import ArrowLeftIcon from '@lucide/svelte/icons/arrow-left';

	let agent = $state<Agent>((localStorage.getItem('agent') as Agent | null) ?? 'claude');
	let cwd = $state(shortPath(localStorage.getItem('cwd') ?? ''));
	let error = $state('');

	// Offer the directories of the saved sessions, newest first.
	const dirs = $derived([...new Set(directory.entries?.map((s) => s.cwd).filter(Boolean))].slice(0, 50));

	async function start(prompt: string, mode: Mode) {
		error = '';
		try {
			const run = await api<Run>('/runs', { agent, cwd: cwd.trim(), prompt, mode });
			localStorage.setItem('agent', agent);
			localStorage.setItem('cwd', cwd.trim());
			await goto(`/chat?run=${run.id}`);
			return true;
		} catch (e) {
			error = (e as Error).message;
			return false;
		}
	}
</script>

<main
	class="flex h-dvh flex-col gap-5 overflow-y-auto px-4 pt-[calc(env(safe-area-inset-top)+0.75rem)] pb-[calc(env(safe-area-inset-bottom)+1rem)]"
>
	<header class="flex items-center gap-2">
		<Button href="/" variant="ghost" size="icon-sm" aria-label="Back to sessions"><ArrowLeftIcon /></Button>
		<h1 class="mr-auto text-lg font-semibold">New session</h1>
		<AttentionBell />
	</header>

	<section class="flex flex-col gap-2">
		<h2 class="text-sm font-medium">Agent</h2>
		<div class="flex gap-2" role="group" aria-label="Agent">
			{#each AGENTS as a (a.id)}
				<Button
					variant={agent === a.id ? 'secondary' : 'outline'}
					size="sm"
					aria-pressed={agent === a.id}
					onclick={() => (agent = a.id)}
				>
					<AgentDot agent={a.id} />
					{a.name}
				</Button>
			{/each}
		</div>
	</section>

	<section class="flex flex-col gap-2">
		<label for="cwd" class="text-sm font-medium">Directory</label>
		<DirInput id="cwd" bind:value={cwd} recent={dirs} placeholder="~/dev/project" />
	</section>

	<section class="flex flex-col gap-2">
		<h2 class="text-sm font-medium">First message</h2>
		<Composer placeholder="What must the agent do?" onsend={start} />
		{#if error}<p class="text-sm text-destructive">{error}</p>{/if}
	</section>
</main>

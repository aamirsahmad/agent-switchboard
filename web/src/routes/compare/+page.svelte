<script lang="ts">
	import { replaceState } from '$app/navigation';
	import { page } from '$app/state';
	import { MediaQuery } from 'svelte/reactivity';
	import type { Agent } from '#lib/api.svelte.js';
	import { directory } from '#lib/directory.svelte.js';
	import { comparePane, parseCompareTarget, type ComparePane } from '#lib/session-actions.js';
	import { sessionTitle } from '#lib/session-actions.svelte.js';
	import { Button } from '#lib/components/ui/button/index.js';
	import ArrowLeftIcon from '@lucide/svelte/icons/arrow-left';
	import Chat from '../chat/chat.svelte';

	const PANES: ComparePane[] = ['a', 'b'];

	const url = $derived(page.shallow?.url ?? page.url);
	const focus = $derived(comparePane(url.searchParams));
	const targets = $derived({
		a: parseCompareTarget(url.searchParams.get('a')),
		b: parseCompareTarget(url.searchParams.get('b'))
	});
	// Like the chat page: a new session ID changes the address, not the pane.
	const keys = $derived({
		a: page.state.compare?.a ?? url.searchParams.get('a'),
		b: page.state.compare?.b ?? url.searchParams.get('b')
	});
	const desktop = new MediaQuery('min-width: 48rem');

	function title(pane: ComparePane) {
		const key = url.searchParams.get(pane) ?? '';
		return sessionTitle(key, directory.entries?.find((e) => e.key === key)?.title ?? '') || key;
	}

	function setFocus(pane: ComparePane) {
		if (pane === focus) return;
		const next = new URL(url.href);
		if (pane === 'b') next.searchParams.set('focus', 'b');
		else next.searchParams.delete('focus');
		replaceState(next, { ...page.state });
	}

	function rekey(pane: ComparePane, agent: Agent, id: string) {
		const next = new URL(url.href);
		const key = keys[pane] ?? undefined;
		next.searchParams.set(pane, `${agent}:${id}`);
		replaceState(next, { ...page.state, compare: { ...page.state.compare, [pane]: key } });
	}
</script>

<svelte:head><title>Compare · Agent Switchboard</title></svelte:head>

{#if !targets.a || !targets.b}
	<main class="mx-auto flex h-dvh max-w-sm flex-col justify-center gap-4 p-6">
		<p class="text-sm text-muted-foreground">
			Compare needs two saved sessions. Open a chat, then use “Compare with…” in the palette.
		</p>
		<Button href="/" variant="outline">Back to sessions</Button>
	</main>
{:else}
	<div class="flex h-dvh flex-col">
		<nav
			class="flex items-center gap-2 border-b px-2 pt-[calc(env(safe-area-inset-top)+0.5rem)] pb-2 md:hidden"
			aria-label="Compared sessions"
		>
			<Button href="/" variant="ghost" size="icon-sm" aria-label="Back to sessions"><ArrowLeftIcon /></Button>
			<div class="flex min-w-0 flex-1 rounded-md bg-muted p-0.5" role="group" aria-label="Shown session">
				{#each PANES as pane (pane)}
					<button
						type="button"
						aria-pressed={focus === pane}
						class="flex min-h-9 min-w-0 flex-1 items-center gap-1.5 rounded px-2 text-xs text-muted-foreground aria-pressed:bg-background aria-pressed:text-foreground aria-pressed:shadow-sm"
						onclick={() => setFocus(pane)}
					>
						<span class="font-semibold">{pane.toUpperCase()}</span>
						<span class="truncate">{title(pane)}</span>
					</button>
				{/each}
			</div>
		</nav>
		<div class="grid min-h-0 flex-1 grid-rows-1 md:grid-cols-2 md:divide-x">
			{#each PANES as pane (pane)}
				{@const target = targets[pane]!}
				<!-- Both panes stay mounted on mobile, so drafts and scroll survive the toggle. -->
				<section
					class={['col-start-1 row-start-1 flex min-h-0 min-w-0 flex-col md:col-start-auto',
						focus !== pane && 'max-md:invisible']}
					aria-label={`Session ${pane.toUpperCase()}`}
					onfocusin={() => setFocus(pane)}
					onpointerdown={() => setFocus(pane)}
				>
					{#key keys[pane]}
						<Chat
							chatKey={`compare:${pane}:${keys[pane]}`}
							agent={target.agent}
							sessionId={target.id}
							runId={null}
							label={pane.toUpperCase()}
							active={focus === pane}
							hidden={!desktop.current && focus !== pane}
							onsession={(agent, id) => rekey(pane, agent, id)}
						/>
					{/key}
				</section>
			{/each}
		</div>
	</div>
{/if}

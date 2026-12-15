<script lang="ts">
	import { AGENTS, api, type Agent, type SearchResult } from '#lib/api.svelte.js';
	import { config } from '#lib/config.svelte.js';
	import { STATUS, savedEntry, sessionKey, type Entry } from '#lib/sessions.js';
	import AgentDot from '#lib/components/agent-dot.svelte';
	import SessionLabel from '#lib/components/session-label.svelte';
	import { Button } from '#lib/components/ui/button/index.js';
	import * as Card from '#lib/components/ui/card/index.js';
	import { Input } from '#lib/components/ui/input/index.js';
	import * as Select from '#lib/components/ui/select/index.js';
	import SearchIcon from '@lucide/svelte/icons/search';
	import PinButton from './pin-button.svelte';

	let { entries }: { entries: Entry[] } = $props();
	const PAGE = 60;
	const filters: Record<string, string> = { all: 'All statuses', ...STATUS, pinned: 'Pinned' };
	let agent = $state<Agent | 'all'>('all');
	let filter = $state('all');
	let query = $state('');
	let limit = $state(PAGE);
	let result = $state.raw<SearchResult & { path: string }>();
	let error = $state('');

	const searchPath = $derived(
		query.trim()
			? `/search?q=${encodeURIComponent(query.trim())}${agent === 'all' ? '' : `&agent=${agent}`}`
			: ''
	);

	$effect(() => {
		const path = searchPath;
		error = '';
		if (!path) return;
		let current = true;
		const timer = setTimeout(async () => {
			try {
				const found = await api<SearchResult>(path);
				if (current) result = { ...found, path };
			} catch (e) {
				if (current) error = (e as Error).message;
			}
		}, 150);
		return () => {
			current = false;
			clearTimeout(timer);
		};
	});

	const searching = $derived(searchPath && result?.path !== searchPath);
	const filtered = $derived(Boolean(searchPath) || agent !== 'all' || filter !== 'all');

	function clearFilters() {
		query = '';
		agent = 'all';
		filter = 'all';
		limit = PAGE;
	}

	const found = $derived.by(() => {
		const matches = (entry: Entry) =>
			(agent === 'all' || entry.agent === agent) &&
			(filter === 'all' || filter === entry.status ||
				(filter === 'pinned' && config.pinned_sessions.includes(entry.key)));
		if (!searchPath) return entries.filter(matches).map((entry) => ({ entry, snippet: [] }));
		if (!result || searching) return [];
		const byKey = new Map(entries.map((entry) => [entry.key, entry]));
		return result.hits
			.map(({ session, snippet }) => ({
				entry: byKey.get(sessionKey(session)) ?? savedEntry(session),
				snippet
			}))
			.filter(({ entry }) => matches(entry));
	});
</script>

<Card.Root class="gap-0 rounded-lg pb-0 ring-border">
	<Card.Header class="grid-cols-2 gap-3 border-b px-3 sm:grid-cols-[1fr_10rem_10rem] sm:px-4 md:grid-cols-[1fr_9.5rem_11.75rem]">
		<div class="col-span-2 grid min-w-0 gap-2 sm:col-span-1">
			<label for="session-search" class="text-xs font-medium">Search sessions</label>
			<div class="relative">
				<SearchIcon class="pointer-events-none absolute top-1/2 left-3 size-4 -translate-y-1/2 text-muted-foreground" />
				<Input
					id="session-search"
					bind:value={query}
					type="search"
					placeholder="Titles and messages"
					class="h-10 pl-9 sm:h-9"
					oninput={() => (limit = PAGE)}
				/>
			</div>
		</div>
		<div class="grid gap-2">
			<label for="agent-filter" class="text-xs font-medium">Agent</label>
			<Select.Root
				type="single"
				value={agent}
				allowDeselect={false}
				onValueChange={(value) => {
					agent = value as Agent | 'all';
					limit = PAGE;
				}}
			>
				<Select.Trigger id="agent-filter" aria-label="Filter by agent" class="w-full text-xs data-[size=default]:h-10 sm:text-sm sm:data-[size=default]:h-9">
					{#if agent !== 'all'}<span class="hidden sm:block"><AgentDot {agent} /></span>{/if}
					{AGENTS.find((a) => a.id === agent)?.name ?? 'All agents'}
				</Select.Trigger>
				<Select.Content class="data-open:animate-none data-closed:animate-none">
					<Select.Item value="all">All agents</Select.Item>
					{#each AGENTS as a (a.id)}
						<Select.Item value={a.id} label={a.name}><AgentDot agent={a.id} /> {a.name}</Select.Item>
					{/each}
				</Select.Content>
			</Select.Root>
		</div>
		<div class="grid gap-2">
			<label for="status-filter" class="text-xs font-medium">Status</label>
			<Select.Root
				type="single"
				bind:value={filter}
				allowDeselect={false}
				onValueChange={() => (limit = PAGE)}
			>
				<Select.Trigger id="status-filter" aria-label="Filter by status" class="w-full text-xs data-[size=default]:h-10 sm:text-sm sm:data-[size=default]:h-9">
					{filters[filter]}
				</Select.Trigger>
				<Select.Content class="data-open:animate-none data-closed:animate-none">
					{#each Object.entries(filters) as [value, label] (value)}
						<Select.Item {value} {label} />
					{/each}
				</Select.Content>
			</Select.Root>
		</div>
	</Card.Header>
	<Card.Content class="px-0">
		{#if filtered}
			<div class="flex items-center justify-between gap-2 border-b bg-muted/50 px-3 py-1 text-xs sm:px-4">
				<span role="status" class="tabular-nums">
					{#if error}
						Search unavailable
					{:else if searching}
						Searching...
					{:else}
						{found.length} {found.length === 1 ? 'match' : 'matches'}
					{/if}
				</span>
				<Button variant="ghost" size="sm" onclick={clearFilters}>Clear filters</Button>
			</div>
		{/if}
		{#if error}
			<p class="p-5 text-sm text-destructive" role="alert">{error}</p>
		{:else if searching}
			<div class="h-16 border-b bg-muted/30" aria-hidden="true"></div>
		{:else if !filtered && !entries.length}
			<div class="flex flex-wrap items-center justify-between gap-3 p-4">
				<p class="text-sm text-muted-foreground">No sessions yet.</p>
				<Button href="/new" variant="outline">Start a session</Button>
			</div>
		{:else if !found.length}
			<p class="p-4 text-sm text-muted-foreground" role="status">
				{searchPath && result?.indexing ? 'Indexing sessions. Try again in a moment.' : 'No sessions found.'}
			</p>
		{:else}
			<ul class="divide-y">
				{#each found.slice(0, limit) as { entry, snippet } (entry.key)}
					<li class="flex items-center gap-1 pr-1 transition-colors hover:bg-foreground/5 sm:gap-4 sm:pr-3">
						<a
							href={entry.href}
							class="flex min-w-0 flex-1 items-center gap-2 py-3 pl-3 focus-visible:outline-2 focus-visible:-outline-offset-2 sm:gap-6 sm:pl-4"
						>
							<SessionLabel {entry} {snippet} columns />
						</a>
						<PinButton {entry} />
					</li>
				{/each}
			</ul>
			{#if found.length > limit}
				<div class="p-4">
					<Button variant="outline" class="w-full" onclick={() => (limit += PAGE)}>
						Show more ({found.length - limit})
					</Button>
				</div>
			{/if}
		{/if}
	</Card.Content>
</Card.Root>

<script lang="ts">
	import type { Snippet } from 'svelte';
	import { AGENTS, api, shortPath, type Agent, type SearchResult, type SnippetPart } from '#lib/api.svelte.js';
	import { config } from '#lib/config.svelte.js';
	import { groupProjects, readPreferences, savePreferences, searchHref, type Checkout } from '#lib/projects.js';
	import { matchesTagFilters, mergeSearchHits, parseSearchQuery } from '#lib/session-actions.js';
	import { customTitle, isArchived, sessionTags } from '#lib/session-actions.svelte.js';
	import { STATUS, savedEntry, sessionKey, type Entry } from '#lib/sessions.js';
	import AgentDot from '#lib/components/agent-dot.svelte';
	import SessionLabel from '#lib/components/session-label.svelte';
	import { Button } from '#lib/components/ui/button/index.js';
	import * as Card from '#lib/components/ui/card/index.js';
	import * as Collapsible from '#lib/components/ui/collapsible/index.js';
	import { Input } from '#lib/components/ui/input/index.js';
	import * as Select from '#lib/components/ui/select/index.js';
	import ChevronRightIcon from '@lucide/svelte/icons/chevron-right';
	import GitBranchIcon from '@lucide/svelte/icons/git-branch';
	import SearchIcon from '@lucide/svelte/icons/search';
	import PinButton from './pin-button.svelte';

	let { entries }: { entries: Entry[] } = $props();
	const PAGE = 60;
	const CHECKOUT_PREVIEW = 10;
	const filters: Record<string, string> = {
		all: 'All statuses', ...STATUS, pinned: 'Pinned', archived: 'Archived'
	};
	const initial = readPreferences();
	let view = $state(initial.view);
	let collapsed = $state.raw(initial.collapsed);
	let checkoutLimits = $state<Record<string, number>>({});
	let agent = $state<Agent | 'all'>('all');
	let filter = $state('all');
	let query = $state('');
	let limit = $state(PAGE);
	let result = $state.raw<SearchResult & { path: string }>();
	let error = $state('');

	const parsedQuery = $derived(parseSearchQuery(query));
	const searchPath = $derived(
		parsedQuery.text
			? `/search?q=${encodeURIComponent(parsedQuery.text)}${agent === 'all' ? '' : `&agent=${agent}`}`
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

	const searching = $derived(Boolean(searchPath) && result?.path !== searchPath);
	const filtered = $derived(Boolean(query.trim()) || agent !== 'all' || filter !== 'all');

	function setOpen(key: string, open: boolean) {
		const next = new Set(collapsed);
		if (open) next.delete(key);
		else next.add(key);
		collapsed = next;
		savePreferences({ view, collapsed });
	}

	function clearFilters() {
		query = '';
		agent = 'all';
		filter = 'all';
		limit = PAGE;
	}

	const found = $derived.by(() => {
		const matches = (entry: Entry) => {
			if (agent !== 'all' && entry.agent !== agent) return false;
			if (!matchesTagFilters(sessionTags(entry.key), parsedQuery.tags)) return false;
			if (isArchived(entry.key)) return filter === 'archived';
			if (filter === 'pinned') return config.pinned_sessions.includes(entry.key);
			return filter === 'all' || filter === entry.status;
		};
		if (!searchPath) return entries.filter(matches).map((entry) => ({ entry, snippet: [] }));
		if (!result || searching) return [];
		const byKey = new Map(entries.map((entry) => [entry.key, entry]));
		const serverHits = result.hits
			.map(({ session, snippet }) => ({
				entry: byKey.get(sessionKey(session)) ?? savedEntry(session),
				snippet
			}))
			.filter(({ entry }) => matches(entry));
		return mergeSearchHits(
			entries.filter(matches),
			serverHits,
			parsedQuery,
			customTitle,
			sessionTags
		);
	});

	// Search hits are already ranked by the server, regardless of the saved view.
	const projects = $derived(!searchPath && view === 'projects'
		? groupProjects(found.map(({ entry }) => entry)) : null);
	const remaining = $derived((projects ?? found).length - limit);
</script>

{#snippet row(entry: Entry, snippet: SnippetPart[] = [])}
	<li class="flex items-center gap-1 pr-1 transition-colors hover:bg-foreground/5 sm:gap-4 sm:pr-3">
		<a
			href={searchHref(entry.href, parsedQuery.text, snippet)}
			class="flex min-w-0 flex-1 items-center gap-2 py-3 pl-3 focus-visible:outline-2 focus-visible:-outline-offset-2 sm:gap-6 sm:pl-4"
		>
			<SessionLabel {entry} {snippet} columns preview />
		</a>
		<PinButton {entry} />
	</li>
{/snippet}

{#snippet section(key: string, label: string, path: string, count: number, branch: boolean, children: Snippet)}
	<Collapsible.Root open={!collapsed.has(key)} onOpenChange={(open) => setOpen(key, open)}>
		<Collapsible.Trigger
			class={[
				'group/section flex min-h-10 w-full min-w-0 cursor-pointer items-center gap-2 pr-3 text-left hover:bg-muted focus-visible:outline-2 focus-visible:-outline-offset-2 sm:pr-4',
				branch ? 'pl-7 text-xs sm:pl-9' : 'bg-muted/60 pl-3 text-sm sm:pl-4'
			]}
		>
			<ChevronRightIcon class="size-4 shrink-0 transition-transform group-aria-expanded/section:rotate-90" />
			{#if branch}<GitBranchIcon class="size-3.5 shrink-0 text-muted-foreground" />{/if}
			<span class="flex min-w-0 flex-1 flex-col py-2 sm:flex-row sm:items-baseline sm:gap-3">
				<span class={['truncate', branch ? 'font-medium' : 'font-semibold']} title={label}>{label}</span>
				{#if path}
					<span class="truncate text-xs text-muted-foreground" title={path}>{shortPath(path)}</span>
				{/if}
			</span>
			<span class="text-xs text-muted-foreground tabular-nums">{count}</span>
		</Collapsible.Trigger>
		<Collapsible.Content class="divide-y border-t">
			{@render children()}
		</Collapsible.Content>
	</Collapsible.Root>
{/snippet}

{#snippet checkoutSection(checkout: Checkout, root: string)}
	{#snippet rows()}
		{@const shown = checkoutLimits[checkout.key] ?? CHECKOUT_PREVIEW}
		<ul class="divide-y">
			{#each checkout.entries.slice(0, shown) as entry (entry.key)}
				{@render row(entry)}
			{/each}
		</ul>
		{#if checkout.entries.length > shown}
			<Button
				variant="ghost"
				class="h-10 w-full rounded-none text-xs"
				onclick={() => (checkoutLimits[checkout.key] = shown + PAGE)}
			>
				Show more ({checkout.entries.length - shown})
			</Button>
		{/if}
	{/snippet}
	{#if checkout.branch}
		{@const path = checkout.worktree === root ? '' : checkout.worktree}
		{@render section(checkout.key, checkout.branch, path ?? '', checkout.entries.length, true, rows)}
	{:else}
		{@render rows()}
	{/if}
{/snippet}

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
					placeholder="Titles, messages or #tag"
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
		{#if !searchPath}
			<div class="flex items-center gap-1 border-b px-3 py-1.5 sm:px-4" role="group" aria-label="Session view">
				{#each ['recent', 'projects'] as const as mode (mode)}
					<Button
						size="sm"
						class="h-9 sm:h-7"
						variant={view === mode ? 'secondary' : 'ghost'}
						aria-pressed={view === mode}
						onclick={() => {
							view = mode;
							limit = PAGE;
							savePreferences({ view, collapsed });
						}}
					>
						{mode === 'projects' ? 'Projects' : 'Recent'}
					</Button>
				{/each}
				{#if view === 'recent'}
					<span class="ml-auto text-xs text-muted-foreground">Newest first</span>
				{/if}
			</div>
		{/if}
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
			{#if projects}
				<div class="divide-y">
					{#each projects.slice(0, limit) as project (project.key)}
						{#snippet checkouts()}
							{#each project.checkouts as checkout (checkout.key)}
								{@render checkoutSection(checkout, project.root)}
							{/each}
						{/snippet}
						{@render section(project.key, project.name, project.root, project.count, false, checkouts)}
					{/each}
				</div>
			{:else}
				<ul class="divide-y">
					{#each found.slice(0, limit) as { entry, snippet } (entry.key)}
						{@render row(entry, snippet)}
					{/each}
				</ul>
			{/if}
			{#if remaining > 0}
				<div class="p-4">
					<Button variant="outline" class="w-full" onclick={() => (limit += PAGE)}>
						Show more{projects ? ' projects' : ''} ({remaining})
					</Button>
				</div>
			{/if}
		{/if}
	</Card.Content>
</Card.Root>

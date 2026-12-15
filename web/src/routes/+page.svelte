<script lang="ts">
	import {
		AGENTS,
		age,
		api,
		shortPath,
		type Agent,
		type Run,
		type SearchResult,
		type Session,
		type SnippetPart
	} from '#lib/api.svelte.js';
	import AgentDot from '#lib/components/agent-dot.svelte';
	import { Button } from '#lib/components/ui/button/index.js';
	import { Input } from '#lib/components/ui/input/index.js';
	import PlusIcon from '@lucide/svelte/icons/plus';
	import SettingsIcon from '@lucide/svelte/icons/settings';

	const PAGE = 60;

	let sessions = $state<Session[]>();
	let runs = $state<Run[]>([]);
	let error = $state('');
	let query = $state('');
	let agent = $state<Agent | 'all'>('all');
	let limit = $state(PAGE);

	async function load() {
		try {
			[sessions, runs] = await Promise.all([api<Session[]>('/sessions'), api<Run[]>('/runs')]);
			error = '';
		} catch (e) {
			error = (e as Error).message;
		}
	}

	$effect(() => {
		load();
		// Load again when the user comes back to the app, and each 3 seconds
		// while the app is on the screen.
		const onVisible = () => document.visibilityState === 'visible' && load();
		document.addEventListener('visibilitychange', onVisible);
		const timer = setInterval(onVisible, 3000);
		return () => {
			document.removeEventListener('visibilitychange', onVisible);
			clearInterval(timer);
		};
	});

	const running = $derived(
		new Set(runs.filter((r) => r.state === 'running').map((r) => `${r.agent}:${r.session_id}`))
	);

	/** Address of the search for the query and the agent filter. Empty without a query. */
	const searchPath = $derived(
		query.trim()
			? `/search?q=${encodeURIComponent(query)}${agent === 'all' ? '' : `&agent=${agent}`}`
			: ''
	);
	/** The last search result, and the address that it is for. */
	let result = $state<SearchResult & { path: string }>();

	// Search the content of the sessions on the server. Wait a moment after
	// each key, and drop a result that arrives after a newer query.
	$effect(() => {
		const path = searchPath;
		if (!path) return;
		let current = true;
		const timer = setTimeout(async () => {
			try {
				const found = await api<SearchResult>(path);
				if (current) {
					result = { ...found, path };
					error = '';
				}
			} catch (e) {
				if (current) error = (e as Error).message;
			}
		}, 150);
		return () => {
			current = false;
			clearTimeout(timer);
		};
	});

	/** True while the result on the screen is not for the current query. */
	const searching = $derived(searchPath !== '' && result?.path !== searchPath);

	// With a query, show the search hits. Without one, show all sessions.
	const found = $derived.by(() => {
		if (searchPath) return result?.hits ?? [];
		return (sessions ?? [])
			.filter((s) => agent === 'all' || s.agent === agent)
			.map((session) => ({ session, snippet: [] as SnippetPart[] }));
	});
</script>

<main class="flex h-dvh flex-col">
	<header class="flex flex-col gap-3 px-4 pt-[calc(env(safe-area-inset-top)+1rem)] pb-3">
		<div class="flex items-center justify-between">
			<h1 class="text-xl font-semibold tracking-tight">Sessions</h1>
			<div class="flex items-center gap-1.5">
				<Button href="/settings" variant="ghost" size="icon-sm" aria-label="Settings" title="Settings">
					<SettingsIcon />
				</Button>
				<Button href="/new" size="sm"><PlusIcon /> New</Button>
			</div>
		</div>
		<Input
			bind:value={query}
			type="search"
			placeholder="Search all sessions"
			aria-label="Search sessions"
			class="text-base"
			oninput={() => (limit = PAGE)}
		/>
		<div class="flex gap-2 overflow-x-auto" role="group" aria-label="Agent">
			{#each [{ id: 'all', name: 'All' }, ...AGENTS] as a (a.id)}
				<Button
					variant={agent === a.id ? 'secondary' : 'ghost'}
					size="sm"
					aria-pressed={agent === a.id}
					onclick={() => {
						agent = a.id as Agent | 'all';
						limit = PAGE;
					}}
				>
					{#if a.id !== 'all'}<AgentDot agent={a.id as Agent} />{/if}
					{a.name}
				</Button>
			{/each}
		</div>
	</header>

	<div class="min-h-0 flex-1 overflow-y-auto pb-[env(safe-area-inset-bottom)]">
		{#if error}
			<p class="px-4 py-6 text-sm text-destructive">{error}</p>
		{:else if !sessions || (searching && !result)}
			<p class="px-4 py-6 text-sm text-muted-foreground">
				{searching ? 'Searching…' : 'Loading sessions…'}
			</p>
		{:else if found.length === 0}
			<p class="px-4 py-6 text-sm text-muted-foreground">
				{result?.indexing ? 'The server makes the search index. Try again in a moment.' : 'No sessions found.'}
			</p>
		{:else}
			<ul class={["divide-y transition-opacity", searching && "opacity-50"]} aria-busy={searching}>
				{#each found.slice(0, limit) as { session: s, snippet } (`${s.agent}:${s.id}`)}
					{@const live = running.has(`${s.agent}:${s.id}`)}
					<li>
						<a
							href={`/chat?agent=${s.agent}&id=${encodeURIComponent(s.id)}`}
							class="flex items-center gap-3 px-4 py-3 transition-colors hover:bg-muted/60 active:bg-muted"
						>
							<AgentDot agent={s.agent} pulse={live} />
							<span class="flex min-w-0 flex-1 flex-col gap-0.5">
								<span class="truncate text-sm font-medium">{s.title}</span>
								{#if snippet.length}
									<span class="line-clamp-2 text-xs wrap-break-word text-muted-foreground">
										{#each snippet as part, i (i)}{#if part.hit}<mark
													class="rounded-xs bg-(--search-hit-bg) text-(--search-hit-fg)"
													>{part.text}</mark
												>{:else}{part.text}{/if}{/each}
									</span>
								{/if}
								<span class="truncate text-xs text-muted-foreground">
									{shortPath(s.cwd) || 'No directory'}
								</span>
							</span>
							<span class="shrink-0 text-xs text-muted-foreground tabular-nums">
								{live ? 'running' : age(s.updated)}
							</span>
						</a>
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
	</div>
</main>

<script lang="ts">
	import { goto } from '$app/navigation';
	import { page } from '$app/state';
	import {
		AGENTS,
		api,
		shortPath,
		type Agent,
		type Mode,
		type Project,
		type Run
	} from '#lib/api.svelte.js';
	import AttentionBell from '#lib/components/attention-bell.svelte';
	import { directory } from '#lib/directory.svelte.js';
	import AgentDot from '#lib/components/agent-dot.svelte';
	import Composer from '#lib/components/composer.svelte';
	import DirInput from '#lib/components/dir-input.svelte';
	import { Button } from '#lib/components/ui/button/index.js';
	import ArrowLeftIcon from '@lucide/svelte/icons/arrow-left';
	import { Input } from '#lib/components/ui/input/index.js';
	import { loadConfig } from '#lib/config.svelte.js';
	import { findProjectForCwd } from '#lib/presets.js';
	import { projectKey } from '#lib/projects.js';
	import { isAgent, readSessionDefaults, saveSessionDefaults } from '#lib/session-actions.js';
	import {
		runsInCheckout,
		suggestBranch,
		worktreePath,
		type CreatedWorktree,
		type WorktreeTarget
	} from '#lib/worktrees.js';

	const defaults = readSessionDefaults();
	const presetAgent = $derived(page.url.searchParams.get('agent'));
	let agent = $derived<Agent>(isAgent(presetAgent) ? presetAgent : defaults.agent);
	let cwd = $derived(page.url.searchParams.get('cwd') ?? shortPath(defaults.cwd));
	let error = $state('');
	let resolvedProject = $state<Project | null>(null);
	let resolvedFor = $state('');
	let resolveSeq = 0;

	// Offer the directories of the saved sessions, newest first.
	const dirs = $derived([...new Set(directory.entries?.map((s) => s.cwd).filter(Boolean))].slice(0, 50));
	const matchedProject = $derived(findProjectForCwd(directory.entries, cwd));
	const currentProject = $derived(
		matchedProject ?? (resolvedFor === cwd.trim() ? resolvedProject ?? undefined : undefined)
	);
	const currentProjectKey = $derived.by(() => {
		if (currentProject) return projectKey(currentProject);
		const trimmed = cwd.trim();
		// Avoid creating a synthetic `cwd:~/...` key before the server expands `~`.
		if (!trimmed || trimmed.startsWith('~')) return undefined;
		return projectKey(undefined, trimmed);
	});
	const currentProjectName = $derived(
		currentProject?.name || cwd.trim().split('/').filter(Boolean).at(-1)
	);

	// Offer an isolated worktree only for a Git repository that the server accepts.
	let target = $state<WorktreeTarget | null>(null);
	let isolated = $state(false);
	let branch = $state(suggestBranch());
	let base = $state('');
	$effect(() => {
		const dir = cwd.trim();
		let stale = false;
		const timer = setTimeout(async () => {
			const found = dir ? await api<WorktreeTarget | null>(`/worktrees?${new URLSearchParams({ cwd: dir })}`).catch(() => null) : null;
			if (!stale) target = found;
		}, 300);
		return () => {
			stale = true;
			clearTimeout(timer);
		};
	});
	const busy = $derived(isolated || !target ? [] : runsInCheckout(directory.entries, target.project.worktree));

	$effect(() => {
		const dir = cwd.trim();
		if (!dir || matchedProject) {
			resolvedProject = null;
			resolvedFor = '';
			return;
		}
		const seq = ++resolveSeq;
		const timer = setTimeout(async () => {
			try {
				const project = await api<Project | null>(`/project?q=${encodeURIComponent(dir)}`);
				if (seq === resolveSeq) {
					resolvedProject = project;
					resolvedFor = dir;
				}
			} catch {
				if (seq === resolveSeq) {
					resolvedProject = null;
					resolvedFor = '';
				}
			}
		}, 150);
		return () => clearTimeout(timer);
	});

	async function start(prompt: string, mode: Mode, model?: string, effort?: string) {
		error = '';
		try {
			const request = { agent, cwd: cwd.trim(), prompt, mode };
			let runCwd = request.cwd;
			if (isolated && target) {
				const created = await api<CreatedWorktree>('/worktrees', { cwd: runCwd, branch: branch.trim(), base: base.trim() });
				void loadConfig(true);
				// A retry after a failed run start reuses this worktree.
				runCwd = cwd = created.path;
				isolated = false;
			}
			const run = await api<Run>('/runs', { ...request, cwd: runCwd, model, effort });
			saveSessionDefaults(request);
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
		{#if target}
			<label class="flex items-center gap-2 text-sm">
				<input type="checkbox" bind:checked={isolated} />
				Start in a new worktree
			</label>
			{#if isolated}
				<div class="flex flex-col gap-2 rounded-lg border p-3">
					<label for="branch" class="text-xs font-medium">Branch</label>
					<Input id="branch" bind:value={branch} autocomplete="off" spellcheck={false} />
					<label for="base" class="text-xs font-medium">Base ref</label>
					<Input
						id="base"
						bind:value={base}
						autocomplete="off"
						spellcheck={false}
						placeholder={`HEAD${target.project.branch ? ` (${target.project.branch})` : ''}`}
					/>
					<p class="text-xs break-all text-muted-foreground">
						Worktree: {shortPath(worktreePath(target.dir, branch))}
					</p>
				</div>
			{/if}
		{/if}
		{#if busy.length}
			<p role="status" class="text-xs text-amber-600 dark:text-amber-400">
				{busy.length === 1 ? 'Another Switchboard run is' : `${busy.length} Switchboard runs are`} active in this checkout.
				Changes can conflict. Consider a new worktree.
			</p>
		{/if}
	</section>

	<section class="flex flex-col gap-2">
		<h2 class="text-sm font-medium">First message</h2>
		<Composer
			draftKey="new-session"
			{agent}
			projectKey={currentProjectKey}
			projectName={currentProjectName}
			placeholder="What must the agent do?"
			onsend={start}
		/>
		{#if error}<p class="text-sm text-destructive">{error}</p>{/if}
	</section>
</main>

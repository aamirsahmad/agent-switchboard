<script lang="ts">
	import { api, type Agent, type Block } from '#lib/api.svelte.js';
	import { commentRef, latestTestRun, parseDiff, type Changes, type FileDiff } from '#lib/changes.js';
	import { Button } from '#lib/components/ui/button/index.js';
	import ChevronLeftIcon from '@lucide/svelte/icons/chevron-left';
	import MessageSquarePlusIcon from '@lucide/svelte/icons/message-square-plus';
	import RefreshCwIcon from '@lucide/svelte/icons/refresh-cw';
	import { untrack } from 'svelte';

	let {
		agent,
		sessionId,
		blocks,
		oncomment
	}: {
		agent: Agent | null;
		sessionId: string | null;
		blocks: Block[];
		/** Puts a file or line reference in the composer. */
		oncomment: (text: string) => void;
	} = $props();

	let changes = $state<Changes>();
	let loading = $state(false);
	let error = $state('');
	let selected = $state<string>();
	let diff = $state<FileDiff>();
	let diffError = $state('');
	const lines = $derived(diff ? parseDiff(diff.diff) : []);
	const testRun = $derived(latestTestRun(blocks));
	const base = $derived(agent && sessionId ? `/sessions/${agent}/${encodeURIComponent(sessionId)}/changes` : undefined);

	const STATUS: Record<string, { letter: string; class: string }> = {
		modified: { letter: 'M', class: 'text-amber-600 dark:text-amber-400' },
		added: { letter: 'A', class: 'text-emerald-600 dark:text-emerald-400' },
		untracked: { letter: 'U', class: 'text-emerald-600 dark:text-emerald-400' },
		deleted: { letter: 'D', class: 'text-destructive' },
		renamed: { letter: 'R', class: 'text-sky-600 dark:text-sky-400' },
		copied: { letter: 'C', class: 'text-sky-600 dark:text-sky-400' },
		'type changed': { letter: 'T', class: 'text-amber-600 dark:text-amber-400' },
		conflicted: { letter: '!', class: 'text-destructive' }
	};

	async function refresh() {
		if (!base) return;
		loading = true;
		error = '';
		try {
			changes = await api<Changes>(base);
			if (selected && changes.files.some((f) => f.path === selected)) await open(selected);
			else close();
		} catch (e) {
			error = (e as Error).message;
		} finally {
			loading = false;
		}
	}

	async function open(path: string) {
		selected = path;
		diffError = '';
		try {
			const result = await api<FileDiff>(`${base}/diff?path=${encodeURIComponent(path)}`);
			if (selected === path) diff = result;
		} catch (e) {
			if (selected === path) diffError = (e as Error).message;
		}
	}

	function close() {
		selected = undefined;
		diff = undefined;
		diffError = '';
	}

	$effect(() => {
		if (base) untrack(() => void refresh());
	});
</script>

<section class="flex max-h-[50dvh] flex-col overflow-y-auto border-b px-3 py-2 text-sm" aria-label="Changed files">
	<div class="flex items-center gap-2">
		{#if selected}
			<Button variant="ghost" size="icon-sm" aria-label="Back to the file list" onclick={close}><ChevronLeftIcon /></Button>
			<span class="min-w-0 flex-1 truncate font-mono text-xs" title={selected}>{selected}</span>
			<Button variant="ghost" size="sm" onclick={() => oncomment(commentRef(selected!))}>
				<MessageSquarePlusIcon /> Comment
			</Button>
		{:else}
			<span class="flex-1 text-xs text-muted-foreground">
				{#if !base}
					Files are available after the session is saved.
				{:else if changes && !changes.git}
					Not a Git repository.
				{:else if changes}
					{changes.files.length} changed {changes.files.length === 1 ? 'file' : 'files'}{changes.truncated ? ' (list cut: too many changes)' : ''}
				{/if}
			</span>
		{/if}
		<Button variant="ghost" size="icon-sm" aria-label="Refresh files" title="Refresh files" disabled={!base || loading} onclick={refresh}>
			<RefreshCwIcon class={loading ? 'animate-spin' : ''} />
		</Button>
	</div>
	{#if error}<p class="text-xs text-destructive">{error}</p>{/if}

	{#if selected}
		{#if diffError}
			<p class="text-xs text-destructive">{diffError}</p>
		{:else if !diff}
			<p class="text-xs text-muted-foreground">Loading the diff…</p>
		{:else}
			{#if diff.truncated}
				<p class="text-xs text-muted-foreground" role="status">The diff is too large. Only the start is shown.</p>
			{/if}
			<div class="mt-1 overflow-x-auto rounded bg-muted/50 py-1 font-mono text-xs leading-5">{#each lines as line, i (i)}<div
						class={[
							'flex',
							line.kind === 'add' && 'bg-emerald-500/15 text-emerald-800 dark:text-emerald-300',
							line.kind === 'del' && 'bg-destructive/15 text-destructive',
							line.kind === 'hunk' && 'text-sky-700 dark:text-sky-400',
							line.kind === 'meta' && 'text-muted-foreground'
						]}><span class="w-10 shrink-0 pr-2 text-right select-none">{#if line.line !== undefined}<button
								type="button"
								class="text-muted-foreground hover:text-foreground hover:underline"
								aria-label={`Comment on line ${line.line}`}
								title="Comment on this line"
								onclick={() => oncomment(commentRef(selected!, line.line))}
							>{line.line}</button>{/if}</span><span class="pr-3 whitespace-pre">{line.text}</span></div>{/each}</div>
			{#if !lines.length}<p class="text-xs text-muted-foreground">No text changes.</p>{/if}
		{/if}
	{:else if changes?.git}
		<ul class="mt-1 flex flex-col">
			{#each changes.files as file (file.path)}
				{@const status = STATUS[file.status]}
				<li class="flex items-center gap-1">
					<button
						type="button"
						class="flex min-w-0 flex-1 items-center gap-2 rounded px-1 py-1 text-left hover:bg-muted"
						title={file.from ? `${file.status} from ${file.from}` : file.status}
						onclick={() => open(file.path)}
					>
						<span class={['w-3 shrink-0 font-mono text-xs font-semibold', status?.class]} aria-label={file.status}>{status?.letter ?? '?'}</span>
						<span class="min-w-0 truncate font-mono text-xs">{file.path}</span>
					</button>
					<Button variant="ghost" size="icon-sm" aria-label={`Comment on ${file.path}`} title="Comment" onclick={() => oncomment(commentRef(file.path))}>
						<MessageSquarePlusIcon />
					</Button>
				</li>
			{/each}
		</ul>
	{/if}

	{#if testRun && !selected}
		<div class="mt-2 border-t pt-2">
			<p class="text-xs text-muted-foreground">
				Last test command in this run (from the transcript):
				<span class={testRun.state === 'error' ? 'text-destructive' : testRun.state === 'done' ? 'text-emerald-600 dark:text-emerald-400' : ''}>
					{testRun.state === 'error' ? 'failed' : testRun.state === 'done' ? 'succeeded' : 'running'}
				</span>
			</p>
			<p class="truncate font-mono text-xs" title={testRun.command}>$ {testRun.command}</p>
			{#if testRun.tail}
				<pre class="mt-1 overflow-x-auto rounded bg-muted/50 p-2 font-mono text-xs whitespace-pre">{testRun.tail}</pre>
			{/if}
		</div>
	{/if}
</section>

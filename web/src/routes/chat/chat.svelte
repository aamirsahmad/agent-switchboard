<script lang="ts">
	import { replaceState } from '$app/navigation';
	import {
		AGENTS,
		api,
		applyEvent,
		shortPath,
		type Agent,
		type AgentEvent,
		type Block,
		type Mode,
		type Run,
		type Session
	} from '#lib/api.svelte.js';
	import AgentDot from '#lib/components/agent-dot.svelte';
	import AttentionBell from '#lib/components/attention-bell.svelte';
	import ModelLabel from '#lib/components/model-label.svelte';
	import { modelSettings } from '#lib/sessions.js';
	import BlockView from '#lib/components/block-view.svelte';
	import Composer from '#lib/components/composer.svelte';
	import ScrollEnd from '#lib/components/scroll-end.svelte';
	import SessionStatus from '#lib/components/session-status.svelte';
	import { directory, markSeen } from '#lib/directory.svelte.js';
	import ToolGroup from '#lib/components/tool-group.svelte';
	import { Button } from '#lib/components/ui/button/index.js';
	import * as MessageScroller from '#lib/components/ui/message-scroller/index.js';
	import { config, updateConfig } from '#lib/config.svelte.js';
	import ArrowLeftIcon from '@lucide/svelte/icons/arrow-left';
	import BrainIcon from '@lucide/svelte/icons/brain';
	import SettingsIcon from '@lucide/svelte/icons/settings';
	import WrenchIcon from '@lucide/svelte/icons/wrench';
	import { untrack } from 'svelte';

	let props: {
		chatKey: string;
		agent: Agent | null;
		sessionId: string | null;
		runId: number | null;
	} = $props();

	// A long session has thousands of blocks. Show the newest ones first.
	const PAGE = 150;

	let agent = $state(untrack(() => props.agent));
	let sessionId = $state(untrack(() => props.sessionId));
	let title = $state('');
	let cwd = $state('');
	let blocks = $state<Block[]>([]);
	let shown = $state(PAGE);
	let loading = $state(true);
	let error = $state('');
	/** ID of the run in progress, if there is one. */
	let running = $state<number>();
	let latest = $state<Run>();
	let transcript = $state.raw<Session>();
	const model = $derived.by(() => {
		const entry = directory.entries?.find((e) =>
			sessionId ? e.agent === agent && e.id === sessionId : e.run?.id === props.runId
		);
		const saved = entry?.model && (!transcript || entry.updated >= transcript.updated)
			? entry : transcript;
		return modelSettings(saved, latest);
	});
	let stopping = $state(false);
	let forceStop = $state(false);
	let stopped = $state(false);
	let forceTimer: ReturnType<typeof setTimeout> | undefined;

	const index = new Map<string, number>();
	let source: EventSource | undefined;
	/** Connection that reports changes of the session file. */
	let watcher: EventSource | undefined;
	/**
	 * Number of events of the saved session that are in `blocks`. Not set
	 * when `blocks` also has the events of a run.
	 */
	let saved: number | undefined;
	/** Go to the end of the messages. */
	let toEnd = $state<() => void>();
	/** Counts the changes of the messages. */
	let changes = $state(0);

	type Saved = { session: Session; events: AgentEvent[] };

	/** Show a saved session. */
	function show(data: Saved) {
		transcript = data.session;
		title = data.session.title;
		cwd = data.session.cwd;
		const list: Block[] = [];
		index.clear();
		for (const event of data.events) applyEvent(list, index, event);
		blocks = list;
		saved = data.events.length;
		changes++;
	}

	/**
	 * Show the changes of the session file immediately. An agent that runs
	 * in a different place, for example in a terminal, writes to this file.
	 */
	function watch(fresh = false) {
		watcher?.close();
		if (destroyed || !agent || !sessionId) return;
		const path = `/sessions/${agent}/${encodeURIComponent(sessionId)}`;
		const have = saved === undefined ? '' : `?have=${saved}`;
		const stream = new EventSource(`/api${path}/events${have}`);
		watcher = stream;
		// Load the session again. Ignore the result if the chat changed meanwhile.
		const reload = async () => {
			const data = await api<Saved>(path).catch(() => null);
			if (data && watcher === stream) show(data);
		};
		if (fresh) reload();
		let opened = false;
		stream.onopen = () => {
			// The connection dropped and is back, for example after the phone
			// was asleep. Changes are possibly lost.
			if (opened) reload();
			opened = true;
		};
		stream.onmessage = (message) => {
			const change = JSON.parse(message.data) as { from: number; events: AgentEvent[] };
			if (change.events.length > 0) stopped = false;
			if (change.from === saved) {
				for (const event of change.events) applyEvent(blocks, index, event);
				saved += change.events.length;
				changes++;
			} else {
				// The change is not at the end of the events on the page.
				reload();
			}
		};
	}

	// Always show the newest message: go to the end after each change.
	$effect(() => {
		if (changes) toEnd?.();
	});

	/** True after the user left this chat. Then no new connection must open. */
	let destroyed = false;

	function clearStopState() {
		stopping = false;
		forceStop = false;
		clearTimeout(forceTimer);
		forceTimer = undefined;
	}

	/** Read the events of a run. The browser connects again if the connection drops. */
	function attach(run: Run) {
		if (destroyed) return;
		source?.close();
		watcher?.close();
		watcher = undefined;
		saved = undefined;
		clearStopState();
		stopped = false;
		latest = run;
		running = run.id;
		source = new EventSource(`/api/runs/${run.id}/events`);
		source.onmessage = (message) => {
			const event = JSON.parse(message.data) as AgentEvent;
			if (event.type === 'model') {
				latest = { ...run, model: event.model, effort: event.effort };
				return;
			}
			applyEvent(blocks, index, event);
			changes++;
			if (event.type === 'session' && agent && event.session_id !== sessionId) {
				sessionId = event.session_id;
				// Keep the session in the address, so that a reload opens it again.
				const url = `/chat?agent=${agent}&id=${encodeURIComponent(event.session_id)}`;
				replaceState(url, { chat: untrack(() => props.chatKey) });
			}
			if (event.type === 'status' && event.state !== 'running') {
				latest = { ...(latest ?? run), state: event.state };
				if (event.state === 'error') error = event.detail ?? 'The agent stopped with an error.';
				if (event.state === 'stopped') stopped = true;
				finish(event.state === 'error');
			}
		};
		source.onerror = () => {
			// CLOSED means that the server refused the stream, for example after a restart.
			if (source?.readyState === EventSource.CLOSED) {
				error = 'The connection to the run was lost. Load the page again.';
				latest = undefined;
				finish();
			}
		};
	}

	function finish(fresh = false) {
		source?.close();
		source = undefined;
		running = undefined;
		clearStopState();
		watch(fresh);
	}

	async function load() {
		try {
			const runs = await api<Run[]>('/runs');
			if (destroyed) return;
			const mine = runs.find((r) => r.id === props.runId);
			agent ??= mine?.agent ?? null;
			sessionId ??= mine?.session_id ?? null;
			title = mine?.prompt ?? '';
			cwd = mine?.cwd ?? '';
			if (!agent) throw new Error('This chat does not exist.');

			let active: Run | undefined;
			let data = null as Saved | null;
			if (sessionId) {
				latest = runs.find((r) => r.agent === agent && r.session_id === sessionId);
				if (latest?.state === 'running') active = latest;
				// While a run is in progress, the run supplies the events after `base`.
				const limit = active ? `?limit=${active.base}` : '';
				const path = `/sessions/${agent}/${encodeURIComponent(sessionId)}${limit}`;
				// A session that just started is possibly not on disk yet.
				data = await api<Saved>(path).catch(() => null);
				if (data) show(data);
			}
			// With no saved session, the run has all the events: also after it ended.
			active ??= data ? undefined : mine;
			if (active) attach(active);
			else {
				if (latest?.state === 'error') error = latest.detail ?? 'The last run failed.';
				watch();
			}
		} catch (e) {
			error = (e as Error).message;
		} finally {
			loading = false;
		}
	}

	$effect(() => {
		const run = latest;
		if (loading || directory.switcher || !run || !['done', 'error'].includes(run.state)) return;
		const acknowledge = () => {
			if (!document.hidden) untrack(() => markSeen(run));
		};
		acknowledge();
		document.addEventListener('visibilitychange', acknowledge);
		return () => document.removeEventListener('visibilitychange', acknowledge);
	});

	$effect(() => {
		untrack(load);
		// When the user comes back to the app, get the changes that the
		// page did not receive while it was in the background.
		const onVisible = () => {
			if (document.visibilityState === 'visible' && !loading && running === undefined) watch(true);
		};
		document.addEventListener('visibilitychange', onVisible);
		return () => {
			document.removeEventListener('visibilitychange', onVisible);
			destroyed = true;
			clearTimeout(forceTimer);
			source?.close();
			watcher?.close();
		};
	});

	async function send(prompt: string, mode: Mode) {
		error = '';
		stopped = false;
		try {
			const run = await api<Run>('/runs', { agent, session_id: sessionId, cwd, prompt, mode });
			attach(run);
			// Go to the end, also if the user looked at earlier messages.
			toEnd?.();
			return true;
		} catch (e) {
			error = (e as Error).message;
			return false;
		}
	}

	async function stop() {
		if (running === undefined) return;
		const id = running;
		const wasStopping = stopping;
		stopping = true;
		error = '';
		if (!wasStopping) {
			clearTimeout(forceTimer);
			forceTimer = setTimeout(() => {
				if (running === id && stopping) forceStop = true;
			}, 1500);
		}
		try {
			await api(`/runs/${id}/stop`, {});
		} catch (e) {
			if (running === id) {
				error = (e as Error).message;
				clearStopState();
			}
		}
	}

	function hasSelection(target: EventTarget | null): boolean {
		if (
			target instanceof HTMLTextAreaElement ||
			(target instanceof HTMLInputElement && target.selectionStart !== null)
		) {
			if (target.selectionStart !== target.selectionEnd) return true;
		}
		return Boolean(window.getSelection()?.toString());
	}

	function onKeyDown(e: KeyboardEvent) {
		if (
			!directory.switcher &&
			running !== undefined &&
			e.ctrlKey &&
			!e.metaKey &&
			!e.altKey &&
			!e.shiftKey &&
			e.key.toLowerCase() === 'c' &&
			!hasSelection(e.target)
		) {
			e.preventDefault();
			stop();
		}
	}

	const visible = $derived(
		blocks
			.slice(Math.max(0, blocks.length - shown))
			// Some agents send reasoning with no text. Do not show an empty block.
			.filter((b) => b.streaming || b.kind === 'tool' || b.text.trim())
			.filter((b) => (b.kind === 'reasoning' ? config.show_thoughts : true))
			.filter((b) => (b.kind === 'tool' ? config.show_tools : true))
	);

	type ChatItem =
		| { type: 'block'; id: string; block: Block }
		| { type: 'tool-group'; id: string; blocks: Block[] };

	const items = $derived.by(() => {
		const list: ChatItem[] = [];
		if (!config.group_tools) {
			for (const block of visible) {
				list.push({ type: 'block', id: block.id, block });
			}
			return list;
		}
		let run: Block[] = [];
		const flush = () => {
			if (run.length === 0) return;
			if (run.length === 1) {
				list.push({ type: 'block', id: run[0].id, block: run[0] });
			} else {
				list.push({ type: 'tool-group', id: `tools:${run[0].id}`, blocks: run });
			}
			run = [];
		};
		for (const block of visible) {
			if (block.kind === 'tool' && block.tool) {
				run.push(block);
			} else {
				flush();
				list.push({ type: 'block', id: block.id, block });
			}
		}
		flush();
		return list;
	});

	const agentName = $derived(AGENTS.find((a) => a.id === agent)?.name ?? '');
</script>

<svelte:head><title>{title || 'Chat'} · Agent Switchboard</title></svelte:head>
<svelte:window onkeydown={onKeyDown} />

<main class="flex h-dvh flex-col">
	<header class="flex flex-wrap items-center gap-2 border-b px-2 pt-[calc(env(safe-area-inset-top)+0.5rem)] pb-2">
		<Button href="/" variant="ghost" size="icon-sm" aria-label="Back to sessions"><ArrowLeftIcon /></Button>
		<div class="flex min-w-0 flex-1 flex-col">
			<div class="flex items-center gap-2">
				<h1 class="line-clamp-2 text-sm font-medium wrap-anywhere sm:line-clamp-1">{title || 'New session'}</h1>
				{#if !loading}
					<span class="hidden sm:contents">
						<SessionStatus status={running !== undefined ? 'running' : latest?.state ?? 'idle'} />
					</span>
				{/if}
			</div>
			<p class="flex items-center gap-1.5 truncate text-xs text-muted-foreground">
				{#if agent}<AgentDot {agent} pulse={running !== undefined} />{/if}
				<span class="truncate">{agentName}{cwd ? ` · ${shortPath(cwd)}` : ''}</span>
			</p>
		</div>
		<div class="flex shrink-0 items-center gap-1">
			<AttentionBell />
			<Button
				variant={config.show_thoughts ? 'secondary' : 'ghost'}
				size="icon-sm"
				class={config.show_thoughts ? '' : 'text-muted-foreground/60'}
				aria-pressed={config.show_thoughts}
				aria-label={config.show_thoughts ? 'Hide thoughts' : 'Show thoughts'}
				title={config.show_thoughts ? 'Hide thoughts' : 'Show thoughts'}
				onclick={() => updateConfig({ show_thoughts: !config.show_thoughts })}
			>
				<BrainIcon />
			</Button>
			<Button
				variant={config.show_tools ? 'secondary' : 'ghost'}
				size="icon-sm"
				class={config.show_tools ? '' : 'text-muted-foreground/60'}
				aria-pressed={config.show_tools}
				aria-label={config.show_tools ? 'Hide tool calls' : 'Show tool calls'}
				title={config.show_tools ? 'Hide tool calls' : 'Show tool calls'}
				onclick={() => updateConfig({ show_tools: !config.show_tools })}
			>
				<WrenchIcon />
			</Button>
			<Button href="/settings" variant="ghost" size="icon-sm" aria-label="Settings" title="Settings">
				<SettingsIcon />
			</Button>
		</div>
		{#if !loading}
			<div class="flex w-full items-center gap-2 px-1 sm:pl-9">
				<span class="contents sm:hidden">
					<SessionStatus status={running !== undefined ? 'running' : latest?.state ?? 'idle'} />
				</span>
				<ModelLabel info={model} full />
			</div>
		{/if}
	</header>

	<MessageScroller.Provider autoScroll>
		<ScrollEnd bind:toEnd />
		<MessageScroller.Root class="flex-1">
			<MessageScroller.Viewport>
				<MessageScroller.Content class="flex flex-col gap-3 px-4 py-4">
					{#if loading}
						<p class="text-sm text-muted-foreground">Loading the session…</p>
					{/if}
					{#if blocks.length > shown}
						<Button variant="outline" size="sm" class="self-center" onclick={() => (shown += PAGE)}>
							Show earlier messages ({blocks.length - shown})
						</Button>
					{/if}
					{#each items as item (item.id)}
						<MessageScroller.Item messageId={item.id}>
							{#if item.type === 'tool-group'}
								<ToolGroup blocks={item.blocks} />
							{:else}
								<BlockView block={item.block} />
							{/if}
						</MessageScroller.Item>
					{/each}
					{#if running !== undefined && stopping}
						<p class="shimmer text-sm text-muted-foreground" role="status">Stopping…</p>
					{:else if running !== undefined && !visible.at(-1)?.streaming}
						<p class="shimmer text-sm text-muted-foreground" role="status">Working…</p>
					{:else if stopped}
						<p class="text-xs text-muted-foreground" role="status">Stopped.</p>
					{/if}
				</MessageScroller.Content>
			</MessageScroller.Viewport>
			<MessageScroller.Button />
		</MessageScroller.Root>
	</MessageScroller.Provider>

	<footer class="flex flex-col gap-2 px-3 pt-1 pb-[calc(env(safe-area-inset-bottom)+0.75rem)]">
		{#if error}
			<p class="max-h-32 overflow-y-auto rounded-lg border border-destructive/30 px-3 py-2 text-xs whitespace-pre-wrap text-destructive">
				{error}
			</p>
		{/if}
		<Composer running={running !== undefined} {stopping} {forceStop} onsend={send} onstop={stop} />
	</footer>
</main>

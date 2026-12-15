<script lang="ts">
	import { replaceState } from '$app/navigation';
	import { page } from '$app/state';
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
	import UsageIndicator from '#lib/components/usage-indicator.svelte';
	import { modelSettings } from '#lib/sessions.js';
	import { mergeUsage, selectUsage } from '#lib/usage.js';
	import { projectKey } from '#lib/projects.js';
	import BlockView from '#lib/components/block-view.svelte';
	import Composer from '#lib/components/composer.svelte';
	import MessageQueue from '#lib/components/message-queue.svelte';
	import CheckoutNotice from '#lib/components/checkout-notice.svelte';
	import { enqueueMessage, queueState } from '#lib/queues.svelte.js';
	import { queueForChat } from '#lib/queues.js';
	import ScrollEnd from '#lib/components/scroll-end.svelte';
	import SessionStatus from '#lib/components/session-status.svelte';
	import { directory, markSeen } from '#lib/directory.svelte.js';
	import ToolGroup from '#lib/components/tool-group.svelte';
	import FilesPanel from '#lib/components/files-panel.svelte';
	import HandoffDialog from '#lib/components/handoff-dialog.svelte';
	import { Button } from '#lib/components/ui/button/index.js';
	import { Input } from '#lib/components/ui/input/index.js';
	import { provideChatMemory } from '#lib/chat-memory.svelte.js';
	import { marker, markerIndex, firstUnread, signature } from '#lib/reading.js';
	import { searchTranscript } from '#lib/transcript-search.js';
	import * as MessageScroller from '#lib/components/ui/message-scroller/index.js';
	import { config, updateConfig } from '#lib/config.svelte.js';
	import { MAX_TITLE_LENGTH, isSessionKey, normalizeTitle } from '#lib/session-actions.js';
	import {
		customTitle,
		metadataState,
		sessionTags,
		sessionTitle,
		setCustomTitle
	} from '#lib/session-actions.svelte.js';
	import ArrowLeftIcon from '@lucide/svelte/icons/arrow-left';
	import BrainIcon from '@lucide/svelte/icons/brain';
	import CheckIcon from '@lucide/svelte/icons/check';
	import PencilIcon from '@lucide/svelte/icons/pencil';
	import FileDiffIcon from '@lucide/svelte/icons/file-diff';
	import FileOutputIcon from '@lucide/svelte/icons/file-output';
	import SettingsIcon from '@lucide/svelte/icons/settings';
	import WrenchIcon from '@lucide/svelte/icons/wrench';
	import ArrowDownIcon from '@lucide/svelte/icons/arrow-down';
	import ArrowUpIcon from '@lucide/svelte/icons/arrow-up';
	import SearchIcon from '@lucide/svelte/icons/search';
	import XIcon from '@lucide/svelte/icons/x';
	import { tick, untrack } from 'svelte';

	let props: {
		chatKey: string;
		agent: Agent | null;
		sessionId: string | null;
		runId: number | null;
		searchQuery?: string;
		searchHints?: string;
		/** Pane label in the compare view. Without it, the chat is the page. */
		label?: string;
		/** Only the active chat takes page-wide shortcuts and palette actions. */
		active?: boolean;
		/** A pane that is mounted but not shown does not mark output as read. */
		hidden?: boolean;
		/** Called when a run gives the chat a new session ID. */
		onsession?: (agent: Agent, id: string) => void;
	} = $props();

	// A long session has thousands of blocks. Show the newest ones first.
	const PAGE = 150;

	let agent = $state(untrack(() => props.agent));
	let sessionId = $state(untrack(() => props.sessionId));
	const memory = provideChatMemory(untrack(() =>
		props.agent && props.sessionId ? `${props.agent}:${props.sessionId}` : undefined
	));
	let initialReading = $state.raw(untrack(() => $state.snapshot(memory.state)));
	let title = $state('');
	let cwd = $state('');
	let blocks = $state<Block[]>([]);
	let firstShown = $state(0);
	let loading = $state(true);
	let error = $state('');
	/** ID of the run in progress, if there is one. */
	let running = $state<number>();
	let latest = $state<Run>();
	let trackedQueue = $state<number>();
	let connectingQueueRun = 0;
	const queue = $derived(queueForChat(queueState.queues, trackedQueue, agent, sessionId, latest?.id, props.runId));
	const queueing = $derived(Boolean(queue?.items.length));
	let draftAlias = $state<string>();
	const draftKey = $derived(agent && sessionId ? `${agent}:${sessionId}` :
		latest ? `run:${latest.started}:${latest.id}` : undefined);
	const sessionKey = $derived(
		agent && sessionId && isSessionKey(`${agent}:${sessionId}`) ? `${agent}:${sessionId}` : undefined
	);
	const displayTitle = $derived(sessionKey ? sessionTitle(sessionKey, title) : title);
	const tags = $derived(sessionKey ? sessionTags(sessionKey) : []);
	let renaming = $state(false);
	let renameDraft = $state('');
	let renameInput = $state<HTMLInputElement | null>(null);
	let transcript = $state.raw<Session>();
	const directoryEntry = $derived(
		directory.entries?.find((e) =>
			sessionId ? e.agent === agent && e.id === sessionId : e.run?.id === props.runId
		)
	);
	const project = $derived(
		transcript?.project ??
			latest?.project ??
			directoryEntry?.project ??
			(cwd ? directory.entries?.find((e) => e.cwd === cwd && e.project)?.project : undefined)
	);
	const currentProjectKey = $derived(projectKey(project, cwd));
	const currentProjectName = $derived(project?.name || cwd.split('/').filter(Boolean).at(-1));
	const model = $derived.by(() => {
		const saved = directoryEntry?.model && (!transcript || directoryEntry.updated >= transcript.updated)
			? directoryEntry : transcript;
		return modelSettings(saved, latest);
	});
	const usage = $derived.by(() => {
		const saved = directoryEntry?.usage && (!transcript || directoryEntry.updated >= transcript.updated)
			? directoryEntry : transcript;
		return selectUsage(saved, latest);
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
	let toMessage = $state<(id: string, offset?: number) => void>();
	let viewport = $state<HTMLElement | null>(null);
	let atEnd = $state(true);
	let ready = $state(false);
	let unreadId = $state<string>();
	let dividerId = $state<string>();
	let jumpTarget = $state<string>();
	let searchOpen = $state(Boolean(untrack(() => props.searchQuery)));
	let query = $state(untrack(() => props.searchQuery ?? ''));
	let selectedMatch = $state(0);
	let filesOpen = $state(false);
	let handoffOpen = $state(false);
	let composer = $state<ReturnType<typeof Composer>>();
	const hints = $derived.by(() => {
		try {
			const parsed = JSON.parse(props.searchHints || '[]');
			return Array.isArray(parsed) ? parsed.filter((text): text is string => typeof text === 'string') : [];
		} catch { return []; }
	});
	const matches = $derived(searchTranscript(blocks, searchOpen ? query : '', query === props.searchQuery ? hints : []));
	const matchById = $derived(new Map(matches.map((match) => [match.id, match])));
	let captureFrame = 0;
	let initializing = false;
	let replayReady = $state(false);
	let settling = $state(false);
	let jumpSequence = 0;
	/** Counts the changes of the messages. */
	let changes = $state(0);

	type Saved = { session: Session; events: AgentEvent[] };

	/** Show a saved session. */
	function show(data: Saved) {
		const holding = ready && !atEnd ? $state.snapshot(memory.state) : undefined;
		const previousDivider = blocks.find((block) => block.id === dividerId);
		const dividerMarker = previousDivider && marker(previousDivider, blocks);
		transcript = data.session;
		title = data.session.title;
		cwd = data.session.cwd;
		const list: Block[] = [];
		index.clear();
		for (const event of data.events) applyEvent(list, index, event);
		blocks = list;
		if (!ready) firstShown = Math.max(0, blocks.length - PAGE);
		if (dividerMarker) {
			const divider = markerIndex(blocks, dividerMarker);
			dividerId = divider >= 0 ? blocks[divider].id : undefined;
		}
		saved = data.events.length;
		changes++;
		if (holding) {
			const position = markerIndex(blocks, holding.anchorMarker);
			if (position >= 0) void jumpToBlock(blocks[position].id, holding.offset);
		}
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
		let reloading = false;
		let reloadAgain = false;
		const reload = async () => {
			if (reloading) { reloadAgain = true; return; }
			reloading = true;
			do {
				reloadAgain = false;
				const revision = changes;
				const data = await api<Saved>(path).catch(() => null);
				if (watcher !== stream || destroyed) break;
				if (changes !== revision) {
					reloadAgain = true;
					continue;
				}
				if (data) show(data);
			} while (reloadAgain);
			reloading = false;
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
			if (watcher !== stream || destroyed) return;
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

	$effect(() => {
		const incoming = props.searchQuery ?? '';
		query = incoming;
		searchOpen = Boolean(incoming);
	});

	function rowId(blockId: string) {
		return items.find((item) => item.type === 'tool-group'
			? item.blocks.some((block) => block.id === blockId)
			: item.id === blockId)?.id ?? blockId;
	}

	async function jumpToBlock(id: string, offset = 0) {
		const sequence = ++jumpSequence;
		settling = true;
		jumpTarget = id;
		const position = blocks.findIndex((block) => block.id === id);
		if (position >= 0) firstShown = Math.min(firstShown, position);
		await tick();
		if (destroyed || sequence !== jumpSequence) return;
		toMessage?.(rowId(id), offset);
		await new Promise<void>((resolve) => requestAnimationFrame(() => resolve()));
		if (destroyed || sequence !== jumpSequence) return;
		// Markdown and expanded tools can settle after the first layout.
		toMessage?.(rowId(id), offset);
		await new Promise<void>((resolve) => requestAnimationFrame(() => resolve()));
		if (destroyed || sequence !== jumpSequence) return;
		settling = false;
		scheduleCapture();
	}

	async function jumpMatch(index: number) {
		if (!matches.length) return;
		selectedMatch = (index + matches.length) % matches.length;
		await jumpToBlock(matches[selectedMatch].id, 12);
	}

	function closeSearch() {
		searchOpen = false;
		query = '';
		handledQuery = '';
		const url = new URL((page.shallow?.url ?? page.url).href);
		if (url.searchParams.has('q') || url.searchParams.has('match')) {
			url.searchParams.delete('q');
			url.searchParams.delete('match');
			replaceState(url, { ...page.state });
		}
	}

	function goLatest() {
		closeSearch();
		jumpTarget = undefined;
		unreadId = undefined;
		dividerId = undefined;
		toEnd?.();
	}

	function captureReading() {
		if (!ready || !viewport || destroyed || settling) return;
		const bounds = viewport.getBoundingClientRect();
		const rows = Array.from(viewport.querySelectorAll<HTMLElement>('[data-message-id]'));
		const first = rows.find((row) => row.getBoundingClientRect().bottom > bounds.top + 1);
		if (first) {
			const id = first.dataset.messageId!;
			const item = items.find((item) => item.id === id);
			const block = item?.type === 'tool-group' ? item.blocks[0] : item?.block;
			memory.state.anchor = block?.id ?? id;
			memory.state.anchorSignature = block && signature(block);
			if (block && (memory.state.anchorMarker?.id !== block.id ||
				memory.state.anchorMarker.signature !== memory.state.anchorSignature)) {
				memory.state.anchorMarker = marker(block, blocks);
			}
			memory.state.offset = first.getBoundingClientRect().top - bounds.top;
		}
		const endVisible = Boolean(rows.at(-1) && rows.at(-1)!.getBoundingClientRect().bottom <= bounds.bottom + 8);
		memory.state.atEnd = endVisible;
		if (!document.hidden && !props.hidden && !directory.switcher && !searchOpen) {
			const last = rows.findLast((row) => row.getBoundingClientRect().bottom <= bounds.bottom + 8);
			const item = items.find((item) => item.id === last?.dataset.messageId);
			const block = endVisible ? blocks.at(-1) : item?.type === 'tool-group' ? item.blocks.at(-1) : item?.block;
			if (block) {
				const readAt = markerIndex(blocks, memory.state.read);
				const nextAt = blocks.findIndex((b) => b.id === block.id);
				if (nextAt >= readAt && (memory.state.read?.id !== block.id ||
					memory.state.read.signature !== signature(block))) {
					memory.state.read = marker(block, blocks);
				}
			}
		}
		const unread = firstUnread(blocks, memory.state.read);
		unreadId = unread >= 0 ? blocks[unread].id : undefined;
		memory.save();
	}

	function scheduleCapture() {
		cancelAnimationFrame(captureFrame);
		captureFrame = requestAnimationFrame(() => untrack(captureReading));
	}

	async function initializeReading() {
		initializing = true;
		firstShown = Math.max(0, blocks.length - PAGE);
		const unread = firstUnread(blocks, initialReading.read);
		if (unread >= 0) unreadId = dividerId = blocks[unread].id;
		if (query && matches.length) {
			await jumpMatch(0);
			handledQuery = query;
		} else if (initialReading.anchor && !initialReading.atEnd) {
			const index = markerIndex(blocks, initialReading.anchorMarker);
			const anchor = (index >= 0 ? blocks[index] : undefined) ??
				blocks.find((block) => block.id === initialReading.anchor) ??
				blocks.find((block) => signature(block) === initialReading.anchorSignature);
			if (anchor) await jumpToBlock(anchor.id, initialReading.offset);
			else toEnd?.();
		} else if (unreadId) {
			await jumpToBlock(unreadId, 12);
		} else {
			await tick();
			toEnd?.();
		}
		await tick();
		// The scroller commits its edge state in an animation frame after a jump.
		// Don't acknowledge unread output using the initial, stale atEnd value.
		await new Promise<void>((resolve) => requestAnimationFrame(() => resolve()));
		if (destroyed) return;
		ready = true;
		scheduleCapture();
	}

	$effect(() => {
		if (!loading && replayReady && viewport && toMessage && !initializing) untrack(initializeReading);
	});

	let handledQuery = '';
	$effect(() => {
		if (!query) { handledQuery = ''; return; }
		if (!ready || !searchOpen || !matches.length || handledQuery === query) return;
		handledQuery = query;
		untrack(() => void jumpMatch(0));
	});

	// The scroller follows only at the bottom; new output never steals the reading position.
	$effect(() => {
		if (changes && ready) untrack(() => {
			const unread = firstUnread(blocks, memory.state.read);
			if (unread >= 0 && (!atEnd || document.hidden)) {
				unreadId = blocks[unread].id;
				dividerId ??= unreadId;
			}
			scheduleCapture();
		});
	});

	$effect(() => {
		if (ready && atEnd && !searchOpen && !directory.switcher && !props.hidden) untrack(scheduleCapture);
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
		replayReady = false;
		const stream = new EventSource(`/api/runs/${run.id}/events`);
		source = stream;
		stream.addEventListener('caught_up', () => {
			if (source === stream && !destroyed) replayReady = true;
		});
		stream.onmessage = (message) => {
			if (source !== stream || destroyed) return;
			const event = JSON.parse(message.data) as AgentEvent;
			if (event.type === 'model') {
				latest = { ...(latest ?? run), model: event.model, effort: event.effort };
				return;
			}
			if (event.type === 'usage') {
				const { type: _, ...incoming } = event;
				const base = latest ?? run;
				latest = { ...base, usage: mergeUsage(base.usage, incoming) };
				return;
			}
			applyEvent(blocks, index, event);
			if (!initializing) firstShown = Math.max(0, blocks.length - PAGE);
			changes++;
			if (event.type === 'session' && agent && event.session_id !== sessionId) {
				sessionId = event.session_id;
				memory.rekey(`${agent}:${sessionId}`);
				if (!initializing) initialReading = $state.snapshot(memory.state);
				// Keep the session in the address, so that a reload opens it again.
				if (props.onsession) props.onsession(agent, event.session_id);
				else {
					const url = `/chat?agent=${agent}&id=${encodeURIComponent(event.session_id)}`;
					replaceState(url, { chat: untrack(() => props.chatKey) });
				}
			}
			if (event.type === 'status' && event.state !== 'running') {
				replayReady = true;
				latest = { ...(latest ?? run), state: event.state };
				if (event.state === 'error') error = event.detail ?? 'The agent stopped with an error.';
				if (event.state === 'stopped') stopped = true;
				finish(event.state === 'error');
			}
		};
		stream.onerror = () => {
			if (source !== stream || destroyed) return;
			// CLOSED means that the server refused the stream, for example after a restart.
			if (source?.readyState === EventSource.CLOSED) {
				error = 'The connection to the run was lost. Load the page again.';
				latest = undefined;
				replayReady = true;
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

	$effect(() => {
		const current = queue;
		if (!current || loading) return;
		trackedQueue = current.id;
		if (current.run_id === latest?.id || current.run_id === connectingQueueRun) return;
		connectingQueueRun = current.run_id;
		untrack(() => void connectQueuedRun(current.run_id));
	});

	async function connectQueuedRun(id: number) {
		try {
			const run = (await api<Run[]>('/runs')).find((run) => run.id === id);
			if (!run || destroyed || queue?.run_id !== id) return;
			const data = run.session_id
				? await api<Saved>(`/sessions/${run.agent}/${encodeURIComponent(run.session_id)}?limit=${run.base}`).catch(() => null)
				: null;
			if (destroyed || queue?.run_id !== id) return;
			if (data) show(data);
			agent = run.agent;
			attach(run);
		} catch (e) {
			error = (e as Error).message;
		} finally {
			if (connectingQueueRun === id) connectingQueueRun = 0;
		}
	}

	async function load() {
		try {
			const runs = await api<Run[]>('/runs');
			if (destroyed) return;
			const mine = runs.find((r) => r.id === props.runId);
			draftAlias = mine ? `run:${mine.started}:${mine.id}` : undefined;
			if (draftAlias && !memory.key) memory.rekey(draftAlias);
			agent ??= mine?.agent ?? null;
			sessionId ??= mine?.session_id ?? null;
			const key = agent && sessionId ? `${agent}:${sessionId}` : mine ? `run:${mine.started}:${mine.id}` : undefined;
			if (key && memory.key !== key) {
				memory.rekey(key);
			}
			initialReading = $state.snapshot(memory.state);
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
				replayReady = true;
				if (latest?.state === 'error') error = latest.detail ?? 'The last run failed.';
				watch();
			}
		} catch (e) {
			error = (e as Error).message;
			replayReady = true;
		} finally {
			loading = false;
		}
	}

	$effect(() => {
		const run = latest;
		if (loading || !ready || settling || !atEnd || searchOpen || directory.switcher || props.hidden || !run || !['done', 'error'].includes(run.state)) return;
		const acknowledge = () => {
			const last = viewport && Array.from(viewport.querySelectorAll<HTMLElement>('[data-message-id]')).at(-1);
			if (!document.hidden && viewport && last &&
				last.getBoundingClientRect().bottom <= viewport.getBoundingClientRect().bottom + 8) {
				untrack(() => markSeen(run));
			}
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
			const unread = firstUnread(blocks, memory.state.read);
			if (!document.hidden && ready && atEnd && unread >= 0 && !searchOpen) {
				unreadId = dividerId = blocks[unread].id;
				void jumpToBlock(unreadId, 12);
			} else captureReading();
			if (document.visibilityState === 'visible' && !loading && running === undefined) watch(true);
		};
		window.addEventListener('pagehide', captureReading);
		document.addEventListener('visibilitychange', onVisible);
		return () => {
			captureReading();
			memory.save();
			cancelAnimationFrame(captureFrame);
			window.removeEventListener('pagehide', captureReading);
			document.removeEventListener('visibilitychange', onVisible);
			destroyed = true;
			clearTimeout(forceTimer);
			source?.close();
			watcher?.close();
			directory.handoff = false;
		};
	});

	// The palette opens the handoff of the active chat.
	$effect(() => {
		if (directory.handoff && props.active !== false) {
			handoffOpen = true;
			directory.handoff = false;
		}
	});

	async function send(prompt: string, mode: Mode, model?: string, effort?: string) {
		error = '';
		stopped = false;
		try {
			const run = await api<Run>('/runs', { agent, session_id: sessionId, cwd, prompt, mode, model, effort });
			attach(run);
			// An explicit send opts back into following the response.
			goLatest();
			return true;
		} catch (e) {
			error = (e as Error).message;
			return false;
		}
	}

	async function enqueue(prompt: string, mode: Mode, model?: string, effort?: string) {
		const run = queue?.origin_run_id ?? running ?? latest?.id;
		if (!run) {
			error = 'Start a run before queueing messages.';
			return false;
		}
		error = '';
		try {
			const queued = await enqueueMessage(run, prompt, mode, model, effort, props.chatKey);
			trackedQueue = queued.id;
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
			props.active !== false &&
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
			.slice(firstShown)
			// Some agents send reasoning with no text. Do not show an empty block.
			.filter((b) => b.streaming || b.kind === 'tool' || b.text.trim())
			.filter((b) => (b.kind === 'reasoning' ? config.show_thoughts || matchById.has(b.id) || dividerId === b.id || jumpTarget === b.id : true))
			.filter((b) => (b.kind === 'tool' ? config.show_tools || matchById.has(b.id) || dividerId === b.id || jumpTarget === b.id : true))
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
			if (block.kind === 'tool' && block.tool && !matchById.has(block.id) && block.id !== dividerId && block.id !== jumpTarget) {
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

	async function startRename() {
		if (!sessionKey) return;
		metadataState.error = '';
		renameDraft = customTitle(sessionKey) ?? title;
		renaming = true;
		await tick();
		renameInput?.focus();
		renameInput?.select();
	}

	function saveRename(event?: SubmitEvent) {
		event?.preventDefault();
		if (!sessionKey) return;
		const normalized = normalizeTitle(renameDraft);
		if (!customTitle(sessionKey) && normalized === normalizeTitle(title)) {
			renaming = false;
			return;
		}
		if (setCustomTitle(sessionKey, normalized)) renaming = false;
	}
</script>

<svelte:head>
	{#if !props.label}<title>{displayTitle || 'Chat'} · Agent Switchboard</title>{/if}
</svelte:head>
<svelte:window onkeydown={onKeyDown} />

<main class={['flex flex-col', props.label ? 'h-full min-h-0 min-w-0' : 'h-dvh']}>
	<header class={['flex flex-wrap items-center gap-2 border-b px-2 pb-2', props.label ? 'pt-2' : 'pt-[calc(env(safe-area-inset-top)+0.5rem)]']}>
		<Button href="/" variant="ghost" size="icon-sm" aria-label="Back to sessions"><ArrowLeftIcon /></Button>
		<div class="flex min-w-0 flex-1 flex-col">
			<div class="flex items-center gap-2">
				{#if props.label}
					<span
						class={['inline-flex size-5 shrink-0 items-center justify-center rounded text-xs font-semibold',
							props.active ? 'bg-primary text-primary-foreground' : 'bg-muted text-muted-foreground']}
						title={`Session ${props.label}`}
					>{props.label}</span>
				{/if}
				{#if renaming && sessionKey}
					<form class="flex min-w-0 flex-1 items-center gap-1" onsubmit={saveRename}>
						<Input
							bind:ref={renameInput}
							bind:value={renameDraft}
							maxlength={MAX_TITLE_LENGTH}
							aria-label="Session name"
							placeholder={title || 'Derived title'}
							class="h-7 min-w-0 flex-1 text-sm"
							onkeydown={(event) => {
								if (event.key === 'Escape') {
									event.preventDefault();
									renaming = false;
									metadataState.error = '';
								}
							}}
						/>
						<Button type="submit" variant="ghost" size="icon-sm" aria-label="Save session name" title="Save">
							<CheckIcon />
						</Button>
						<Button
							type="button"
							variant="ghost"
							size="icon-sm"
							aria-label="Cancel rename"
							title="Cancel"
							onclick={() => {
								renaming = false;
								metadataState.error = '';
							}}
						>
							<XIcon />
						</Button>
					</form>
				{:else}
					<h1 class="line-clamp-2 text-sm font-medium wrap-anywhere sm:line-clamp-1" title={displayTitle || 'New session'}>
						{displayTitle || 'New session'}
					</h1>
					{#if sessionKey && !loading}
						<Button
							variant="ghost"
							size="icon-sm"
							class="size-6 shrink-0 text-muted-foreground"
							aria-label="Rename session"
							title="Rename session"
							onclick={startRename}
						>
							<PencilIcon class="size-3.5" />
						</Button>
					{/if}
				{/if}
				{#if !loading && !renaming}
					<span class="hidden sm:contents">
						<SessionStatus status={running !== undefined ? 'running' : latest?.state ?? 'idle'} />
					</span>
				{/if}
			</div>
			{#if renaming && metadataState.error}
				<p role="alert" class="text-xs text-destructive">{metadataState.error}</p>
			{/if}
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
			<Button
				variant={filesOpen ? 'secondary' : 'ghost'}
				size="icon-sm"
				class={filesOpen ? '' : 'text-muted-foreground/60'}
				aria-pressed={filesOpen}
				aria-label={filesOpen ? 'Hide changed files' : 'Show changed files'}
				title={filesOpen ? 'Hide changed files' : 'Show changed files'}
				onclick={() => (filesOpen = !filesOpen)}
			>
				<FileDiffIcon />
			</Button>
			<Button
				variant="ghost"
				size="icon-sm"
				class="text-muted-foreground/60"
				aria-label="Handoff"
				title="Handoff"
				disabled={loading}
				onclick={() => (handoffOpen = true)}
			>
				<FileOutputIcon />
			</Button>
			<Button href="/settings" variant="ghost" size="icon-sm" aria-label="Settings" title="Settings">
				<SettingsIcon />
			</Button>
		</div>
		{#if !loading}
			<div class="flex w-full flex-wrap items-center gap-x-2 gap-y-1 px-1 sm:pl-9">
				<span class="contents sm:hidden">
					<SessionStatus status={running !== undefined ? 'running' : latest?.state ?? 'idle'} />
				</span>
				<ModelLabel info={model} full />
				{#if usage}
					<span class="border-l pl-2">
						<UsageIndicator {usage} />
					</span>
				{/if}
				{#if tags.length}
					<span class="flex flex-wrap items-center gap-1">
						{#each tags as tag (tag)}
							<span class="inline-flex items-center rounded-full bg-secondary px-1.5 py-0.5 text-[11px] leading-none font-medium text-secondary-foreground">
								#{tag}
							</span>
						{/each}
					</span>
				{/if}
			</div>
		{/if}
	</header>

	<div class="flex flex-wrap items-center gap-2 border-b px-3 py-1.5">
		<Button variant="ghost" size="sm" aria-expanded={searchOpen} onclick={() => {
			if (searchOpen) closeSearch();
			else searchOpen = true;
		}}>
			<SearchIcon /> Find in session
		</Button>
		{#if unreadId}
			<Button variant="secondary" size="sm" onclick={() => jumpToBlock(unreadId!, 12)}>
				Jump to unread
			</Button>
		{/if}
		{#if !atEnd}
			<Button variant="ghost" size="sm" class="ml-auto" onclick={goLatest}><ArrowDownIcon /> Latest</Button>
		{/if}
	</div>
	{#if searchOpen}
		<div class="flex flex-wrap items-center gap-2 border-b px-3 py-2">
			<Input
				type="search"
				bind:value={query}
				aria-label="Find in session"
				placeholder="Find in this session"
				class="min-w-32 flex-1"
				onkeydown={(event) => {
					if (event.key === 'Enter') { event.preventDefault(); void jumpMatch(selectedMatch + (event.shiftKey ? -1 : 1)); }
				}}
			/>
			<span class="text-xs text-muted-foreground" role="status">
				{matches.length ? `${Math.min(selectedMatch + 1, matches.length)} of ${matches.length}` : 'No matching messages'}
			</span>
			<Button variant="ghost" size="icon-sm" aria-label="Previous match" disabled={!matches.length} onclick={() => jumpMatch(selectedMatch - 1)}><ArrowUpIcon /></Button>
			<Button variant="ghost" size="icon-sm" aria-label="Next match" disabled={!matches.length} onclick={() => jumpMatch(selectedMatch + 1)}><ArrowDownIcon /></Button>
			<Button variant="ghost" size="icon-sm" aria-label="Close session search" onclick={closeSearch}><XIcon /></Button>
		</div>
	{/if}

	<HandoffDialog
		bind:open={handoffOpen}
		{agent}
		{sessionId}
		{cwd}
		title={displayTitle}
		{model}
		project={directoryEntry?.project ?? transcript?.project ?? latest?.project}
		{blocks}
	/>

	{#if filesOpen}
		<FilesPanel {agent} {sessionId} {blocks} oncomment={(text) => composer?.insert(text)} />
	{/if}

	<MessageScroller.Provider autoScroll defaultScrollPosition="start">
		<ScrollEnd bind:toEnd bind:toMessage bind:atEnd {viewport} />
		<MessageScroller.Root class="flex-1">
			<MessageScroller.Viewport bind:ref={viewport} onscroll={scheduleCapture}>
				<MessageScroller.Content class="flex flex-col gap-3 px-4 py-4">
					{#if loading || !replayReady}
						<p class="text-sm text-muted-foreground">Loading the session…</p>
					{/if}
					{#if firstShown > 0}
						<Button variant="outline" size="sm" class="self-center" onclick={() => (firstShown = Math.max(0, firstShown - PAGE))}>
							Show earlier messages ({firstShown})
						</Button>
					{/if}
					{#each items as item (item.id)}
						{@const match = matchById.get(item.id)}
						<MessageScroller.Item
							messageId={item.id}
							data-search-active={match && matches[selectedMatch]?.id === item.id ? '' : undefined}
							class={[
								'[content-visibility:visible]',
								match && 'rounded-lg border border-primary/40 p-3 data-search-active:ring-2 data-search-active:ring-primary',
							]}
						>
							{#if item.id === dividerId}
								<div class="mb-3 flex items-center gap-3 text-xs font-medium text-primary" role="separator">
									<span class="h-px flex-1 bg-primary/40"></span>New messages<span class="h-px flex-1 bg-primary/40"></span>
								</div>
							{/if}
							{#if match}
								<p class="mb-3 rounded bg-muted p-2 text-xs whitespace-pre-wrap wrap-anywhere" aria-label="Search match">
									{#each match.parts as part, index (index)}{#if part.hit}<mark class="rounded-xs bg-(--search-hit-bg) text-(--search-hit-fg)">{part.text}</mark>{:else}{part.text}{/if}{/each}
								</p>
							{/if}
							{#if item.type === 'tool-group'}
								<ToolGroup blocks={item.blocks} />
							{:else}
								<BlockView block={item.block} forceOpen={Boolean(match)} />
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
			<MessageScroller.Button behavior="instant" onclick={goLatest} />
		</MessageScroller.Root>
	</MessageScroller.Provider>

	<footer class="flex flex-col gap-2 px-3 pt-1 pb-[calc(env(safe-area-inset-bottom)+0.75rem)]">
		{#if queue}<MessageQueue {queue} />{/if}
		{#if error}
			<p class="max-h-32 overflow-y-auto rounded-lg border border-destructive/30 px-3 py-2 text-xs whitespace-pre-wrap text-destructive">
				{error}
			</p>
		{/if}
		{#if !loading}
			<CheckoutNotice entry={directoryEntry} />
			<Composer
				bind:this={composer}
				{draftKey}
				{draftAlias}
				{agent}
				projectKey={currentProjectKey}
				projectName={currentProjectName}
				running={running !== undefined}
				{queueing}
				{stopping}
				{forceStop}
				placeholder={props.label ? `Message ${props.label}: ${displayTitle || 'New session'}` : undefined}
				onsend={send}
				onqueue={enqueue}
				onstop={stop}
			/>
		{/if}
	</footer>
</main>

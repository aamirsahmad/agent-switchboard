import { api, type Run, type Session } from '#lib/api.svelte.js';
import { runKey, sessionList, type Entry } from '#lib/sessions.js';
import {
	SNOOZE_STORAGE_KEY, attentionList, parseSnoozes, snoozeUntil, type SnoozeOption
} from '#lib/attention.js';
import { isArchived } from '#lib/session-actions.svelte.js';
import { loadQueues } from '#lib/queues.svelte.js';

// Polls replace the full snapshot. Avoid proxying thousands of read-only sessions.
class Directory {
	entries = $state.raw<Entry[]>();
	// Polls replace entries every few seconds, which also ends expired snoozes.
	attention = $derived(attentionList(
		this.entries ?? [], new Set(review.seen), review.snoozed, Date.now(), isArchived
	));
	error = $state('');
	switcher = $state(false);
	/** The handoff dialog of the open chat. */
	handoff = $state(false);
}
export const directory = new Directory();

export function watchDirectory() {
	let disposed = false;
	let pending = false;
	async function refresh() {
		if (pending || document.hidden) return;
		pending = true;
		try {
			const [sessions, runs] = await Promise.all([
				api<Session[]>('/sessions'), api<Run[]>('/runs'), loadQueues()
			]);
			if (!disposed) {
				directory.entries = sessionList(sessions, runs);
				directory.error = '';
			}
		} catch (e) {
			if (!disposed) directory.error = (e as Error).message;
		} finally {
			pending = false;
		}
	}

	const syncReviews = (event: StorageEvent) => {
		if (event.key === SEEN || event.key === null) review.seen = readSeen();
		if (event.key === SNOOZE_STORAGE_KEY || event.key === null) review.snoozed = readSnoozed();
	};
	void refresh();
	window.addEventListener('storage', syncReviews);
	document.addEventListener('visibilitychange', refresh);
	const timer = setInterval(refresh, 3000);
	return () => {
		disposed = true;
		window.removeEventListener('storage', syncReviews);
		document.removeEventListener('visibilitychange', refresh);
		clearInterval(timer);
	};
}

const SEEN = 'sb_seen_runs';
function readSeen() {
	try {
		return localStorage.getItem(SEEN)?.split(',') ?? [];
	} catch {
		return [];
	}
}
const review = $state({ seen: readSeen(), snoozed: readSnoozed() });

function readSnoozed() {
	try {
		return parseSnoozes(localStorage.getItem(SNOOZE_STORAGE_KEY), Date.now());
	} catch {
		return {};
	}
}

function save(key: string, value: string) {
	try {
		localStorage.setItem(key, value);
	} catch {
		// The current page still reflects reviews when browser storage is blocked.
	}
}

/** Mark a run, or a pending item key, as reviewed. */
export function markSeen(item: Run | string) {
	const key = typeof item === 'string' ? item : runKey(item);
	if (review.seen.includes(key)) return;
	// The server keeps only the last 50 finished runs. Don't retain unbounded history.
	review.seen = [...new Set([...review.seen, ...readSeen(), key])].slice(-100);
	save(SEEN, review.seen.join(','));
}

/** A reviewed completion or failure can go back to the inbox. */
export function canMarkUnread(entry: Entry) {
	return Boolean(entry.run && ['done', 'error'].includes(entry.run.state) && review.seen.includes(runKey(entry.run)));
}

export function markUnread(entry: Entry) {
	if (!entry.run) return;
	const key = runKey(entry.run);
	review.seen = readSeen().filter((k) => k !== key);
	save(SEEN, review.seen.join(','));
	setSnooze(entry.key);
}

/** Hide a session from attention, or end its snooze when `option` is absent. */
export function setSnooze(key: string, option?: SnoozeOption) {
	const now = Date.now();
	const { [key]: _, ...rest } = readSnoozed();
	review.snoozed = option ? { ...rest, [key]: { since: now, until: snoozeUntil(option, now) } } : rest;
	save(SNOOZE_STORAGE_KEY, JSON.stringify(review.snoozed));
}

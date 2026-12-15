import { api, type Run, type Session } from '#lib/api.svelte.js';
import { runKey, sessionList, type Entry } from '#lib/sessions.js';

// Polls replace the full snapshot. Avoid proxying thousands of read-only sessions.
class Directory {
	entries = $state.raw<Entry[]>();
	attention = $derived(this.entries?.filter(needsAttention) ?? []);
	error = $state('');
	switcher = $state(false);
}
export const directory = new Directory();

export function watchDirectory() {
	let disposed = false;
	let pending = false;
	async function refresh() {
		if (pending || document.hidden) return;
		pending = true;
		try {
			const [sessions, runs] = await Promise.all([api<Session[]>('/sessions'), api<Run[]>('/runs')]);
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
	return localStorage.getItem(SEEN)?.split(',') ?? [];
}
const review = $state({ seen: readSeen() });

function needsAttention(entry: Entry) {
	return entry.run && (entry.status === 'done' || entry.status === 'error')
		&& !review.seen.includes(runKey(entry.run));
}

export function markSeen(run: Run) {
	const key = runKey(run);
	if (review.seen.includes(key)) return;
	// The server keeps only the last 50 finished runs. Don't retain unbounded history.
	review.seen = [...readSeen(), key].slice(-100);
	localStorage.setItem(SEEN, review.seen.join(','));
}

import type { Pending } from './api.svelte.js';
import type { Entry } from './sessions.js';

export const SNOOZE_STORAGE_KEY = 'sb_snoozed_sessions';

/** Listed in priority order. */
export const CATEGORIES = {
	question: 'Question',
	approval: 'Approval needed',
	failed: 'Failed',
	review: 'Ready for review'
};
export type Category = keyof typeof CATEGORIES;
const ORDER = Object.keys(CATEGORIES);

export interface AttentionItem {
	entry: Entry;
	category: Category;
	/** The review marker that dismisses this item. */
	key: string;
	pending?: Pending;
}

/** Times in milliseconds since the Unix epoch. */
export interface Snooze {
	since: number;
	until: number;
}
export type Snoozes = Record<string, Snooze>;

export const SNOOZE_OPTIONS = {
	hour: '1 hour',
	four: '4 hours',
	tomorrow: 'Until tomorrow'
};
export type SnoozeOption = keyof typeof SNOOZE_OPTIONS;

// Same format as runKey in sessions.ts.
const runKey = (entry: Entry) => entry.run && `${entry.run.started}:${entry.run.id}`;

/** Use only reported states. Silence never means that an agent waits. */
export function attentionItem(entry: Entry, seen: ReadonlySet<string>): AttentionItem | undefined {
	const pending = entry.pending ?? entry.run?.pending;
	if (pending && !seen.has(`pending:${pending.id}`)) {
		return { entry, category: pending.kind, key: `pending:${pending.id}`, pending };
	}
	const key = runKey(entry);
	if (!key || seen.has(key) || (entry.status !== 'done' && entry.status !== 'error')) return;
	return { entry, category: entry.status === 'error' ? 'failed' : 'review', key };
}

export function attentionList(
	entries: Entry[],
	seen: ReadonlySet<string>,
	snoozes: Snoozes,
	now: number,
	hidden: (key: string) => boolean = () => false
): AttentionItem[] {
	return entries
		.flatMap((entry) => {
			if (hidden(entry.key) || isSnoozed(snoozes[entry.key], entry, now)) return [];
			return attentionItem(entry, seen) ?? [];
		})
		.sort((a, b) => ORDER.indexOf(a.category) - ORDER.indexOf(b.category) || b.entry.updated - a.entry.updated);
}

/** A snooze ends at its time, or when the session has activity after it started. */
export function isSnoozed(snooze: Snooze | undefined, entry: Entry, now: number) {
	return Boolean(snooze) && now < snooze!.until && entry.updated * 1000 <= snooze!.since;
}

export function snoozeUntil(option: SnoozeOption, now: number) {
	if (option === 'hour') return now + 3_600_000;
	if (option === 'four') return now + 4 * 3_600_000;
	const morning = new Date(now);
	morning.setDate(morning.getDate() + 1);
	morning.setHours(9, 0, 0, 0);
	return morning.getTime();
}

/** Drop invalid and expired snoozes. */
export function parseSnoozes(raw: string | null, now: number): Snoozes {
	try {
		const value = JSON.parse(raw ?? '{}');
		if (!value || typeof value !== 'object' || Array.isArray(value)) return {};
		return Object.fromEntries(
			Object.entries(value as Record<string, Partial<Snooze>>).filter(
				([, s]) => typeof s?.since === 'number' && typeof s?.until === 'number' && s.until > now
			)
		) as Snoozes;
	} catch {
		return {};
	}
}


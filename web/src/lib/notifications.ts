import type { AttentionItem, Category } from './attention.js';

export const NOTIFY_STORAGE_KEY = 'sb_notifications';

/** Same shape as `Prefs` in server/src/push.rs. */
export interface NotifyPrefs {
	categories: Category[];
	/** Session keys that never notify. */
	muted: string[];
	/** Session keys that notify for each category. */
	followed: string[];
	/** Local `HH:MM` times. The end is not included. */
	quiet: { start: string; end: string } | null;
	/** Minutes east of UTC. */
	utc_offset: number;
}

export const DEFAULT_PREFS: NotifyPrefs = {
	categories: ['question', 'approval', 'failed'],
	muted: [],
	followed: [],
	quiet: null,
	utc_offset: 0
};

/** How this page can notify. */
export type Support = 'push' | 'page' | 'unsupported' | 'insecure';

export const SUPPORT_TEXT: Record<Support, string> = {
	push: 'Notifications arrive when Switchboard is closed.',
	page: 'This browser has no Web Push. Notifications arrive only while Switchboard is open.',
	unsupported:
		'This browser does not support notifications. On iPhone and iPad, add Switchboard to the Home Screen first.',
	insecure:
		'Notifications need HTTPS or localhost. Open Switchboard over HTTPS, for example with `tailscale serve`.'
};

export function detectSupport(env: {
	secure: boolean;
	notification: boolean;
	serviceWorker: boolean;
	push: boolean;
}): Support {
	if (!env.secure) return 'insecure';
	if (!env.notification) return 'unsupported';
	return env.serviceWorker && env.push ? 'push' : 'page';
}

const CATEGORY_KEYS: readonly string[] = ['question', 'approval', 'failed', 'review'];
const TIME = /^([01]\d|2[0-3]):[0-5]\d$/;

/** Saved preferences. Invalid parts fall back to the defaults. */
export function parsePrefs(raw: string | null): NotifyPrefs & { enabled: boolean } {
	let value: Record<string, unknown> = {};
	try {
		const parsed = JSON.parse(raw ?? '{}');
		if (parsed && typeof parsed === 'object' && !Array.isArray(parsed)) value = parsed;
	} catch {
		// Use the defaults.
	}
	const keys = (list: unknown) =>
		Array.isArray(list) ? list.filter((k): k is string => typeof k === 'string') : [];
	const quiet = value.quiet as NotifyPrefs['quiet'];
	return {
		enabled: value.enabled === true,
		categories: Array.isArray(value.categories)
			? (value.categories.filter((c) => CATEGORY_KEYS.includes(c)) as Category[])
			: [...DEFAULT_PREFS.categories],
		muted: keys(value.muted),
		followed: keys(value.followed),
		quiet: quiet && TIME.test(quiet.start) && TIME.test(quiet.end) ? { start: quiet.start, end: quiet.end } : null,
		utc_offset: 0
	};
}

/** Minutes east of UTC, as the server expects. */
export function utcOffset(date: Date) {
	return -date.getTimezoneOffset();
}

/** Add or remove a key. Returns a new list. */
export function toggleKey(list: readonly string[], key: string, on: boolean) {
	const rest = list.filter((k) => k !== key);
	return on ? [...rest, key] : rest;
}

function minutes(hhmm: string) {
	const [h, m] = hhmm.split(':').map(Number);
	return h * 60 + m;
}

/** Same rules as `Prefs::wants` on the server. `date` is local time. */
export function wants(prefs: NotifyPrefs, category: Category, key: string, date: Date) {
	if (prefs.muted.includes(key) || isQuiet(prefs.quiet, date)) return false;
	return prefs.followed.includes(key) || prefs.categories.includes(category);
}

export function isQuiet(quiet: NotifyPrefs['quiet'], date: Date) {
	if (!quiet) return false;
	const [start, end] = [minutes(quiet.start), minutes(quiet.end)];
	const now = date.getHours() * 60 + date.getMinutes();
	return start <= end ? start <= now && now < end : now >= start || now < end;
}

/**
 * Items for the page fallback that are new since the last call. The first
 * call only records the current items, so that a page load does not notify.
 */
export function newNotices(
	items: AttentionItem[],
	notified: Set<string> | undefined,
	prefs: NotifyPrefs,
	date: Date
): { notified: Set<string>; notify: AttentionItem[] } {
	const keys = new Set(items.map((item) => item.key));
	if (!notified) return { notified: keys, notify: [] };
	const notify = items.filter(
		(item) => !notified.has(item.key) && wants(prefs, item.category, item.entry.key, date)
	);
	return { notified: new Set([...notified, ...keys]), notify };
}

/** True if the window URL shows the same chat as the notification link. */
export function sameChat(windowUrl: string, link: string) {
	const a = new URL(windowUrl);
	const b = new URL(link, a);
	if (a.origin !== b.origin || a.pathname !== b.pathname) return false;
	const params = ['agent', 'id', 'run'];
	return params.every((p) => a.searchParams.get(p) === b.searchParams.get(p));
}

/** Decode a base64url VAPID key for `pushManager.subscribe`. */
export function decodeKey(base64url: string) {
	const base64 = base64url.replace(/-/g, '+').replace(/_/g, '/');
	const binary = atob(base64 + '='.repeat((4 - (base64.length % 4)) % 4));
	return Uint8Array.from(binary, (c) => c.charCodeAt(0));
}

/** The state that settings show. */
export function notifyStatus(support: Support, permission: NotificationPermission, enabled: boolean) {
	if (support === 'insecure') return 'Insecure origin';
	if (support === 'unsupported') return 'Unsupported';
	if (permission === 'denied') return 'Blocked by browser';
	if (enabled && permission === 'granted') return support === 'push' ? 'Enabled' : 'Enabled while open';
	return 'Off';
}

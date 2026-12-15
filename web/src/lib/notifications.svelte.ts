import { goto } from '$app/navigation';
import { api } from '#lib/api.svelte.js';
import { CATEGORIES, type AttentionItem, type Category } from '#lib/attention.js';
import {
	NOTIFY_STORAGE_KEY,
	decodeKey,
	detectSupport,
	newNotices,
	parsePrefs,
	toggleKey,
	utcOffset,
	type NotifyPrefs,
	type Support
} from '#lib/notifications.js';

/** Preferences live in this browser and, with Web Push, on the server with the subscription. */
export const notify = $state({
	...parsePrefs(typeof window === 'undefined' ? null : localStorage.getItem(NOTIFY_STORAGE_KEY)),
	support: 'unsupported' as Support,
	permission: 'default' as NotificationPermission,
	busy: false,
	error: ''
});

if (typeof window !== 'undefined') {
	notify.support = detectSupport({
		secure: window.isSecureContext,
		notification: 'Notification' in window,
		serviceWorker: 'serviceWorker' in navigator,
		push: 'PushManager' in window
	});
	if ('Notification' in window) notify.permission = Notification.permission;
}

function prefs(): NotifyPrefs {
	const { categories, muted, followed, quiet } = notify;
	return { categories, muted, followed, quiet, utc_offset: utcOffset(new Date()) };
}

async function subscription() {
	const registration = await navigator.serviceWorker.ready;
	return { registration, current: await registration.pushManager.getSubscription() };
}

/** Send the subscription with the current preferences and time zone offset. */
async function upload(sub: PushSubscription) {
	const { endpoint, keys } = sub.toJSON();
	await api('/push/subscriptions', { endpoint, keys, prefs: prefs() });
}

async function save() {
	const { enabled, categories, muted, followed, quiet } = notify;
	localStorage.setItem(NOTIFY_STORAGE_KEY, JSON.stringify({ enabled, categories, muted, followed, quiet }));
	if (!enabled || notify.support !== 'push') return;
	const { current } = await subscription();
	if (current) await upload(current);
}

async function guarded(action: () => Promise<void>) {
	notify.busy = true;
	notify.error = '';
	try {
		await action();
	} catch (e) {
		notify.error = e instanceof Error ? e.message : 'Could not change notifications.';
	} finally {
		notify.busy = false;
	}
}

/** Ask for permission. Call only from a click. */
export function enableNotifications() {
	return guarded(async () => {
		notify.permission = await Notification.requestPermission();
		if (notify.permission !== 'granted') return;
		if (notify.support === 'push') {
			const { public_key } = await api<{ public_key: string }>('/push/key');
			const key = decodeKey(public_key);
			let { registration, current } = await subscription();
			// A new server key makes the old subscription useless.
			const old = current?.options.applicationServerKey;
			if (current && old && new Uint8Array(old).join() !== key.join()) {
				await current.unsubscribe();
				current = null;
			}
			current ??= await registration.pushManager.subscribe({ userVisibleOnly: true, applicationServerKey: key });
			await upload(current);
		}
		notify.enabled = true;
		await save();
	});
}

export function disableNotifications() {
	return guarded(async () => {
		if (notify.support === 'push') {
			const { current } = await subscription();
			if (current) {
				await fetch('/api/push/subscriptions', {
					method: 'DELETE',
					headers: { 'content-type': 'application/json' },
					body: JSON.stringify({ endpoint: current.endpoint })
				});
				await current.unsubscribe();
			}
		}
		notify.enabled = false;
		await save();
	});
}

export function setCategory(category: Category, on: boolean) {
	notify.categories = toggleKey(notify.categories, category, on) as Category[];
	return guarded(save);
}

export function setQuiet(quiet: NotifyPrefs['quiet']) {
	notify.quiet = quiet;
	return guarded(save);
}

/** Mute and follow exclude each other. */
export async function setSessionNotify(key: string, choice: 'muted' | 'followed' | null) {
	notify.muted = toggleKey(notify.muted, key, choice === 'muted');
	notify.followed = toggleKey(notify.followed, key, choice === 'followed');
	await guarded(save);
	if (notify.error) throw new Error(notify.error);
}

/** Send the time zone offset again on each start, so that a DST change applies. */
export function syncNotifications() {
	if (!notify.enabled || notify.support !== 'push' || notify.permission !== 'granted') return;
	void guarded(async () => {
		const { current } = await subscription();
		if (current) await upload(current);
	});
}

let notified: Set<string> | undefined;

/** Fallback without Web Push: notify from the open page. */
export function notifyFromPage(items: AttentionItem[], title: (item: AttentionItem) => string) {
	if (!notify.enabled || notify.support !== 'page' || notify.permission !== 'granted') return;
	const next = newNotices(items, notified, notify, new Date());
	notified = next.notified;
	for (const item of next.notify) {
		const watching = !document.hidden && location.pathname + location.search === item.entry.href;
		if (watching) continue;
		const summary = item.pending?.summary;
		const n = new Notification(title(item), {
			body: summary ? `${CATEGORIES[item.category]}: ${summary}` : CATEGORIES[item.category],
			tag: item.entry.key
		});
		n.onclick = () => {
			window.focus();
			void goto(item.entry.href);
		};
	}
}

/// <reference lib="webworker" />
// Keep the app shell in a cache, so that the installed app opens fast and
// opens without a network. API calls always go to the network.
import { version } from '$app/env';
import { assets, immutable } from '$app/manifest';

const sw = self as unknown as ServiceWorkerGlobalScope;
const CACHE = `shell-${version}`;
// `/` is the page that starts the app for each path.
const ASSETS = [...immutable, ...assets].map((a) => `/${a.path.replace(/^\//, '')}`).concat('/');

sw.addEventListener('install', (event) => {
	event.waitUntil(
		caches
			.open(CACHE)
			.then((cache) => cache.addAll(ASSETS))
			.then(() => sw.skipWaiting())
	);
});

sw.addEventListener('activate', (event) => {
	event.waitUntil(
		caches
			.keys()
			.then((keys) => Promise.all(keys.filter((k) => k !== CACHE).map((k) => caches.delete(k))))
			.then(() => sw.clients.claim())
	);
});

sw.addEventListener('fetch', (event) => {
	const url = new URL(event.request.url);
	if (event.request.method !== 'GET' || url.origin !== sw.location.origin) return;
	if (url.pathname.startsWith('/api/')) return;

	event.respondWith(
		(async () => {
			const cache = await caches.open(CACHE);
			if (ASSETS.includes(url.pathname)) {
				const hit = await cache.match(url.pathname);
				if (hit) return hit;
			}
			try {
				return await fetch(event.request);
			} catch (error) {
				// Without a network, each page opens from the cached shell.
				const shell = event.request.mode === 'navigate' ? await cache.match('/') : undefined;
				if (shell) return shell;
				throw error;
			}
		})()
	);
});

<script lang="ts">
	import './layout.css';
	import { goto } from '$app/navigation';
	import { untrack } from 'svelte';
	import { api, auth } from '#lib/api.svelte.js';
	import { loadConfig } from '#lib/config.svelte.js';
	import { directory, watchDirectory } from '#lib/directory.svelte.js';
	import { notifyFromPage, syncNotifications } from '#lib/notifications.svelte.js';
	import { sessionTitle } from '#lib/session-actions.svelte.js';
	import SessionSwitcher from '#lib/components/session-switcher.svelte';
	import { Button } from '#lib/components/ui/button/index.js';
	import { Input } from '#lib/components/ui/input/index.js';
	import type { LayoutProps } from './$types';

	let { children }: LayoutProps = $props();

	let token = $state('');
	let error = $state('');

	$effect(() => {
		if (!auth.required) return watchDirectory();
	});

	const badgeCount = $derived(auth.required ? 0 : directory.entries && directory.attention.length);
	$effect(() => {
		if (badgeCount === undefined) return;
		// The in-app bell works even if the OS doesn't support or permit badging.
		const update = badgeCount
			? navigator.setAppBadge?.(badgeCount)
			: navigator.clearAppBadge?.();
		void update?.catch(() => {});
	});

	$effect(() => {
		if (!auth.required && directory.entries) {
			notifyFromPage(directory.attention, (item) => sessionTitle(item.entry.key, item.entry.title));
		}
	});

	$effect(() => {
		if (auth.required) return;
		untrack(syncNotifications);
		// A notification click asks an open window to show its chat.
		const open = (event: MessageEvent) => {
			if (event.data?.type === 'open' && typeof event.data.url === 'string') void goto(event.data.url);
		};
		navigator.serviceWorker?.addEventListener('message', open);
		return () => navigator.serviceWorker?.removeEventListener('message', open);
	});

	function shortcut(event: KeyboardEvent) {
		if (auth.required || event.isComposing || event.altKey || event.shiftKey) return;
		if ((event.metaKey || event.ctrlKey) && event.key.toLowerCase() === 'k') {
			event.preventDefault();
			if (!event.repeat) directory.switcher = !directory.switcher;
		}
	}

	$effect(() => {
		if (!auth.required) {
			void loadConfig();
		}
	});

	async function signIn(e: SubmitEvent) {
		e.preventDefault();
		try {
			await api('/login', { token });
			// Load the page again, so that each call uses the new cookie.
			location.reload();
		} catch {
			error = 'The token is not correct.';
		}
	}
</script>

<svelte:window onkeydowncapture={shortcut} />

{#if auth.required}
	<main class="mx-auto flex h-dvh max-w-sm flex-col justify-center gap-4 p-6">
		<h1 class="text-xl font-semibold">Agent Switchboard</h1>
		<p class="text-sm text-muted-foreground">
			Enter the access token. The server prints the token when it starts.
		</p>
		<form onsubmit={signIn} class="flex flex-col gap-3">
			<Input
				bind:value={token}
				type="password"
				placeholder="Access token"
				autocomplete="current-password"
				aria-label="Access token"
				class="text-base"
			/>
			{#if error}<p class="text-sm text-destructive">{error}</p>{/if}
			<Button type="submit" disabled={!token.trim()}>Sign in</Button>
		</form>
	</main>
{:else}
	{@render children()}
	<SessionSwitcher />
{/if}

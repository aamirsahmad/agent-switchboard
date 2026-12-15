<script lang="ts">
	import './layout.css';
	import { api, auth } from '#lib/api.svelte.js';
	import { loadConfig } from '#lib/config.svelte.js';
	import { Button } from '#lib/components/ui/button/index.js';
	import { Input } from '#lib/components/ui/input/index.js';
	import type { LayoutProps } from './$types';

	let { children }: LayoutProps = $props();

	let token = $state('');
	let error = $state('');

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
{/if}

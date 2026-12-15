<script lang="ts">
	import { goto } from '$app/navigation';
	import { onMount } from 'svelte';
	import { api } from '#lib/api.svelte.js';
	import { CATEGORIES, type Category } from '#lib/attention.js';
	import { SUPPORT_TEXT, notifyStatus } from '#lib/notifications.js';
	import {
		disableNotifications,
		enableNotifications,
		notify,
		setCategory,
		setQuiet
	} from '#lib/notifications.svelte.js';
	import AttentionBell from '#lib/components/attention-bell.svelte';
	import { Button } from '#lib/components/ui/button/index.js';
	import { config, configState, updateConfig } from '#lib/config.svelte.js';
	import {
		EDITORS,
		TERMINALS,
		type EditorId,
		type TerminalAppsResponse,
		type TerminalPreference
	} from '#lib/open-in.js';
	import { THEMES, type ThemeId } from '#lib/themes.js';
	import ArrowLeftIcon from '@lucide/svelte/icons/arrow-left';
	import CheckIcon from '@lucide/svelte/icons/check';

	type ThemeFilter = 'all' | 'dark' | 'light';
	let filter = $state<ThemeFilter>('all');
	let terminalApps = $state<TerminalAppsResponse | null>(null);

	onMount(() => {
		void api<TerminalAppsResponse>('/terminal/apps')
			.then((res) => {
				terminalApps = res;
			})
			.catch(() => {
				// Leave detection status empty if offline or unauthenticated.
			});
	});

	const autoTerminalName = $derived(
		terminalApps?.apps.find((app) => app.installed)?.name ?? null
	);

	const filteredThemes = $derived(
		THEMES.filter((theme) => {
			if (filter === 'all') return true;
			return theme.mode === filter;
		})
	);

	const notifyOn = $derived(notify.enabled && notify.permission === 'granted');
	const canNotify = $derived(
		(notify.support === 'push' || notify.support === 'page') && notify.permission !== 'denied'
	);
	const DEFAULT_QUIET = { start: '22:00', end: '07:00' };

	function goBack() {
		if (history.length > 1) {
			history.back();
		} else {
			void goto('/');
		}
	}

	function selectTheme(id: ThemeId) {
		void updateConfig({ theme: id });
	}

	function selectTerminal(value: TerminalPreference) {
		void updateConfig({ terminal: value });
	}

	function toggleEditor(id: EditorId) {
		const enabled = new Set(config.editors);
		if (enabled.has(id)) enabled.delete(id);
		else enabled.add(id);
		const next = EDITORS.map((editor) => editor.id).filter((item) => enabled.has(item));
		void updateConfig({ editors: next });
	}
</script>

<svelte:head><title>Settings · Agent Switchboard</title></svelte:head>

<main
	class="flex h-dvh flex-col overflow-y-auto pb-[calc(env(safe-area-inset-bottom)+1.5rem)]"
>
	<header
		class="sticky top-0 z-10 flex items-center gap-2 border-b bg-background/95 px-2 pt-[calc(env(safe-area-inset-top)+0.5rem)] pb-2 backdrop-blur"
	>
		<Button variant="ghost" size="icon-sm" aria-label="Back" onclick={goBack}>
			<ArrowLeftIcon />
		</Button>
		<h1 class="mr-auto text-sm font-semibold">Settings</h1>
		<AttentionBell />
	</header>

	<div class="mx-auto flex w-full max-w-2xl flex-col gap-6 px-4 py-5">
		{#if configState.error}
			<p
				class="rounded-lg border border-destructive/30 px-3 py-2 text-xs text-destructive"
				role="alert"
			>
				{configState.error}
			</p>
		{/if}

		<section class="flex flex-col gap-3">
			<div class="flex flex-col gap-0.5">
				<h2 class="text-sm font-semibold">Chat display</h2>
				<p class="text-xs text-muted-foreground">
					Saved on the server and shared across your devices.
				</p>
			</div>

			<div class="divide-y rounded-xl border bg-card">
				<button
					type="button"
					role="switch"
					aria-checked={config.show_thoughts}
					class="flex w-full cursor-pointer items-center justify-between gap-4 px-4 py-3 text-left transition-colors hover:bg-muted/60"
					onclick={() => updateConfig({ show_thoughts: !config.show_thoughts })}
				>
					<span class="flex flex-col gap-0.5">
						<span class="text-sm font-medium text-foreground">Show thoughts</span>
						<span class="text-xs text-muted-foreground">
							Display reasoning and thinking blocks in the transcript.
						</span>
					</span>
					<span
						aria-hidden="true"
						class={[
							'relative inline-flex h-5 w-9 shrink-0 items-center rounded-full border border-transparent transition-colors',
							config.show_thoughts ? 'bg-primary' : 'bg-border'
						]}
					>
						<span
							class={[
								'pointer-events-none block size-4 rounded-full shadow-xs transition-transform',
								config.show_thoughts
									? 'translate-x-4 bg-primary-foreground'
									: 'translate-x-0.5 bg-background'
							]}
						></span>
					</span>
				</button>

				<button
					type="button"
					role="switch"
					aria-checked={config.show_tools}
					class="flex w-full cursor-pointer items-center justify-between gap-4 px-4 py-3 text-left transition-colors hover:bg-muted/60"
					onclick={() => updateConfig({ show_tools: !config.show_tools })}
				>
					<span class="flex flex-col gap-0.5">
						<span class="text-sm font-medium text-foreground">Show tool calls</span>
						<span class="text-xs text-muted-foreground">
							Display commands, searches, file edits, and tool outputs.
						</span>
					</span>
					<span
						aria-hidden="true"
						class={[
							'relative inline-flex h-5 w-9 shrink-0 items-center rounded-full border border-transparent transition-colors',
							config.show_tools ? 'bg-primary' : 'bg-border'
						]}
					>
						<span
							class={[
								'pointer-events-none block size-4 rounded-full shadow-xs transition-transform',
								config.show_tools
									? 'translate-x-4 bg-primary-foreground'
									: 'translate-x-0.5 bg-background'
							]}
						></span>
					</span>
				</button>

				<button
					type="button"
					role="switch"
					aria-checked={config.group_tools}
					disabled={!config.show_tools}
					class={[
						'flex w-full items-center justify-between gap-4 px-4 py-3 text-left transition-colors',
						config.show_tools ? 'cursor-pointer hover:bg-muted/60' : 'cursor-not-allowed opacity-50'
					]}
					onclick={() => updateConfig({ group_tools: !config.group_tools })}
				>
					<span class="flex flex-col gap-0.5">
						<span class="text-sm font-medium text-foreground">Group consecutive tool calls</span>
						<span class="text-xs text-muted-foreground">
							Collapse adjacent tool calls into one expandable summary line.
						</span>
					</span>
					<span
						aria-hidden="true"
						class={[
							'relative inline-flex h-5 w-9 shrink-0 items-center rounded-full border border-transparent transition-colors',
							config.group_tools ? 'bg-primary' : 'bg-border'
						]}
					>
						<span
							class={[
								'pointer-events-none block size-4 rounded-full shadow-xs transition-transform',
								config.group_tools
									? 'translate-x-4 bg-primary-foreground'
									: 'translate-x-0.5 bg-background'
							]}
						></span>
					</span>
				</button>
			</div>
		</section>

		<section class="flex flex-col gap-3">
			<div class="flex flex-col gap-0.5">
				<h2 class="text-sm font-semibold">Notifications</h2>
				<p class="text-xs text-muted-foreground">
					{SUPPORT_TEXT[notify.support]} Settings apply to this device.
				</p>
			</div>

			{#if notify.error}
				<p
					class="rounded-lg border border-destructive/30 px-3 py-2 text-xs text-destructive"
					role="alert"
				>
					{notify.error}
				</p>
			{/if}

			<div class="divide-y rounded-xl border bg-card">
				<div class="flex items-center justify-between gap-4 px-4 py-3">
					<span class="flex flex-col gap-0.5">
						<span class="text-sm font-medium text-foreground">Status</span>
						<span class="text-xs text-muted-foreground" role="status">
							{notifyStatus(notify.support, notify.permission, notify.enabled)}
							{#if notify.permission === 'denied'}· Allow notifications in the browser's site settings.{/if}
						</span>
					</span>
					{#if canNotify}
						<Button
							size="sm"
							variant={notifyOn ? 'outline' : 'default'}
							disabled={notify.busy}
							onclick={() => (notifyOn ? disableNotifications() : enableNotifications())}
						>
							{notifyOn ? 'Turn off' : 'Enable notifications'}
						</Button>
					{/if}
				</div>

				{#each Object.entries(CATEGORIES) as [id, label] (id)}
					{@const on = notify.categories.includes(id as Category)}
					<button
						type="button"
						role="switch"
						aria-checked={on}
						disabled={!notifyOn || notify.busy}
						class="flex w-full cursor-pointer items-center justify-between gap-4 px-4 py-3 text-left transition-colors hover:bg-muted/60 disabled:cursor-not-allowed disabled:opacity-50"
						onclick={() => setCategory(id as Category, !on)}
					>
						<span class="text-sm font-medium text-foreground">
							{id === 'review' ? 'Done' : label}
						</span>
						<span
							aria-hidden="true"
							class={[
								'relative inline-flex h-5 w-9 shrink-0 items-center rounded-full border border-transparent transition-colors',
								on ? 'bg-primary' : 'bg-border'
							]}
						>
							<span
								class={[
									'pointer-events-none block size-4 rounded-full shadow-xs transition-transform',
									on ? 'translate-x-4 bg-primary-foreground' : 'translate-x-0.5 bg-background'
								]}
							></span>
						</span>
					</button>
				{/each}

				<div class="flex flex-col gap-2 px-4 py-3">
					<label class="flex items-center justify-between gap-4">
						<span class="flex flex-col gap-0.5">
							<span class="text-sm font-medium text-foreground">Quiet hours</span>
							<span class="text-xs text-muted-foreground">No notifications in this local time range.</span>
						</span>
						<input
							type="checkbox"
							class="size-4 accent-primary"
							checked={!!notify.quiet}
							disabled={!notifyOn || notify.busy}
							onchange={(e) => setQuiet(e.currentTarget.checked ? DEFAULT_QUIET : null)}
						/>
					</label>
					{#if notify.quiet}
						{@const quiet = notify.quiet}
						<div class="flex items-center gap-2 text-sm">
							<input
								type="time"
								aria-label="Quiet hours start"
								class="rounded-md border bg-background px-2 py-1"
								value={quiet.start}
								disabled={!notifyOn || notify.busy}
								onchange={(e) => e.currentTarget.value && setQuiet({ ...quiet, start: e.currentTarget.value })}
							/>
							<span class="text-muted-foreground">to</span>
							<input
								type="time"
								aria-label="Quiet hours end"
								class="rounded-md border bg-background px-2 py-1"
								value={quiet.end}
								disabled={!notifyOn || notify.busy}
								onchange={(e) => e.currentTarget.value && setQuiet({ ...quiet, end: e.currentTarget.value })}
							/>
						</div>
					{/if}
				</div>
				<p class="px-4 py-3 text-xs text-muted-foreground">
					Use the command palette to mute a session or to get each notification for it.
				</p>
			</div>
		</section>

		<section class="flex flex-col gap-3">
			<div class="flex flex-col gap-0.5">
				<h2 class="text-sm font-semibold">Open in terminal &amp; editor</h2>
				<p class="text-xs text-muted-foreground">
					Configure desktop apps used by the command palette. Saved on the server.
				</p>
			</div>

			<div class="divide-y rounded-xl border bg-card">
				<div class="flex flex-col gap-2.5 px-4 py-3">
					<div class="flex flex-col gap-0.5">
						<span class="text-sm font-medium text-foreground">Terminal app</span>
						<span class="text-xs text-muted-foreground">
							{#if terminalApps && !terminalApps.supported}
								Native terminal launch is only supported when the server runs on macOS.
							{:else}
								Used on localhost. Terminal and iTerm run the resume command directly; Ghostty and
								WezTerm open the directory and copy the command.
							{/if}
						</span>
					</div>
					<div class="grid grid-cols-2 gap-1.5 sm:grid-cols-5" role="radiogroup" aria-label="Terminal app">
						<button
							type="button"
							role="radio"
							aria-checked={config.terminal === 'auto'}
							onclick={() => selectTerminal('auto')}
							class={[
								'flex cursor-pointer flex-col items-start gap-0.5 rounded-lg border px-2.5 py-2 text-left transition-colors',
								config.terminal === 'auto'
									? 'border-primary bg-primary/10 text-foreground'
									: 'border-border hover:bg-muted/60'
							]}
						>
							<span class="text-xs font-medium">Auto</span>
							<span class="truncate text-[11px] text-muted-foreground">
								{autoTerminalName ? autoTerminalName : 'First installed'}
							</span>
						</button>
						{#each TERMINALS as term (term.id)}
							{@const status = terminalApps?.apps.find((a) => a.id === term.id)}
							{@const active = config.terminal === term.id}
							<button
								type="button"
								role="radio"
								aria-checked={active}
								onclick={() => selectTerminal(term.id)}
								class={[
									'flex cursor-pointer flex-col items-start gap-0.5 rounded-lg border px-2.5 py-2 text-left transition-colors',
									active
										? 'border-primary bg-primary/10 text-foreground'
										: 'border-border hover:bg-muted/60'
								]}
							>
								<span class="text-xs font-medium">{term.name}</span>
								<span class="truncate text-[11px] text-muted-foreground">
									{#if terminalApps && !terminalApps.supported}
										macOS only
									{:else if status}
										{status.installed ? 'Installed' : 'Not found'}
									{:else}
										{term.supportsResume ? 'Direct resume' : 'Dir + copy'}
									{/if}
								</span>
							</button>
						{/each}
					</div>
				</div>

				{#each EDITORS as editor (editor.id)}
					{@const enabled = config.editors.includes(editor.id)}
					<button
						type="button"
						role="switch"
						aria-checked={enabled}
						class="flex w-full cursor-pointer items-center justify-between gap-4 px-4 py-3 text-left transition-colors hover:bg-muted/60"
						onclick={() => toggleEditor(editor.id)}
					>
						<span class="flex flex-col gap-0.5">
							<span class="text-sm font-medium text-foreground">Open in {editor.name}</span>
							<span class="font-mono text-xs text-muted-foreground">{editor.scheme}://file/&lt;path&gt;</span>
						</span>
						<span
							aria-hidden="true"
							class={[
								'relative inline-flex h-5 w-9 shrink-0 items-center rounded-full border border-transparent transition-colors',
								enabled ? 'bg-primary' : 'bg-border'
							]}
						>
							<span
								class={[
									'pointer-events-none block size-4 rounded-full shadow-xs transition-transform',
									enabled
										? 'translate-x-4 bg-primary-foreground'
										: 'translate-x-0.5 bg-background'
								]}
							></span>
						</span>
					</button>
				{/each}

				<button
					type="button"
					role="switch"
					aria-checked={config.remote_editor_links}
					class="flex w-full cursor-pointer items-center justify-between gap-4 px-4 py-3 text-left transition-colors hover:bg-muted/60"
					onclick={() => updateConfig({ remote_editor_links: !config.remote_editor_links })}
				>
					<span class="flex flex-col gap-0.5">
						<span class="text-sm font-medium text-foreground">Show editor links on remote browsers</span>
						<span class="text-xs text-muted-foreground">
							Enable editor deep links when opening Switchboard from a non-localhost desktop
							address. Mobile browsers always show copy actions only.
						</span>
					</span>
					<span
						aria-hidden="true"
						class={[
							'relative inline-flex h-5 w-9 shrink-0 items-center rounded-full border border-transparent transition-colors',
							config.remote_editor_links ? 'bg-primary' : 'bg-border'
						]}
					>
						<span
							class={[
								'pointer-events-none block size-4 rounded-full shadow-xs transition-transform',
								config.remote_editor_links
									? 'translate-x-4 bg-primary-foreground'
									: 'translate-x-0.5 bg-background'
							]}
						></span>
					</span>
				</button>
			</div>
		</section>

		<section class="flex flex-col gap-3">
			<div class="flex flex-wrap items-center justify-between gap-2">
				<div class="flex flex-col gap-0.5">
					<h2 class="text-sm font-semibold">Theme</h2>
					<p class="text-xs text-muted-foreground">
						Built-in palettes from mnemoloom.
					</p>
				</div>
				<div class="flex items-center gap-1" role="group" aria-label="Filter themes">
					{#each ['all', 'dark', 'light'] as const as mode (mode)}
						<Button
							variant={filter === mode ? 'secondary' : 'ghost'}
							size="xs"
							aria-pressed={filter === mode}
							onclick={() => (filter = mode)}
						>
							{mode === 'all' ? 'All' : mode === 'dark' ? 'Dark' : 'Light'}
						</Button>
					{/each}
				</div>
			</div>

			<div class="grid grid-cols-2 gap-2.5 sm:grid-cols-3">
				{#each filteredThemes as theme (theme.id)}
					{@const active = config.theme === theme.id}
					<button
						type="button"
						aria-pressed={active}
						onclick={() => selectTheme(theme.id)}
						class={[
							'group flex cursor-pointer flex-col gap-2 rounded-xl border p-2.5 text-left transition-all outline-none focus-visible:ring-2 focus-visible:ring-ring',
							active ? 'border-primary ring-2 ring-primary/40' : 'border-border hover:border-ring/60'
						]}
						style={theme.palette
							? `background-color: ${theme.palette.bg}; color: ${theme.palette.fg};`
							: undefined}
					>
						<div class="flex w-full items-center justify-between gap-1.5">
							<span class="truncate text-xs font-medium">{theme.name}</span>
							{#if active}
								<CheckIcon
									class="size-3.5 shrink-0"
									style={theme.palette ? `color: ${theme.palette.accent}` : undefined}
								/>
							{/if}
						</div>

						{#if theme.palette}
							<div
								class="flex w-full flex-col gap-1.5 rounded-lg border px-2 py-1.5"
								style={`background-color: ${theme.palette.bgSel}; border-color: ${theme.palette.border};`}
							>
								<div class="flex items-center gap-1.5">
									<span
										class="h-1.5 w-8 rounded-full"
										style={`background-color: ${theme.palette.fg}; opacity: 0.85;`}
									></span>
									<span
										class="h-1.5 w-5 rounded-full"
										style={`background-color: ${theme.palette.dim};`}
									></span>
								</div>
								<div class="flex items-center gap-1.5">
									<span
										class="size-2.5 rounded-full"
										style={`background-color: ${theme.palette.accent};`}
									></span>
									<span
										class="size-2.5 rounded-full"
										style={`background-color: ${theme.palette.claude};`}
									></span>
									<span
										class="size-2.5 rounded-full"
										style={`background-color: ${theme.palette.codex};`}
									></span>
									<span
										class="size-2.5 rounded-full"
										style={`background-color: ${theme.palette.agy};`}
									></span>
									<span
										class="size-2.5 rounded-full"
										style={`background-color: ${theme.palette.warn};`}
									></span>
								</div>
							</div>
						{:else}
							<div
								class="flex w-full items-center justify-between overflow-hidden rounded-lg border border-border"
							>
								<span class="flex flex-1 items-center justify-center bg-[#ffffff] py-2 text-[10px] text-[#1f2328]">
									Light
								</span>
								<span class="flex flex-1 items-center justify-center bg-[#0d1117] py-2 text-[10px] text-[#e6edf3]">
									Dark
								</span>
							</div>
						{/if}
					</button>
				{/each}
			</div>
		</section>
	</div>
</main>

<script lang="ts">
	import { goto } from '$app/navigation';
	import AttentionBell from '#lib/components/attention-bell.svelte';
	import { Button } from '#lib/components/ui/button/index.js';
	import { config, configState, updateConfig } from '#lib/config.svelte.js';
	import { THEMES, type ThemeId } from '#lib/themes.js';
	import ArrowLeftIcon from '@lucide/svelte/icons/arrow-left';
	import CheckIcon from '@lucide/svelte/icons/check';

	type ThemeFilter = 'all' | 'dark' | 'light';
	let filter = $state<ThemeFilter>('all');

	const filteredThemes = $derived(
		THEMES.filter((theme) => {
			if (filter === 'all') return true;
			return theme.mode === filter;
		})
	);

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

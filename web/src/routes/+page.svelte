<script lang="ts">
	import { config, configState } from '#lib/config.svelte.js';
	import { DropdownMenu } from 'bits-ui';
	import { SNOOZE_OPTIONS, type SnoozeOption } from '#lib/attention.js';
	import { directory, markSeen, setSnooze } from '#lib/directory.svelte.js';
	import AttentionBell from '#lib/components/attention-bell.svelte';
	import AttentionList from '#lib/components/attention-list.svelte';
	import { Badge } from '#lib/components/ui/badge/index.js';
	import { Button } from '#lib/components/ui/button/index.js';
	import * as Card from '#lib/components/ui/card/index.js';
	import SessionLabel from '#lib/components/session-label.svelte';
	import SessionList from './session-list.svelte';
	import PinButton from './pin-button.svelte';
	import BellIcon from '@lucide/svelte/icons/bell';
	import BellOffIcon from '@lucide/svelte/icons/bell-off';
	import CheckIcon from '@lucide/svelte/icons/check';
	import PinIcon from '@lucide/svelte/icons/pin';
	import PlusIcon from '@lucide/svelte/icons/plus';
	import SearchIcon from '@lucide/svelte/icons/search';
	import SettingsIcon from '@lucide/svelte/icons/settings';
	import { isArchived, sessionTitle } from '#lib/session-actions.svelte.js';

	const switchShortcut = /Mac|iPhone|iPad/.test(navigator.platform) ? '⌘ K' : 'Ctrl K';
	const entries = $derived(directory.entries ?? []);
	const pinned = $derived(entries.filter((entry) => !isArchived(entry.key) && config.pinned_sessions.includes(entry.key)));
	const live = $derived(entries.filter((entry) => entry.status === 'running').length);
</script>

<svelte:head><title>Sessions · Agent Switchboard</title></svelte:head>

<main class="h-dvh overflow-y-auto bg-background pb-[calc(env(safe-area-inset-bottom)+2rem)]">
	<header class="sticky top-0 z-10 border-b bg-background pt-[env(safe-area-inset-top)]">
		<div class="mx-auto flex max-w-5xl items-center gap-2 px-3 py-3 sm:px-6">
			<img src="/icon.svg" alt="" class="size-8 rounded-lg" />
			<div class="mr-auto text-sm font-semibold tracking-tight max-[360px]:sr-only sm:text-base">
				<span class="mr-2 hidden sm:inline">Agent</span>Switchboard
			</div>
			<Button
				variant="outline"
				aria-label="Switch session"
				aria-keyshortcuts="Meta+K Control+K"
				onclick={() => (directory.switcher = true)}
				class="size-9 px-2 text-muted-foreground max-[360px]:ml-auto sm:h-8 sm:w-auto"
			>
				<SearchIcon />
				<span class="hidden sm:inline">Switch session</span>
				<kbd class="ml-3 hidden rounded border px-1.5 text-xs sm:inline">{switchShortcut}</kbd>
			</Button>
			<AttentionBell />
			<Button href="/settings" variant="ghost" size="icon" aria-label="Settings" title="Settings">
				<SettingsIcon />
			</Button>
			<Button href="/new" aria-label="New session" class="h-9 sm:h-8">
				<PlusIcon /> New<span class="hidden sm:inline">session</span>
			</Button>
		</div>
	</header>

	<div class="mx-auto flex max-w-5xl flex-col gap-4 px-3 pt-4 sm:gap-6 sm:px-6 sm:pt-6">
		<div class="flex flex-wrap items-center justify-between gap-2">
			<h1 class="flex items-baseline gap-3 text-xl font-semibold tracking-tight sm:text-2xl">
				Sessions
				{#if directory.entries}
					<span class="text-sm font-normal text-muted-foreground tabular-nums">{entries.length}</span>
				{/if}
			</h1>
			{#if directory.entries}
				<span class="flex items-center gap-2 text-sm tabular-nums">
					<span class={['size-2 rounded-full', live ? 'bg-emerald-500' : 'bg-muted-foreground']}></span>
					{live} live
				</span>
			{/if}
		</div>

		{#if directory.error || configState.error}
			<p role="alert" class="text-sm text-destructive">{directory.error || configState.error}</p>
		{/if}
		{#if !directory.entries}
			{#if !directory.error}
				<p class="text-sm text-muted-foreground" role="status">Loading sessions...</p>
			{/if}
		{:else}
			<div class="grid gap-3 md:grid-cols-2 md:gap-4">
				{#each [
					{ title: 'Pinned', count: pinned.length, empty: 'Pin a session to keep it here.', icon: PinIcon, inbox: false },
					{ title: 'Needs attention', count: directory.attention.length, empty: 'No questions, approvals, results, or failures.', icon: BellIcon, inbox: true }
				] as group (group.title)}
					<Card.Root
						id={group.inbox ? 'attention' : undefined}
						tabindex={group.inbox ? -1 : undefined}
						size="sm"
						class="min-w-0 scroll-mt-[calc(env(safe-area-inset-top)+5rem)] gap-0 rounded-lg py-0 ring-border target:ring-primary"
					>
						<Card.Header class="items-center border-b bg-muted/50 pt-3">
							<Card.Title>
								<h2 class="flex items-center gap-2 font-semibold">
									<group.icon class="size-4" />
									{group.title}
								</h2>
							</Card.Title>
							<Card.Action class="self-center text-sm text-muted-foreground tabular-nums">
								{#if group.inbox && group.count}
									<Badge class="bg-destructive text-destructive-foreground">{group.count}</Badge>
								{:else if !group.inbox}
									{group.count}
								{/if}
							</Card.Action>
						</Card.Header>
						<Card.Content class="max-h-60 overflow-y-auto px-0 sm:max-h-52">
							{#if group.inbox}
								<AttentionList items={directory.attention} empty={group.empty}>
									{#snippet actions({ entry, key })}
										{@const title = sessionTitle(entry.key, entry.title)}
										<DropdownMenu.Root>
											<DropdownMenu.Trigger>
												{#snippet child({ props })}
													<Button
														{...props}
														size="icon"
														variant="ghost"
														class="size-10 text-muted-foreground sm:size-8"
														aria-label={`Snooze ${title}`}
														title="Snooze"
													>
														<BellOffIcon />
													</Button>
												{/snippet}
											</DropdownMenu.Trigger>
											<DropdownMenu.Portal>
												<DropdownMenu.Content
													align="end"
													class="z-50 min-w-36 rounded-lg bg-popover p-1 text-popover-foreground shadow-md ring-1 ring-foreground/10"
												>
													{#each Object.entries(SNOOZE_OPTIONS) as [option, label] (option)}
														<DropdownMenu.Item
															class="flex cursor-default items-center rounded-md px-2 py-1.5 text-sm outline-hidden select-none data-highlighted:bg-accent data-highlighted:text-accent-foreground"
															onSelect={() => setSnooze(entry.key, option as SnoozeOption)}
														>
															{label}
														</DropdownMenu.Item>
													{/each}
												</DropdownMenu.Content>
											</DropdownMenu.Portal>
										</DropdownMenu.Root>
										<Button
											size="icon"
											variant="ghost"
											class="size-10 text-muted-foreground sm:size-8"
											aria-label={`Mark ${title} as reviewed`}
											title="Mark as reviewed"
											onclick={() => markSeen(key)}
										>
											<CheckIcon />
										</Button>
									{/snippet}
								</AttentionList>
							{:else}
								<ul class="divide-y">
									{#each pinned as entry (entry.key)}
										<li class="flex items-center gap-1 pr-1 hover:bg-foreground/5">
											<a class="flex min-w-0 flex-1 items-center gap-2 py-2 pl-3 focus-visible:outline-2 focus-visible:-outline-offset-2" href={entry.href}>
												<SessionLabel {entry} />
											</a>
											<PinButton {entry} />
										</li>
									{:else}
										<li class="px-3 py-4 text-sm text-muted-foreground">{group.empty}</li>
									{/each}
								</ul>
							{/if}
						</Card.Content>
					</Card.Root>
				{/each}
			</div>
			<SessionList {entries} />
		{/if}
	</div>
</main>

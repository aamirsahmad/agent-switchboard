<script lang="ts">
	import { goto } from '$app/navigation';
	import { page } from '$app/state';
	import { Command, Dialog } from 'bits-ui';
	import { tick } from 'svelte';
	import ArchiveIcon from '@lucide/svelte/icons/archive';
	import RestoreIcon from '@lucide/svelte/icons/archive-arrow-up';
	import ArrowLeftIcon from '@lucide/svelte/icons/arrow-left';
	import BellIcon from '@lucide/svelte/icons/bell';
	import BellDotIcon from '@lucide/svelte/icons/bell-dot';
	import BellOffIcon from '@lucide/svelte/icons/bell-off';
	import BellRingIcon from '@lucide/svelte/icons/bell-ring';
	import CopyIcon from '@lucide/svelte/icons/clipboard-copy';
	import CompareIcon from '@lucide/svelte/icons/columns-2';
	import HandoffIcon from '@lucide/svelte/icons/file-output';
	import CodeIcon from '@lucide/svelte/icons/code';
	import FolderIcon from '@lucide/svelte/icons/folder';
	import HouseIcon from '@lucide/svelte/icons/house';
	import PencilIcon from '@lucide/svelte/icons/pencil';
	import PinIcon from '@lucide/svelte/icons/pin';
	import PinOffIcon from '@lucide/svelte/icons/pin-off';
	import PlusIcon from '@lucide/svelte/icons/plus';
	import SearchIcon from '@lucide/svelte/icons/search';
	import SettingsIcon from '@lucide/svelte/icons/settings';
	import SquareTerminalIcon from '@lucide/svelte/icons/square-terminal';
	import TagIcon from '@lucide/svelte/icons/tag';
	import TerminalIcon from '@lucide/svelte/icons/terminal';
	import XIcon from '@lucide/svelte/icons/x';
	import { api, shortPath, type Run } from '#lib/api.svelte.js';
	import { config, configState, updateConfig } from '#lib/config.svelte.js';
	import { CATEGORIES, SNOOZE_OPTIONS, type SnoozeOption } from '#lib/attention.js';
	import { canMarkUnread, directory, markUnread, setSnooze } from '#lib/directory.svelte.js';
	import { notify, setSessionNotify } from '#lib/notifications.svelte.js';
	import {
		TERMINALS,
		copyPath,
		detectClientEnvironment,
		editorDeepLink,
		isValidCwd,
		openExternalUrl,
		resolveOpenCapabilities,
		type OpenTerminalResult,
		type TerminalAppsResponse
	} from '#lib/open-in.js';
	import {
		MAX_TAG_LENGTH,
		MAX_TITLE_LENGTH,
		compareHref,
		copyResumeCommand,
		currentChat,
		hasLiveRun,
		isSessionKey,
		matchesSessionQuery,
		newSessionHref,
		normalizeTitle,
		parseSearchQuery
	} from '#lib/session-actions.js';
	import {
		allSessionTags,
		archiveState,
		customTitle,
		isArchived,
		metadataState,
		sessionTags,
		sessionTitle,
		setArchived,
		setCustomTitle,
		setSessionTag
	} from '#lib/session-actions.svelte.js';
	import type { Entry } from '#lib/sessions.js';
	import { Button } from '#lib/components/ui/button/index.js';
	import { Input } from '#lib/components/ui/input/index.js';
	import SessionLabel from './session-label.svelte';

	const modes = ['Sessions', 'Actions', 'Archived'] as const;
	type Action = {
		id: string;
		label: string;
		keywords?: string;
		icon: typeof PinIcon;
		detail?: string;
		disabled?: string;
		run: () => Promise<string | void>;
	};

	let query = $state('');
	let archivedOnly = $state(false);
	let subview = $state<'rename' | 'tags' | null>(null);
	let renameDraft = $state('');
	let tagDraft = $state('');
	let input = $state<HTMLInputElement | null>(null);
	let renameInput = $state<HTMLInputElement | null>(null);
	let tagInput = $state<HTMLInputElement | null>(null);
	let command = $state<ReturnType<typeof Command.Root>>();
	let previous: HTMLElement | null;
	let busy = $state(false);
	let error = $state('');
	let message = $state('');
	let terminalApps = $state<TerminalAppsResponse | null>(null);
	let terminalAppsRequested = false;

	const clientEnv = detectClientEnvironment();
	const openCaps = $derived(
		resolveOpenCapabilities(clientEnv, {
			editors: config.editors,
			remoteEditorLinks: config.remote_editor_links,
			serverTerminalSupported: terminalApps?.supported
		})
	);
	const resolvedTerminal = $derived.by(() => {
		if (config.terminal !== 'auto') {
			const fromServer = terminalApps?.apps.find((app) => app.id === config.terminal);
			if (fromServer) return fromServer;
			const spec = TERMINALS.find((t) => t.id === config.terminal);
			return spec
				? { id: spec.id, name: spec.name, installed: true, supports_resume: spec.supportsResume }
				: null;
		}
		return terminalApps?.apps.find((app) => app.installed) ?? null;
	});

	$effect(() => {
		if (!directory.switcher || !openCaps.local || openCaps.mobile || terminalAppsRequested) return;
		terminalAppsRequested = true;
		void api<TerminalAppsResponse>('/terminal/apps')
			.then((res) => {
				terminalApps = res;
			})
			.catch(() => {
				// Retry on next open if auth or network was not ready yet.
				terminalAppsRequested = false;
			});
	});

	/** The session to compare. While set, picking a session opens the compare view. */
	let compareFrom = $state<Entry | null>(null);

	const mode = $derived(
		query.trimStart().startsWith('>') ? 'Actions' : archivedOnly ? 'Archived' : 'Sessions'
	);
	const terms = $derived(query.trim().replace(/^>/, '').trim().toLowerCase().split(/\s+/));
	const parsedQuery = $derived(parseSearchQuery(query));
	const current = $derived(currentChat(page.shallow?.url ?? page.url, directory.entries ?? []));
	const currentTitle = $derived(current ? sessionTitle(current.key, current.title) : '');
	const currentCustomTitle = $derived(current ? customTitle(current.key) : undefined);
	const currentTags = $derived(current ? sessionTags(current.key) : []);
	const suggestedTags = $derived(allSessionTags().filter((tag) => !currentTags.includes(tag)));
	const next = $derived(directory.attention.find((item) => item.entry.key !== current?.key));
	const problem = $derived(
		error || archiveState.error || metadataState.error || directory.error || (mode === 'Actions' && configState.error)
	);

	function matchesQuery(...fields: (string | undefined)[]) {
		const text = fields.join(' ').toLowerCase();
		return terms.every((term) => text.includes(term));
	}

	const matches = $derived.by(() => {
		const pins = new Set(config.pinned_sessions);
		// Search the whole directory, but mount only the best matches in large histories.
		return (directory.entries ?? [])
			.filter((entry) =>
				entry.key !== compareFrom?.key &&
				isArchived(entry.key) === archivedOnly &&
				matchesSessionQuery(entry, parsedQuery, customTitle(entry.key), sessionTags(entry.key))
			)
			.sort((a, b) => Number(pins.has(b.key)) - Number(pins.has(a.key)))
			.slice(0, 40);
	});

	const actions = $derived.by(() => {
		const items: Action[] = [];
		const entry = current;
		if (entry) {
			const pinned = config.pinned_sessions.includes(entry.key);
			const archived = isArchived(entry.key);
			const custom = customTitle(entry.key);
			const tags = sessionTags(entry.key);
			const missingId = isSessionKey(entry.key) ? '' : 'Waiting for a valid session ID';
			const settings = !configState.loaded ? 'Waiting for settings' : configState.saving ? 'Saving settings' : '';
			items.push(
				{
					id: 'pin',
					label: pinned ? 'Unpin session' : 'Pin session',
					icon: pinned ? PinOffIcon : PinIcon,
					disabled: missingId || settings,
					run: async () => {
						const saved = await updateConfig({ pin: { key: entry.key, pinned: !pinned } });
						if (!saved) throw new Error(configState.error || 'Could not save the pin.');
						return pinned ? 'Session unpinned.' : 'Session pinned.';
					}
				},
				{
					id: 'rename',
					label: 'Rename session',
					keywords: 'title name custom',
					icon: PencilIcon,
					detail: custom ? 'Custom name · This browser only' : 'This browser only',
					disabled: missingId,
					run: () => openRename(entry)
				},
				{
					id: 'tags',
					label: 'Edit tags',
					keywords: 'add remove tag label',
					icon: TagIcon,
					detail: tags.length ? tags.map((tag) => `#${tag}`).join(' ') : 'This browser only',
					disabled: missingId,
					run: () => openTags()
				},
				{
					id: 'archive',
					label: archived ? 'Unarchive session' : 'Archive session',
					icon: archived ? RestoreIcon : ArchiveIcon,
					detail: 'This browser only',
					disabled: missingId || (!archived && entry.status === 'running' ? 'Wait for the live run to finish' : ''),
					run: () => changeArchive(entry, !archived)
				},
				{
					id: 'copy',
					label: 'Copy resume command',
					keywords: 'terminal cli shell',
					icon: CopyIcon,
					disabled: missingId,
					run: async () => {
						await copyResumeCommand(entry, navigator.clipboard);
						return 'Resume command copied.';
					}
				},
				{
					id: 'compare',
					label: 'Compare with…',
					keywords: 'side by side split two sessions',
					icon: CompareIcon,
					detail: 'Pick the second session',
					disabled: missingId,
					run: () => startCompare(entry)
				},
				{
					id: 'handoff',
					label: 'Handoff',
					keywords: 'export summary bundle markdown continue',
					icon: HandoffIcon,
					run: async () => {
						directory.switcher = false;
						await tick();
						directory.handoff = true;
					}
				},
				{
					id: 'copy-path',
					label: 'Copy path',
					keywords: 'directory folder cwd',
					icon: FolderIcon,
					detail: shortPath(entry.cwd),
					disabled: isValidCwd(entry.cwd) ? '' : 'No working directory',
					run: async () => {
						await copyPath(entry.cwd, navigator.clipboard);
						return 'Path copied.';
					}
				}
			);
			if (openCaps.showTerminal) {
				const noCwd = isValidCwd(entry.cwd) ? '' : 'No working directory';
				const termName = resolvedTerminal?.name;
				const resumeHint =
					resolvedTerminal && !resolvedTerminal.supports_resume
						? `${resolvedTerminal.name} · Opens directory and copies command`
						: termName
							? `${termName} · ${shortPath(entry.cwd)}`
							: shortPath(entry.cwd);
				items.push(
					{
						id: 'open-terminal',
						label: 'Open in terminal',
						keywords: 'terminal shell iterm ghostty wezterm directory folder',
						icon: TerminalIcon,
						detail: termName ? `${termName} · ${shortPath(entry.cwd)}` : shortPath(entry.cwd),
						disabled: missingId || noCwd,
						run: async () => {
							const res = await api<OpenTerminalResult>(
								`/sessions/${entry.agent}/${entry.id}/open-terminal`,
								{ resume: false }
							);
							return `Opened in ${res.name}.`;
						}
					},
					{
						id: 'resume-terminal',
						label: 'Resume in terminal',
						keywords: 'terminal cli shell iterm ghostty wezterm',
						icon: SquareTerminalIcon,
						detail: resumeHint,
						disabled: missingId || noCwd,
						run: async () => {
							const res = await api<OpenTerminalResult>(
								`/sessions/${entry.agent}/${entry.id}/open-terminal`,
								{ resume: true }
							);
							if (res.resumed) return `Resuming in ${res.name}.`;
							try {
								await copyResumeCommand(entry, navigator.clipboard);
								return `Opened ${res.name}. Resume command copied.`;
							} catch {
								return `Opened ${res.name}. Copy the resume command to continue.`;
							}
						}
					}
				);
			}
			for (const editor of openCaps.editors) {
				items.push({
					id: `open-editor-${editor.id}`,
					label: `Open in ${editor.name}`,
					keywords: 'editor ide code open',
					icon: CodeIcon,
					detail: shortPath(entry.cwd),
					disabled: isValidCwd(entry.cwd) ? '' : 'No working directory',
					run: async () => {
						openExternalUrl(editorDeepLink(editor.id, entry.cwd));
						return `Opening in ${editor.name}.`;
					}
				});
			}
			if (canMarkUnread(entry)) {
				items.push({
					id: 'unread',
					label: 'Mark as unread',
					keywords: 'attention review inbox',
					icon: BellDotIcon,
					detail: 'Back to Ready for review · This browser only',
					// Leave the chat first. An open chat marks its last run as reviewed.
					run: async () => {
						await navigate('/');
						markUnread(entry);
					}
				});
			}
			if (directory.attention.some((item) => item.entry.key === entry.key)) {
				for (const [option, label] of Object.entries(SNOOZE_OPTIONS)) {
					items.push({
						id: `snooze-${option}`,
						label: `Snooze attention: ${label}`,
						keywords: 'snooze hide later inbox',
						icon: BellOffIcon,
						detail: 'Returns early on new activity',
						run: async () => {
							setSnooze(entry.key, option as SnoozeOption);
							return 'Snoozed.';
						}
					});
				}
			}
			const muted = notify.muted.includes(entry.key);
			const followed = notify.followed.includes(entry.key);
			const notifyOff = notify.enabled ? '' : 'Enable notifications in settings first';
			items.push(
				{
					id: 'notify-mute',
					label: muted ? 'Unmute notifications' : 'Mute notifications',
					keywords: 'notification push silence quiet',
					icon: muted ? BellIcon : BellOffIcon,
					detail: 'This session · This device',
					disabled: missingId || notifyOff,
					run: async () => {
						await setSessionNotify(entry.key, muted ? null : 'muted');
						return muted ? 'Notifications unmuted.' : 'Notifications muted for this session.';
					}
				},
				{
					id: 'notify-follow',
					label: followed ? 'Stop notifying for this session' : 'Notify for this session',
					keywords: 'notification push follow watch done',
					icon: BellRingIcon,
					detail: 'Each question, failure, and finished run · This device',
					disabled: missingId || notifyOff,
					run: async () => {
						await setSessionNotify(entry.key, followed ? null : 'followed');
						return followed ? 'Back to the default notifications.' : 'Notifying for this session.';
					}
				}
			);
		}
		const target = next;
		items.push(
			{
				id: 'new',
				label: entry ? 'New session with same agent and directory' : 'New session',
				icon: PlusIcon,
				detail: entry ? `${entry.agent} ${shortPath(entry.cwd)}` : '',
				run: () => navigate(entry ? newSessionHref(entry.agent, entry.cwd) : '/new')
			},
			{
				id: 'attention',
				label: 'Next session needing attention',
				icon: BellIcon,
				detail: target ? `${CATEGORIES[target.category]} · ${sessionTitle(target.entry.key, target.entry.title)}` : undefined,
				disabled: target ? '' : 'Nothing else needs attention',
				run: () => navigate(target!.entry.href)
			},
			{ id: 'home', label: 'Go home', icon: HouseIcon, run: () => navigate('/') },
			{ id: 'settings', label: 'Open settings', icon: SettingsIcon, run: () => navigate('/settings') }
		);
		return items.filter((item) => matchesQuery(item.label, item.keywords));
	});

	function clearFeedback() {
		error = '';
		message = '';
		metadataState.error = '';
	}

	async function selectMode(value: (typeof modes)[number]) {
		clearFeedback();
		subview = null;
		compareFrom = null;
		archivedOnly = value === 'Archived';
		query = value === 'Actions' ? '>' : '';
		await tick();
		input?.focus();
		command?.updateSelectedToIndex(0);
	}

	async function startCompare(entry: Entry) {
		compareFrom = entry;
		archivedOnly = false;
		query = '';
		await tick();
		input?.focus();
		command?.updateSelectedToIndex(0);
	}

	async function openRename(entry: Entry) {
		clearFeedback();
		renameDraft = customTitle(entry.key) ?? entry.title;
		subview = 'rename';
		await tick();
		renameInput?.focus();
		renameInput?.select();
	}

	async function openTags() {
		clearFeedback();
		tagDraft = '';
		subview = 'tags';
		await tick();
		tagInput?.focus();
	}

	async function exitSubview(status = '') {
		subview = null;
		error = '';
		metadataState.error = '';
		message = status;
		await tick();
		input?.focus();
		command?.updateSelectedToIndex(0);
	}

	async function submitRename(event?: SubmitEvent) {
		event?.preventDefault();
		if (!current) return;
		const normalized = normalizeTitle(renameDraft);
		if (!customTitle(current.key) && normalized === normalizeTitle(current.title)) {
			await exitSubview();
			return;
		}
		if (!setCustomTitle(current.key, normalized)) return;
		await exitSubview(normalized ? 'Session renamed.' : 'Restored derived title.');
	}

	async function resetRename() {
		if (!current) return;
		if (!setCustomTitle(current.key, '')) return;
		await exitSubview('Restored derived title.');
	}

	async function submitTag(event?: SubmitEvent) {
		event?.preventDefault();
		if (!current) return;
		clearFeedback();
		if (!setSessionTag(current.key, tagDraft, true)) return;
		tagDraft = '';
		message = 'Tag added.';
		await tick();
		tagInput?.focus();
	}

	function toggleTag(tag: string, present: boolean) {
		if (!current) return;
		clearFeedback();
		if (!setSessionTag(current.key, tag, present)) return;
		message = present ? `Added #${tag}.` : `Removed #${tag}.`;
	}

	async function navigate(href: string) {
		await goto(href);
		directory.switcher = false;
	}

	async function changeArchive(entry: Entry, archive: boolean) {
		// A run may have started since the last directory poll.
		if (archive && (entry.status === 'running' || hasLiveRun(entry.key, await api<Run[]>('/runs')))) {
			throw new Error('Wait for the live run to finish before archiving this session.');
		}
		setArchived(entry.key, archive);
		if (archiveState.error) return;
		if (mode === 'Archived') {
			await tick();
			command?.updateSelectedToIndex(0);
		}
		return archive ? 'Archived in this browser. Transcript unchanged.' : 'Session restored.';
	}

	async function perform(run: Action['run']) {
		if (busy) return;
		busy = true;
		clearFeedback();
		const origin = input;
		try {
			const result = await run();
			if (origin === input && result) message = result;
		} catch (e) {
			if (origin === input) error = e instanceof Error ? e.message : 'Could not complete the action.';
		} finally {
			busy = false;
		}
	}
</script>

<Dialog.Root bind:open={directory.switcher}>
	<Dialog.Portal>
		<Dialog.Overlay class="fixed inset-0 z-50 bg-black/40" />
		<Dialog.Content
			class="fixed top-[clamp(6dvh,50dvh-18rem,22dvh)] left-1/2 z-50 flex max-h-[88dvh] w-[min(38rem,94vw)] -translate-x-1/2 flex-col overflow-hidden rounded-lg bg-popover text-popover-foreground shadow-sm ring-1 ring-border motion-safe:animate-in motion-safe:fade-in motion-safe:duration-150"
			onEscapeKeydown={(event) => {
				if (subview) {
					event.preventDefault();
					void exitSubview();
				} else if (compareFrom) {
					event.preventDefault();
					void selectMode('Actions');
				}
			}}
			onOpenAutoFocus={(event) => {
				event.preventDefault();
				previous = document.activeElement as HTMLElement;
				input?.focus();
			}}
			onCloseAutoFocus={(event) => {
				event.preventDefault();
				query = '';
				archivedOnly = false;
				subview = null;
				compareFrom = null;
				clearFeedback();
				previous?.focus();
			}}
		>
			<Dialog.Title class="sr-only">Switch session or run an action</Dialog.Title>
			<div class="flex items-center gap-1 px-2 pt-2">
				{#each modes as value}
					<button
						type="button"
						aria-pressed={!subview && !compareFrom && mode === value}
						class="min-h-10 rounded-md px-2 text-xs font-medium text-muted-foreground hover:bg-muted aria-pressed:bg-muted aria-pressed:text-foreground sm:px-3 sm:text-sm"
						onclick={() => selectMode(value)}
					>
						{#if value === 'Actions'}<kbd aria-hidden="true">&gt;</kbd>{/if}
						{value}
					</button>
				{/each}
				<Dialog.Close aria-label="Close" class="ml-auto rounded-md p-2.5 hover:bg-muted">
					<XIcon class="size-4" />
				</Dialog.Close>
			</div>
			{#if subview === 'rename' && current}
				<div class="flex flex-col gap-3 p-4">
					<div class="flex items-center gap-2">
						<Button variant="ghost" size="icon-sm" aria-label="Back to actions" onclick={() => exitSubview()}>
							<ArrowLeftIcon />
						</Button>
						<div class="min-w-0">
							<p class="text-sm font-medium">Rename session</p>
							<p class="truncate text-xs text-muted-foreground">Derived: {current.title}</p>
						</div>
					</div>
					{#if problem}
						<p role="alert" class="text-sm wrap-anywhere text-destructive">{problem}</p>
					{/if}
					<form class="flex flex-col gap-3" onsubmit={submitRename}>
						<Input
							bind:ref={renameInput}
							bind:value={renameDraft}
							maxlength={MAX_TITLE_LENGTH}
							aria-label="Session name"
							placeholder={current.title}
							oninput={clearFeedback}
							class="text-base sm:text-sm"
						/>
						<div class="flex flex-wrap items-center gap-2">
							<Button type="submit" size="sm">Save</Button>
							{#if currentCustomTitle}
								<Button type="button" variant="outline" size="sm" onclick={resetRename}>
									Restore derived title
								</Button>
							{/if}
							<Button type="button" variant="ghost" size="sm" class="ml-auto" onclick={() => exitSubview()}>
								Cancel
							</Button>
						</div>
					</form>
				</div>
			{:else if subview === 'tags' && current}
				<div class="flex flex-col gap-3 p-4">
					<div class="flex items-center gap-2">
						<Button variant="ghost" size="icon-sm" aria-label="Back to actions" onclick={() => exitSubview()}>
							<ArrowLeftIcon />
						</Button>
						<div class="min-w-0">
							<p class="text-sm font-medium">Edit tags</p>
							<p class="truncate text-xs text-muted-foreground">{currentTitle}</p>
						</div>
					</div>
					{#if problem}
						<p role="alert" class="text-sm wrap-anywhere text-destructive">{problem}</p>
					{/if}
					{#if message}
						<p role="status" class="text-xs text-muted-foreground">{message}</p>
					{/if}
					<form class="flex items-center gap-2" onsubmit={submitTag}>
						<Input
							bind:ref={tagInput}
							bind:value={tagDraft}
							maxlength={MAX_TAG_LENGTH}
							aria-label="Add tag"
							placeholder="Add tag (e.g. review, incident)"
							oninput={clearFeedback}
							class="min-w-0 flex-1 text-base sm:text-sm"
						/>
						<Button type="submit" size="sm" disabled={!tagDraft.trim()}>Add</Button>
					</form>
					<div class="flex flex-col gap-2">
						{#if currentTags.length}
							<div class="flex flex-wrap items-center gap-1.5">
								{#each currentTags as tag (tag)}
									<button
										type="button"
										aria-label={`Remove tag ${tag}`}
										class="inline-flex min-h-7 cursor-pointer items-center gap-1 rounded-full bg-secondary px-2.5 py-0.5 text-xs font-medium text-secondary-foreground hover:bg-secondary/80"
										onclick={() => toggleTag(tag, false)}
									>
										#{tag}
										<XIcon class="size-3" />
									</button>
								{/each}
							</div>
						{:else}
							<p class="text-xs text-muted-foreground">No tags on this session yet.</p>
						{/if}
						{#if suggestedTags.length}
							<div class="flex flex-col gap-1.5 border-t pt-2">
								<p class="text-xs text-muted-foreground">Existing tags</p>
								<div class="flex max-h-28 flex-wrap gap-1.5 overflow-y-auto">
									{#each suggestedTags as tag (tag)}
										<button
											type="button"
											aria-label={`Add tag ${tag}`}
											class="inline-flex min-h-7 cursor-pointer items-center gap-1 rounded-full border border-border px-2.5 py-0.5 text-xs text-muted-foreground hover:bg-muted hover:text-foreground"
											onclick={() => toggleTag(tag, true)}
										>
											<PlusIcon class="size-3" />
											#{tag}
										</button>
									{/each}
								</div>
							</div>
						{/if}
					</div>
				</div>
			{:else}
				<Command.Root bind:this={command} label={mode} shouldFilter={false} loop vimBindings={false} class="flex min-h-0 flex-col">
					<div class="flex items-center gap-2 border-b px-4 focus-within:border-ring">
						<SearchIcon class="size-4 shrink-0 text-muted-foreground" />
						<Command.Input
							bind:ref={input}
							bind:value={query}
							oninput={clearFeedback}
							placeholder={archivedOnly ? 'Find an archived session (#tag)' : 'Title, #tag, agent or directory'}
							class="h-11 min-w-0 flex-1 text-base outline-none sm:text-sm"
						/>
					</div>
					{#if problem}
						<p role="alert" class="max-h-24 overflow-y-auto px-4 py-2 text-sm wrap-anywhere text-destructive">
							{problem}
						</p>
					{/if}
					{#if message || busy}
						<p role="status" class="px-4 py-2 text-sm">{message || 'Working...'}</p>
					{:else if compareFrom && mode === 'Sessions'}
						<p class="truncate px-4 pt-2 text-xs text-muted-foreground">
							Compare “{sessionTitle(compareFrom.key, compareFrom.title)}” with…
						</p>
					{:else if mode === 'Actions' && current}
						<p class="truncate px-4 pt-2 text-xs text-muted-foreground">Current chat: {currentTitle}</p>
					{/if}
					<Command.List class="max-h-[min(55dvh,28rem)] overflow-y-auto p-1">
						<Command.Viewport>
							{#if mode === 'Actions'}
								{#each actions as action (action.id)}
									<Command.Item
										value={action.id}
										disabled={!!action.disabled}
										onSelect={() => perform(action.run)}
										class="flex min-h-11 cursor-pointer items-center gap-3 rounded-md border-l-2 border-transparent px-3 py-2 text-sm data-disabled:cursor-default data-disabled:text-muted-foreground data-selected:border-primary data-selected:bg-foreground/10"
									>
										<action.icon class="size-4 shrink-0" />
										<span class="min-w-0">
											{action.label}
											{#if action.disabled || action.detail}
												<span class="block truncate text-xs text-muted-foreground">{action.disabled || action.detail}</span>
											{/if}
										</span>
									</Command.Item>
								{:else}
									<p role="status" class="p-3 text-sm text-muted-foreground">No matching actions.</p>
								{/each}
							{:else}
								{#each matches as entry (entry.key)}
									<Command.Item
										value={entry.key}
										onSelect={() => perform(() => archivedOnly ? changeArchive(entry, false)
											: compareFrom ? navigate(compareHref(compareFrom.key, entry.key))
											: navigate(entry.href))}
										class="flex cursor-pointer items-center gap-3 rounded-md border-l-2 border-transparent px-3 py-2 data-selected:border-primary data-selected:bg-foreground/10"
									>
										<SessionLabel {entry} />
										{#if archivedOnly}
											<span class="text-xs font-medium">Restore</span>
										{/if}
									</Command.Item>
								{:else}
									<p role="status" class="p-3 text-sm text-muted-foreground">
										{!directory.entries ? 'Loading sessions...' : archivedOnly ? 'No matching archived sessions.' : 'No matching sessions.'}
									</p>
								{/each}
							{/if}
						</Command.Viewport>
					</Command.List>
				</Command.Root>
			{/if}
			<Dialog.Description class="flex gap-4 border-t px-4 py-3 text-xs text-muted-foreground max-sm:sr-only">
				{#if subview === 'rename'}
					<span><kbd class="text-foreground">Enter</kbd> Save</span>
					<span><kbd class="text-foreground">Esc</kbd> Back</span>
				{:else if subview === 'tags'}
					<span><kbd class="text-foreground">Enter</kbd> Add tag</span>
					<span><kbd class="text-foreground">Esc</kbd> Back</span>
				{:else}
					<span><kbd class="text-foreground">↑↓</kbd> Navigate</span>
					<span><kbd class="text-foreground">Enter</kbd> {mode === 'Actions' ? 'Run' : archivedOnly ? 'Restore' : compareFrom ? 'Compare' : 'Open'}</span>
					<span><kbd class="text-foreground">Esc</kbd> {compareFrom ? 'Back' : 'Close'}</span>
				{/if}
			</Dialog.Description>
		</Dialog.Content>
	</Dialog.Portal>
</Dialog.Root>

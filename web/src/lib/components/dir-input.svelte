<script lang="ts">
	import { api, shortPath, type DirMatchKind, type DirSuggestions } from '#lib/api.svelte.js';
	import { Input } from '#lib/components/ui/input/index.js';
	import CheckIcon from '@lucide/svelte/icons/check';
	import ChevronRightIcon from '@lucide/svelte/icons/chevron-right';
	import FolderIcon from '@lucide/svelte/icons/folder';
	import HistoryIcon from '@lucide/svelte/icons/history';
	import { tick } from 'svelte';

	let {
		id = 'cwd',
		value = $bindable(''),
		recent = [],
		placeholder = '~/dev/project'
	}: {
		id?: string;
		value?: string;
		recent?: string[];
		placeholder?: string;
	} = $props();

	interface OptionItem {
		id: string;
		path: string;
		label: string;
		source: 'recent' | 'fs';
		kind?: DirMatchKind;
	}

	let inputEl = $state<HTMLInputElement | null>(null);
	let listboxEl = $state<HTMLDivElement | null>(null);
	let open = $state(false);
	let focused = $state(false);
	let suggestions = $state<DirSuggestions | null>(null);
	let activeIndex = $state(0);
	let userNavigated = $state(false);
	let requestSeq = 0;
	let debounceTimer: ReturnType<typeof setTimeout> | undefined;

	const normalizedRecent = $derived.by(() => {
		const seen = new Set<string>();
		const list: string[] = [];
		for (const dir of recent) {
			const short = shortPath(dir).replace(/\/+$/, '') || '/';
			if (!seen.has(short)) {
				seen.add(short);
				list.push(short);
			}
		}
		return list;
	});

	const items = $derived.by(() => {
		const trimmed = value.trim();
		const result: OptionItem[] = [];
		const seen = new Set<string>();

		if (trimmed === '') {
			for (const dir of normalizedRecent.slice(0, 6)) {
				seen.add(dir);
				result.push({ id: `recent:${dir}`, path: dir, label: dir, source: 'recent' });
			}
		} else if (!trimmed.includes('/') && !trimmed.startsWith('~')) {
			const needle = trimmed.toLowerCase();
			for (const dir of normalizedRecent) {
				if (dir.toLowerCase().includes(needle)) {
					seen.add(dir);
					result.push({ id: `recent:${dir}`, path: dir, label: dir, source: 'recent' });
					if (result.length >= 4) break;
				}
			}
		}

		for (const entry of suggestions?.entries ?? []) {
			if (seen.has(entry.path)) continue;
			seen.add(entry.path);
			result.push({
				id: `fs:${entry.path}`,
				path: entry.path,
				label: entry.path,
				source: 'fs',
				kind: entry.kind
			});
		}
		return result;
	});

	const recentItems = $derived(items.filter((item) => item.source === 'recent'));
	const fsItems = $derived(items.filter((item) => item.source === 'fs'));

	const statusKnown = $derived(
		suggestions !== null && suggestions.query === value.trim() && value.trim().length > 0
	);
	const exists = $derived(statusKnown && Boolean(suggestions?.exists));
	const missing = $derived(statusKnown && !suggestions?.exists);

	const canTabComplete = $derived(
		open &&
			(items.length > 0 ||
				Boolean(suggestions?.completion && suggestions.completion !== value.trim()))
	);

	function withTrailingSlash(path: string): string {
		return path === '/' ? '/' : path.endsWith('/') ? path : `${path}/`;
	}

	async function fetchDirs(query: string): Promise<DirSuggestions | null> {
		const seq = ++requestSeq;
		try {
			const res = await api<DirSuggestions>(`/dirs?q=${encodeURIComponent(query)}`);
			if (seq !== requestSeq) return null;
			suggestions = res;
			activeIndex = 0;
			userNavigated = false;
			return res;
		} catch {
			return null;
		}
	}

	function scheduleFetch(query: string, immediate = false) {
		clearTimeout(debounceTimer);
		if (immediate) {
			void fetchDirs(query);
			return;
		}
		debounceTimer = setTimeout(() => {
			void fetchDirs(query);
		}, 60);
	}

	$effect(() => {
		const q = value;
		if (!focused && q.trim() === '') return;
		scheduleFetch(q);
		return () => clearTimeout(debounceTimer);
	});

	async function scrollActiveIntoView() {
		await tick();
		const active = listboxEl?.querySelector<HTMLElement>('[data-active="true"]');
		active?.scrollIntoView({ block: 'nearest' });
	}

	function applyValue(next: string, keepOpen: boolean) {
		value = next;
		open = keepOpen;
		userNavigated = false;
		activeIndex = 0;
		if (keepOpen) {
			scheduleFetch(next, true);
		}
		void tick().then(() => {
			if (keepOpen) inputEl?.focus();
		});
	}

	async function triggerTabComplete() {
		let current = suggestions;
		if (!current || current.query !== value.trim()) {
			current = await fetchDirs(value);
		}
		if (userNavigated && items[activeIndex]) {
			applyValue(withTrailingSlash(items[activeIndex].path), true);
			return;
		}
		if (current?.completion && current.completion !== value) {
			applyValue(current.completion, true);
			return;
		}
		const target = items[activeIndex] ?? items[0];
		if (target) {
			applyValue(withTrailingSlash(target.path), true);
		}
	}

	function selectItem(item: OptionItem, drill: boolean) {
		if (item.source === 'recent' && !drill) {
			applyValue(item.path, false);
			scheduleFetch(item.path, true);
			return;
		}
		const next = drill ? withTrailingSlash(item.path) : item.path;
		value = next;
		userNavigated = false;
		activeIndex = 0;
		if (drill) {
			open = true;
			scheduleFetch(next, true);
			inputEl?.focus();
		} else {
			// Selecting a directory populates it and immediately reveals any
			// subdirectories so users can keep tapping deeper or move straight to the prompt.
			open = true;
			void fetchDirs(next).then((res) => {
				if (res && res.entries.length === 0) {
					open = false;
				}
			});
			inputEl?.focus();
		}
	}

	function onKeyDown(e: KeyboardEvent) {
		if (e.key === 'ArrowDown' || (e.ctrlKey && !e.metaKey && !e.altKey && e.key === 'n')) {
			if (items.length === 0) {
				open = true;
				scheduleFetch(value, true);
				return;
			}
			e.preventDefault();
			if (!open) {
				open = true;
				activeIndex = 0;
			} else {
				activeIndex = (activeIndex + 1) % items.length;
			}
			userNavigated = true;
			void scrollActiveIntoView();
			return;
		}

		if (e.key === 'ArrowUp' || (e.ctrlKey && !e.metaKey && !e.altKey && e.key === 'p')) {
			if (items.length === 0) return;
			e.preventDefault();
			if (!open) {
				open = true;
				activeIndex = items.length - 1;
			} else {
				activeIndex = (activeIndex - 1 + items.length) % items.length;
			}
			userNavigated = true;
			void scrollActiveIntoView();
			return;
		}

		if (e.key === 'Tab' && !e.shiftKey && !e.ctrlKey && !e.metaKey && !e.altKey) {
			if (!open) return;
			const stale = !suggestions || suggestions.query !== value.trim();
			if (stale || canTabComplete) {
				e.preventDefault();
				void triggerTabComplete();
			}
			return;
		}

		if (e.key === 'Enter' && open) {
			e.preventDefault();
			if (items[activeIndex] && (userNavigated || !exists)) {
				const chosen = items[activeIndex].path;
				applyValue(chosen, false);
				scheduleFetch(chosen, true);
			} else {
				open = false;
			}
			return;
		}

		if (e.key === 'Escape' && open) {
			e.preventDefault();
			open = false;
		}
	}

	function optionIndex(item: OptionItem): number {
		return items.findIndex((candidate) => candidate.id === item.id);
	}

	const fsHeading = $derived.by(() => {
		if (!suggestions) return '';
		if (suggestions.exists && fsItems.some((item) => item.kind === 'child')) {
			return `Folders in ${suggestions.base}`;
		}
		return `Matches in ${suggestions.base}`;
	});

	const activeOptionId = $derived(open && items[activeIndex] ? `dir-opt-${activeIndex}` : undefined);
</script>

<div class="flex flex-col gap-1.5">
	<div class="relative">
		<div class="relative flex items-center">
			<Input
				bind:ref={inputEl}
				{id}
				bind:value
				{placeholder}
				role="combobox"
				aria-autocomplete="list"
				aria-expanded={open && items.length > 0}
				aria-controls="dir-suggestions-listbox"
				aria-activedescendant={activeOptionId}
				autocomplete="off"
				autocapitalize="off"
				autocorrect="off"
				spellcheck={false}
				class="pr-20 font-mono text-base"
				onfocus={() => {
					focused = true;
					open = true;
					scheduleFetch(value, true);
				}}
				onblur={() => {
					focused = false;
					open = false;
				}}
				oninput={() => {
					open = true;
					userNavigated = false;
				}}
				onkeydown={onKeyDown}
			/>
			<div class="pointer-events-none absolute right-2 flex items-center gap-1.5">
				{#if canTabComplete}
					<button
						type="button"
						tabindex={-1}
						class="pointer-events-auto rounded border border-border bg-muted px-1.5 py-0.5 text-[10px] font-medium text-muted-foreground transition-colors hover:text-foreground"
						title="Complete directory (Tab)"
						onmousedown={(e) => e.preventDefault()}
						onclick={() => void triggerTabComplete()}
					>
						Tab
					</button>
				{/if}
				{#if exists}
					<CheckIcon class="size-4 text-primary" aria-label="Directory exists" />
				{/if}
			</div>
		</div>

		{#if open && items.length > 0}
			<div
				bind:this={listboxEl}
				id="dir-suggestions-listbox"
				role="listbox"
				aria-label="Directory suggestions"
				class="absolute top-full right-0 left-0 z-30 mt-1.5 max-h-64 overflow-y-auto rounded-xl border border-border bg-popover p-1 text-popover-foreground shadow-lg"
			>
			{#if recentItems.length > 0}
				<div class="px-2 pt-1 pb-1 text-[11px] font-medium text-muted-foreground">Recent</div>
				{#each recentItems as item (item.id)}
					{@const idx = optionIndex(item)}
					{@const active = idx === activeIndex}
					<div
						id={`dir-opt-${idx}`}
						role="option"
						tabindex={-1}
						aria-selected={active}
						data-active={active}
						class={[
							'flex items-center gap-1 rounded-lg px-2 py-1.5 text-sm transition-colors',
							active ? 'bg-primary/15 text-foreground' : 'text-popover-foreground hover:bg-primary/10'
						]}
						onmouseenter={() => {
							activeIndex = idx;
						}}
						onmousedown={(e) => e.preventDefault()}
					>
						<button
							type="button"
							tabindex={-1}
							class="flex min-w-0 flex-1 cursor-pointer items-center gap-2 text-left font-mono"
							onclick={() => selectItem(item, false)}
						>
							<HistoryIcon class="size-3.5 shrink-0 text-muted-foreground" />
							<span class="truncate">{item.label}</span>
						</button>
						<button
							type="button"
							tabindex={-1}
							aria-label={`Browse inside ${item.path}`}
							title="Browse inside"
							class="flex size-6 shrink-0 cursor-pointer items-center justify-center rounded-md text-muted-foreground transition-colors hover:bg-background/60 hover:text-foreground"
							onclick={() => selectItem(item, true)}
						>
							<ChevronRightIcon class="size-3.5" />
						</button>
					</div>
				{/each}
			{/if}

			{#if fsItems.length > 0}
				{#if fsHeading}
					<div class="px-2 pt-1.5 pb-1 text-[11px] font-medium text-muted-foreground">
						{fsHeading}
					</div>
				{/if}
				{#each fsItems as item (item.id)}
					{@const idx = optionIndex(item)}
					{@const active = idx === activeIndex}
					<div
						id={`dir-opt-${idx}`}
						role="option"
						tabindex={-1}
						aria-selected={active}
						data-active={active}
						class={[
							'flex items-center gap-1 rounded-lg px-2 py-1.5 text-sm transition-colors',
							active ? 'bg-primary/15 text-foreground' : 'text-popover-foreground hover:bg-primary/10'
						]}
						onmouseenter={() => {
							activeIndex = idx;
						}}
						onmousedown={(e) => e.preventDefault()}
					>
						<button
							type="button"
							tabindex={-1}
							class="flex min-w-0 flex-1 cursor-pointer items-center gap-2 text-left font-mono"
							onclick={() => selectItem(item, false)}
						>
							<FolderIcon class="size-3.5 shrink-0 text-muted-foreground" />
							<span class="truncate">{item.label}</span>
						</button>
						<button
							type="button"
							tabindex={-1}
							aria-label={`Browse inside ${item.path}`}
							title="Browse inside"
							class="flex size-6 shrink-0 cursor-pointer items-center justify-center rounded-md text-muted-foreground transition-colors hover:bg-background/60 hover:text-foreground"
							onclick={() => selectItem(item, true)}
						>
							<ChevronRightIcon class="size-3.5" />
						</button>
					</div>
				{/each}
			{/if}
			</div>
		{/if}
	</div>

	<p class={['text-xs', missing ? 'text-destructive' : 'text-muted-foreground']}>
		{#if missing}
			Directory does not exist on the server.
		{:else}
			Type a path like <code class="font-mono">~/dev</code> · Press <kbd class="rounded border border-border px-1 py-0.5 text-[10px]">Tab</kbd> to complete.
		{/if}
	</p>
</div>

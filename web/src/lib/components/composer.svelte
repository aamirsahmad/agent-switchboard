<script lang="ts">
	import { MODES, type Agent, type Mode } from '#lib/api.svelte.js';
	import { config } from '#lib/config.svelte.js';
	import * as InputGroup from '#lib/components/ui/input-group/index.js';
	import PresetPicker from '#lib/components/preset-picker.svelte';
	import { editDraft, isModelId, readResolvedDraft, sendDraft, switchDraft } from '#lib/drafts.js';
	import {
		allowedEfforts,
		applyPreset,
		effortLabel,
		isEffort,
		matchesPreset,
		type Preset
	} from '#lib/presets.js';
	import ArrowUpIcon from '@lucide/svelte/icons/arrow-up';
	import SquareIcon from '@lucide/svelte/icons/square';
	import ListPlusIcon from '@lucide/svelte/icons/list-plus';
	import SlidersHorizontalIcon from '@lucide/svelte/icons/sliders-horizontal';
	import { untrack } from 'svelte';

	let {
		draftKey,
		draftAlias,
		agent,
		projectKey,
		projectName,
		running = false,
		queueing = false,
		stopping = false,
		forceStop = false,
		placeholder = 'Message the agent',
		onsend,
		onqueue,
		onstop
	}: {
		draftKey?: string;
		draftAlias?: string;
		/** Selects the suggested models and supported reasoning effort levels. */
		agent?: Agent | null;
		/** Project identity (`git:<common_dir>` or `cwd:<root>`) for saved presets. */
		projectKey?: string;
		projectName?: string;
		running?: boolean;
		queueing?: boolean;
		stopping?: boolean;
		forceStop?: boolean;
		placeholder?: string;
		/** Returns true when the server accepted the prompt. */
		onsend: (prompt: string, mode: Mode, model?: string, effort?: string) => Promise<boolean>;
		onqueue?: (prompt: string, mode: Mode, model?: string, effort?: string) => Promise<boolean>;
		onstop?: () => void;
	} = $props();

	let draft = $state(untrack(() => readResolvedDraft(draftKey, draftAlias)));
	let sending = $state(false);
	let sendError = $state(false);
	let presetsOpen = $state(false);
	let presetNotice = $state('');
	let container = $state<HTMLDivElement | null>(null);
	const queueMode = $derived(Boolean(onqueue) && (running || queueing));
	const models = $derived(agent ? config.models[agent] : []);
	const efforts = $derived(allowedEfforts(agent));
	const modelInvalid = $derived(draft.model.trim() !== '' && !isModelId(draft.model.trim()));
	const projectPresets = $derived(projectKey ? config.presets[projectKey] ?? [] : []);
	const activePreset = $derived(
		projectPresets.find((preset) =>
			matchesPreset(preset, { mode: draft.mode, model: draft.model, effort: draft.effort })
		)
	);
	const modelList = $props.id();
	let lastAgent = untrack(() => agent);

	$effect.pre(() => {
		const key = draftKey;
		const current = agent;
		untrack(() => {
			const switched = key !== draft.key;
			draft = switchDraft(draft, key);
			sendError = false;
			if (switched) {
				presetsOpen = false;
				presetNotice = '';
			}
			const changes: { model?: string; effort?: string } = {};
			// One draft can serve several agents (new session): model IDs are agent-specific.
			if (!switched && current !== lastAgent && draft.model) changes.model = '';
			if (draft.effort && (!current || !isEffort(draft.effort, current))) changes.effort = '';
			if (changes.model !== undefined || changes.effort !== undefined) editDraft(draft, changes);
			lastAgent = current;
		});
	});

	$effect(() => {
		if (!presetsOpen) return;
		const onPointerDown = (e: PointerEvent) => {
			if (container && !container.contains(e.target as Node)) presetsOpen = false;
		};
		document.addEventListener('pointerdown', onPointerDown);
		return () => document.removeEventListener('pointerdown', onPointerDown);
	});

	function handlePreset(preset: Preset) {
		const { changes, unsupportedEffort } = applyPreset(preset, agent);
		editDraft(draft, changes);
		presetNotice = unsupportedEffort
			? `Preset applied. Effort "${unsupportedEffort}" is not supported by this agent.`
			: '';
	}

	let textarea = $state<HTMLTextAreaElement | null>(null);

	/** Add text on a new line at the end of the draft, and focus the composer. */
	export function insert(text: string) {
		const current = draft.text;
		editDraft(draft, { text: current && !current.endsWith('\n') ? `${current}\n${text}` : current + text });
		textarea?.focus();
		textarea?.setSelectionRange(draft.text.length, draft.text.length);
	}

	// A touch keyboard has no Shift+Enter, so Enter adds a line there.
	const touch = matchMedia('(pointer: coarse)').matches;

	async function send() {
		if (!draft.text.trim() || modelInvalid || (running && !onqueue) || sending) return;
		const submitted = draft;
		sending = true;
		sendError = false;
		try {
			await sendDraft(submitted, queueMode ? onqueue! : onsend);
		} catch {
			if (draft === submitted) sendError = true;
		} finally {
			sending = false;
		}
	}
</script>

<div bind:this={container} class="relative">
{#if presetsOpen && projectKey}
	<PresetPicker
		{projectKey}
		{projectName}
		mode={draft.mode}
		model={draft.model}
		effort={draft.effort}
		{modelInvalid}
		onapply={handlePreset}
		onclose={() => (presetsOpen = false)}
	/>
{/if}
<form
	onsubmit={(e) => {
		e.preventDefault();
		send();
	}}
>
	{#if draft.warning}
		<p role="status" class="mb-2 text-xs text-destructive">
			Draft storage failed. Changes may not be saved on this device.
		</p>
	{/if}
	{#if sendError}
		<p role="alert" class="mb-2 text-sm text-destructive">Could not send message. Try again.</p>
	{/if}
	{#if presetNotice}
		<p role="status" class="mb-2 text-xs text-muted-foreground">{presetNotice}</p>
	{/if}
	<InputGroup.Root class="rounded-2xl">
		<InputGroup.Textarea
			bind:ref={textarea}
			bind:value={() => draft.text, (text) => editDraft(draft, { text })}
			{placeholder}
			rows={1}
			class="max-h-40 min-h-10 text-base"
			onkeydown={(e: KeyboardEvent) => {
				if (e.key === 'Enter' && !e.shiftKey && !touch && !e.isComposing) {
					e.preventDefault();
					send();
				}
			}}
		/>
		<InputGroup.Addon align="block-end" class="justify-between gap-2">
			<div class="flex min-w-0 flex-1 flex-wrap items-center gap-1.5">
				<select
					bind:value={() => draft.mode, (mode) => editDraft(draft, { mode })}
					aria-label="Permission mode"
					class="h-8 min-w-0 rounded-md bg-transparent px-1 text-base text-muted-foreground outline-none focus-visible:ring-2 focus-visible:ring-ring/50"
				>
					{#each MODES as m (m.id)}
						<option value={m.id}>{m.name}</option>
					{/each}
				</select>
				<input
					bind:value={() => draft.model, (model) => editDraft(draft, { model })}
					list={modelList}
					placeholder="Default"
					aria-label="Model for the next message"
					aria-invalid={modelInvalid}
					title="Model for the next message. Empty uses the agent's default."
					autocomplete="off"
					autocapitalize="off"
					spellcheck="false"
					class="h-8 w-28 min-w-0 rounded-md bg-transparent px-1 text-base text-muted-foreground outline-none placeholder:text-muted-foreground focus-visible:ring-2 focus-visible:ring-ring/50 aria-invalid:text-destructive"
				/>
				<select
					bind:value={() => draft.effort, (effort) => {
						presetNotice = '';
						editDraft(draft, { effort });
					}}
					disabled={efforts.length === 0}
					aria-label="Reasoning effort for the next message"
					title={efforts.length > 0
						? "Reasoning effort for the next message. Default uses the agent's setting."
						: 'Reasoning effort is not supported for this agent.'}
					class="h-8 min-w-0 rounded-md bg-transparent px-1 text-base text-muted-foreground outline-none focus-visible:ring-2 focus-visible:ring-ring/50 disabled:opacity-50"
				>
					<option value="">Default effort</option>
					{#each efforts as level (level)}
						<option value={level}>{effortLabel(level)}</option>
					{/each}
				</select>
				{#if projectKey}
					<button
						type="button"
						aria-label="Project presets"
						aria-haspopup="dialog"
						aria-expanded={presetsOpen}
						title={activePreset ? `Preset: ${activePreset.name}` : 'Apply or save project presets'}
						class={[
							'inline-flex h-8 max-w-32 shrink-0 cursor-pointer items-center gap-1 rounded-md px-2 text-xs font-medium transition-colors outline-none focus-visible:ring-2 focus-visible:ring-ring/50',
							presetsOpen || activePreset
								? 'bg-muted text-foreground'
								: 'text-muted-foreground hover:bg-muted/60 hover:text-foreground'
						]}
						onclick={() => (presetsOpen = !presetsOpen)}
					>
						<SlidersHorizontalIcon class="size-3.5 shrink-0" />
						<span class="truncate">{activePreset ? activePreset.name : 'Presets'}</span>
						{#if !activePreset && projectPresets.length > 0}
							<span class="text-[11px] text-muted-foreground tabular-nums">{projectPresets.length}</span>
						{/if}
					</button>
				{/if}
			</div>
			<datalist id={modelList}>
				{#each models as id (id)}<option value={id}></option>{/each}
			</datalist>
			<div class="flex shrink-0 items-center gap-2">
			{#if running}
				<InputGroup.Button
					type="button"
					variant="destructive"
					size="sm"
					class="h-8 gap-1.5 rounded-full bg-destructive px-3 font-medium text-destructive-foreground hover:bg-destructive/90 dark:bg-destructive dark:text-destructive-foreground dark:hover:bg-destructive/90"
					aria-label={forceStop
						? 'Force stop response'
						: stopping
							? 'Stopping response, click again to force stop'
							: 'Stop response'}
					title={stopping
						? 'Click again or press Ctrl+C to force stop'
						: 'Stop response (Ctrl+C)'}
					onclick={onstop}
				>
					<SquareIcon class="size-3 fill-current" />
					<span class={queueMode ? 'hidden min-[380px]:inline' : ''}>{forceStop ? 'Force stop' : stopping ? 'Stopping…' : 'Stop'}</span>
					{#if !touch && !stopping}
						<kbd class="hidden rounded bg-destructive-foreground/15 px-1 text-[10px] font-normal sm:inline">^C</kbd>
					{/if}
				</InputGroup.Button>
			{/if}
			{#if !running || onqueue}
				<InputGroup.Button
					type="submit"
					variant="default"
					size={queueMode ? 'sm' : 'icon-sm'}
					class={queueMode ? 'rounded-lg' : 'rounded-full'}
					aria-label={queueMode ? 'Queue message' : 'Send'}
					disabled={!draft.text.trim() || modelInvalid || sending}
				>
					{#if queueMode}<ListPlusIcon /><span>Queue</span>{:else}<ArrowUpIcon />{/if}
				</InputGroup.Button>
			{/if}
			</div>
		</InputGroup.Addon>
	</InputGroup.Root>
</form>
</div>

<script lang="ts">
	import type { Mode } from '#lib/api.svelte.js';
	import { Button } from '#lib/components/ui/button/index.js';
	import { Input } from '#lib/components/ui/input/index.js';
	import { config, configState, updateConfig } from '#lib/config.svelte.js';
	import {
		MAX_PRESET_NAME,
		buildPreset,
		matchesPreset,
		presetSummary,
		type Preset
	} from '#lib/presets.js';
	import CheckIcon from '@lucide/svelte/icons/check';
	import Trash2Icon from '@lucide/svelte/icons/trash-2';
	import XIcon from '@lucide/svelte/icons/x';

	let {
		projectKey,
		projectName,
		mode,
		model,
		effort,
		modelInvalid = false,
		onapply,
		onclose
	}: {
		projectKey: string;
		projectName?: string;
		mode: Mode;
		model: string;
		effort: string;
		modelInvalid?: boolean;
		onapply: (preset: Preset) => void;
		onclose: () => void;
	} = $props();

	let name = $state('');
	let saving = $state(false);
	let error = $state('');

	const presets = $derived(config.presets[projectKey] ?? []);
	const selection = $derived({ mode, model, effort });
	const currentSummary = $derived(
		presetSummary({
			name: '',
			mode,
			model: model.trim() || undefined,
			effort: effort || undefined
		})
	);
	const candidate = $derived(modelInvalid ? null : buildPreset(name, selection));

	async function save() {
		if (!candidate || saving) return;
		saving = true;
		error = '';
		const ok = await updateConfig({
			preset: { action: 'save', project: projectKey, preset: candidate }
		});
		saving = false;
		if (ok) {
			name = '';
		} else {
			error = configState.error || 'Could not save preset.';
		}
	}

	async function remove(presetName: string) {
		if (saving) return;
		saving = true;
		error = '';
		const ok = await updateConfig({
			preset: { action: 'delete', project: projectKey, name: presetName }
		});
		saving = false;
		if (!ok) {
			error = configState.error || 'Could not delete preset.';
		}
	}
</script>

<svelte:window
	onkeydown={(e) => {
		if (e.key === 'Escape') {
			e.preventDefault();
			onclose();
		}
	}}
/>

<div
	role="dialog"
	aria-label="Project presets"
	class="absolute right-0 bottom-full left-0 z-30 mb-2 flex flex-col gap-2 rounded-xl border border-border bg-popover p-2.5 text-popover-foreground shadow-lg sm:left-auto sm:w-80"
>
	<div class="flex items-center justify-between gap-2">
		<div class="min-w-0">
			<p class="truncate text-xs font-semibold">
				Presets{#if projectName}
					<span class="font-normal text-muted-foreground"> · {projectName}</span>
				{/if}
			</p>
		</div>
		<Button variant="ghost" size="icon-sm" class="size-6" aria-label="Close presets" onclick={onclose}>
			<XIcon class="size-3.5" />
		</Button>
	</div>

	{#if error}
		<p role="alert" class="text-xs text-destructive">{error}</p>
	{/if}

	{#if presets.length > 0}
		<ul class="flex max-h-48 flex-col gap-1 overflow-y-auto">
			{#each presets as preset (preset.name)}
				{@const active = matchesPreset(preset, selection)}
				<li class="flex items-center gap-1 rounded-lg hover:bg-muted/70">
					<button
						type="button"
						class="flex min-w-0 flex-1 cursor-pointer items-center gap-2 rounded-lg px-2 py-1.5 text-left"
						onclick={() => {
							onapply(preset);
							onclose();
						}}
					>
						<div class="min-w-0 flex-1">
							<p class="truncate text-xs font-medium text-foreground">{preset.name}</p>
							<p class="truncate text-[11px] text-muted-foreground">{presetSummary(preset)}</p>
						</div>
						{#if active}
							<CheckIcon class="size-3.5 shrink-0 text-primary" aria-label="Active preset" />
						{/if}
					</button>
					<Button
						variant="ghost"
						size="icon-sm"
						class="size-7 shrink-0 text-muted-foreground hover:text-destructive"
						aria-label={`Delete preset ${preset.name}`}
						title="Delete preset"
						disabled={saving}
						onclick={() => void remove(preset.name)}
					>
						<Trash2Icon class="size-3.5" />
					</Button>
				</li>
			{/each}
		</ul>
	{:else}
		<p class="px-1 text-xs text-muted-foreground">No presets saved for this project yet.</p>
	{/if}

	<div class="flex flex-col gap-1.5 border-t pt-2">
		<p class="truncate text-[11px] text-muted-foreground" title={currentSummary}>
			Save current: {currentSummary}
		</p>
		<form
			class="flex items-center gap-1.5"
			onsubmit={(e) => {
				e.preventDefault();
				void save();
			}}
		>
			<Input
				bind:value={name}
				placeholder="Preset name (e.g. Quick fix)"
				aria-label="New preset name"
				maxlength={MAX_PRESET_NAME}
				autocomplete="off"
				class="h-8 text-xs"
			/>
			<Button type="submit" size="sm" class="h-8 shrink-0" disabled={!candidate || saving}>
				Save
			</Button>
		</form>
	</div>
</div>

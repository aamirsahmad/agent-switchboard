<script lang="ts">
	import { MODES, type Mode } from '#lib/api.svelte.js';
	import * as InputGroup from '#lib/components/ui/input-group/index.js';
	import ArrowUpIcon from '@lucide/svelte/icons/arrow-up';
	import SquareIcon from '@lucide/svelte/icons/square';

	let {
		running = false,
		stopping = false,
		forceStop = false,
		placeholder = 'Message the agent',
		onsend,
		onstop
	}: {
		running?: boolean;
		stopping?: boolean;
		forceStop?: boolean;
		placeholder?: string;
		/** Returns true when the server accepted the prompt. */
		onsend: (prompt: string, mode: Mode) => Promise<boolean>;
		onstop?: () => void;
	} = $props();

	let text = $state('');
	let sending = $state(false);
	let mode = $state<Mode>((localStorage.getItem('mode') as Mode | null) ?? 'edit');

	// A touch keyboard has no Shift+Enter, so Enter adds a line there.
	const touch = matchMedia('(pointer: coarse)').matches;

	async function send() {
		const prompt = text.trim();
		if (!prompt || running || sending) return;
		localStorage.setItem('mode', mode);
		sending = true;
		// Keep the text if the server refuses the prompt.
		if (await onsend(prompt, mode)) text = '';
		sending = false;
	}
</script>

<form
	onsubmit={(e) => {
		e.preventDefault();
		send();
	}}
>
	<InputGroup.Root class="rounded-2xl">
		<InputGroup.Textarea
			bind:value={text}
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
		<InputGroup.Addon align="block-end" class="justify-between">
			<select
				bind:value={mode}
				aria-label="Permission mode"
				class="h-8 rounded-md bg-transparent px-1 text-base text-muted-foreground outline-none focus-visible:ring-2 focus-visible:ring-ring/50"
			>
				{#each MODES as m (m.id)}
					<option value={m.id}>{m.name}</option>
				{/each}
			</select>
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
					<span>{forceStop ? 'Force stop' : stopping ? 'Stopping…' : 'Stop'}</span>
					{#if !touch && !stopping}
						<kbd class="hidden rounded bg-destructive-foreground/15 px-1 text-[10px] font-normal sm:inline">^C</kbd>
					{/if}
				</InputGroup.Button>
			{:else}
				<InputGroup.Button
					type="submit"
					variant="default"
					size="icon-sm"
					class="rounded-full"
					aria-label="Send"
					disabled={!text.trim() || sending}
				>
					<ArrowUpIcon />
				</InputGroup.Button>
			{/if}
		</InputGroup.Addon>
	</InputGroup.Root>
</form>

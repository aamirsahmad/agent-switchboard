<script lang="ts">
	import { goto } from '$app/navigation';
	import { Dialog } from 'bits-ui';
	import { untrack } from 'svelte';
	import { AGENTS, api, type Agent, type Block, type ModelInfo, type Project } from '#lib/api.svelte.js';
	import type { Changes } from '#lib/changes.js';
	import { editDraft, readDraft } from '#lib/drafts.js';
	import { buildHandoff, handoffFilename, type HandoffEvidence } from '#lib/handoff.js';
	import { newSessionHref } from '#lib/session-actions.js';
	import AgentDot from '#lib/components/agent-dot.svelte';
	import { Button } from '#lib/components/ui/button/index.js';
	import { Textarea } from '#lib/components/ui/textarea/index.js';
	import CopyIcon from '@lucide/svelte/icons/clipboard-copy';
	import DownloadIcon from '@lucide/svelte/icons/download';
	import SendIcon from '@lucide/svelte/icons/send';
	import XIcon from '@lucide/svelte/icons/x';

	let {
		open = $bindable(false),
		agent,
		sessionId,
		cwd,
		title,
		model,
		project,
		blocks
	}: {
		open: boolean;
		agent: Agent | null;
		sessionId: string | null;
		cwd: string;
		title: string;
		model: ModelInfo;
		project?: Project;
		blocks: Block[];
	} = $props();

	let text = $state('');
	let loading = $state(false);
	let message = $state('');
	let error = $state('');
	let target = $state<Agent>(untrack(() => agent ?? 'claude'));
	let textarea = $state<HTMLTextAreaElement | null>(null);

	// Collect the evidence each time the dialog opens. Later transcript changes
	// do not replace the user's edits.
	$effect(() => {
		if (open) untrack(() => void collect());
	});

	async function collect() {
		loading = true;
		message = error = '';
		let changes: HandoffEvidence['changes'];
		if (agent && sessionId) {
			try {
				changes = await api<Changes>(`/sessions/${agent}/${encodeURIComponent(sessionId)}/changes`);
			} catch (e) {
				changes = { error: (e as Error).message };
			}
		}
		text = buildHandoff({
			agent, sessionId, cwd, title, model, project, changes, blocks: $state.snapshot(blocks) as Block[]
		});
		loading = false;
	}

	async function copy() {
		message = error = '';
		try {
			if (!navigator.clipboard?.writeText) throw new Error();
			await navigator.clipboard.writeText(text);
			message = 'Handoff copied.';
		} catch {
			error = 'Could not copy. Open Switchboard over HTTPS or localhost and allow clipboard access.';
		}
	}

	function download() {
		const url = URL.createObjectURL(new Blob([text], { type: 'text/markdown' }));
		const link = document.createElement('a');
		link.href = url;
		link.download = handoffFilename(title, sessionId);
		link.click();
		URL.revokeObjectURL(url);
	}

	async function startSession() {
		message = error = '';
		const draft = readDraft('new-session');
		if (draft.text.trim() && draft.text !== text && !confirm('Replace the unsent draft of the new-session form?')) return;
		editDraft(draft, { text });
		if (draft.warning) {
			error = 'Could not save the draft in this browser.';
			return;
		}
		open = false;
		await goto(newSessionHref(target, cwd));
	}
</script>

<Dialog.Root bind:open>
	<Dialog.Portal>
		<Dialog.Overlay class="fixed inset-0 z-50 bg-black/40" />
		<Dialog.Content
			class="fixed top-1/2 left-1/2 z-50 flex max-h-[92dvh] w-[min(48rem,96vw)] -translate-x-1/2 -translate-y-1/2 flex-col gap-3 overflow-hidden rounded-lg bg-popover p-4 text-popover-foreground shadow-sm ring-1 ring-border motion-safe:animate-in motion-safe:fade-in motion-safe:duration-150"
			onOpenAutoFocus={(event) => {
				event.preventDefault();
				textarea?.focus();
			}}
		>
			<div class="flex items-center gap-2">
				<Dialog.Title class="mr-auto text-sm font-semibold">Handoff</Dialog.Title>
				<Dialog.Close aria-label="Close" class="rounded-md p-2 hover:bg-muted"><XIcon class="size-4" /></Dialog.Close>
			</div>
			<Dialog.Description class="text-xs text-muted-foreground">
				Assembled from the transcript and Git status. Nothing is sent until you choose an action. Edit before you share.
			</Dialog.Description>
			<Textarea
				bind:ref={textarea}
				bind:value={text}
				disabled={loading}
				aria-label="Handoff Markdown"
				placeholder={loading ? 'Collecting evidence…' : ''}
				class="min-h-64 flex-1 overflow-y-auto font-mono text-xs field-sizing-fixed"
			/>
			<div class="flex flex-wrap items-center gap-2">
				<Button variant="outline" size="sm" disabled={loading} onclick={copy}><CopyIcon /> Copy as Markdown</Button>
				<Button variant="outline" size="sm" disabled={loading} onclick={download}><DownloadIcon /> Download .md</Button>
			</div>
			<div class="flex flex-wrap items-center gap-2 border-t pt-3">
				<span class="text-xs text-muted-foreground">New session agent</span>
				<div class="flex gap-1" role="group" aria-label="Agent for the new session">
					{#each AGENTS as a (a.id)}
						<Button
							variant={target === a.id ? 'secondary' : 'ghost'}
							size="sm"
							aria-pressed={target === a.id}
							onclick={() => (target = a.id)}
						>
							<AgentDot agent={a.id} />
							{a.name}
						</Button>
					{/each}
				</div>
				<Button size="sm" class="ml-auto" disabled={loading || !text.trim()} onclick={startSession}>
					<SendIcon /> Start new session with this
				</Button>
			</div>
			{#if error}<p role="alert" class="text-xs text-destructive">{error}</p>{/if}
			{#if message}<p role="status" class="text-xs text-muted-foreground">{message}</p>{/if}
		</Dialog.Content>
	</Dialog.Portal>
</Dialog.Root>

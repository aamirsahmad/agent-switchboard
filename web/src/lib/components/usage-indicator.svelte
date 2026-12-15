<script lang="ts">
	import { Popover } from 'bits-ui';
	import type { Tokens, Usage } from '#lib/api.svelte.js';
	import { formatExactTokens, summarizeUsage, type UsageTone } from '#lib/usage.js';

	let { usage }: { usage?: Usage } = $props();
	const summary = $derived(summarizeUsage(usage));

	function meterFill(tone: UsageTone): string {
		if (tone === 'danger') return 'bg-destructive';
		if (tone === 'warn') return 'bg-amber-500';
		return 'bg-foreground/70';
	}

	function percentColor(tone: UsageTone): string {
		if (tone === 'danger') return 'text-destructive';
		if (tone === 'warn') return 'text-amber-600 dark:text-amber-400';
		return 'text-foreground';
	}

	function formatPart(value: number | undefined): string {
		return typeof value === 'number' && Number.isFinite(value)
			? formatExactTokens(value)
			: 'Not reported';
	}
</script>

{#snippet tokenRows(tokens: Tokens)}
	<dl class="mt-1 space-y-0.5 tabular-nums">
		<div class="flex items-center justify-between gap-3">
			<dt class="text-muted-foreground">Input</dt>
			<dd class={tokens.input === undefined ? 'text-muted-foreground' : 'text-foreground'}>
				{formatPart(tokens.input)}
			</dd>
		</div>
		<div class="flex items-center justify-between gap-3">
			<dt class="text-muted-foreground">Cached</dt>
			<dd class={tokens.cached === undefined ? 'text-muted-foreground' : 'text-foreground'}>
				{formatPart(tokens.cached)}
			</dd>
		</div>
		<div class="flex items-center justify-between gap-3">
			<dt class="text-muted-foreground">Output</dt>
			<dd class={tokens.output === undefined ? 'text-muted-foreground' : 'text-foreground'}>
				{formatPart(tokens.output)}
			</dd>
		</div>
	</dl>
{/snippet}

{#if summary}
	<Popover.Root>
		<Popover.Trigger
			class="inline-flex shrink-0 items-center gap-1.5 rounded px-1.5 py-0.5 text-xs text-muted-foreground tabular-nums transition-colors hover:bg-accent hover:text-foreground focus-visible:outline-none focus-visible:ring-1 focus-visible:ring-ring"
			title={summary.label}
			aria-label={summary.label}
		>
			{#if summary.context}
				<span
					class="inline-flex h-1.5 w-11 shrink-0 overflow-hidden rounded-full bg-muted"
					aria-hidden="true"
				>
					<span
						class={['h-full rounded-full transition-[width]', meterFill(summary.context.tone)]}
						style="width: {summary.context.meterPercent}%"
					></span>
				</span>
				<span class={['font-medium', percentColor(summary.context.tone)]}>
					{summary.context.percentLabel}
				</span>
				<span class="hidden sm:inline">{summary.context.compactRatio}</span>
			{:else if summary.compactTokens}
				<span>{summary.compactTokens}</span>
			{/if}
		</Popover.Trigger>
		<Popover.Portal>
			<Popover.Content
				side="bottom"
				align="start"
				sideOffset={6}
				collisionPadding={12}
				class="z-50 w-72 rounded-lg bg-popover p-3 text-xs text-popover-foreground shadow-md ring-1 ring-foreground/10 data-open:animate-in data-closed:animate-out data-closed:fade-out-0 data-open:fade-in-0 data-closed:zoom-out-95 data-open:zoom-in-95"
			>
				<div class="flex items-baseline justify-between gap-2 border-b pb-2">
					<span class="font-medium text-foreground">Usage</span>
					<span class="text-[11px] text-muted-foreground">Reported by agent</span>
				</div>

				<div class="space-y-3 pt-2.5">
					<div>
						{#if summary.context}
							<div class="flex items-baseline justify-between gap-2 tabular-nums">
								<span class="font-medium text-foreground">Context</span>
								<span>
									{formatExactTokens(summary.context.used)} / {formatExactTokens(summary.context.window)}
									<span class={['ml-1 font-medium', percentColor(summary.context.tone)]}>
										({summary.context.percentLabel})
									</span>
								</span>
							</div>
							<div
								class="mt-1.5 h-1.5 w-full overflow-hidden rounded-full bg-muted"
								role="progressbar"
								aria-label="Context window usage"
								aria-valuenow={summary.context.used}
								aria-valuemin={0}
								aria-valuemax={summary.context.window}
							>
								<div
									class={['h-full rounded-full transition-[width]', meterFill(summary.context.tone)]}
									style="width: {summary.context.meterPercent}%"
								></div>
							</div>
						{:else if summary.usage.context_window !== undefined && summary.usage.context_window > 0}
							<div class="flex items-baseline justify-between gap-2 tabular-nums">
								<span class="text-muted-foreground">Context window</span>
								<span>{formatExactTokens(summary.usage.context_window)}</span>
							</div>
						{:else}
							<div class="flex items-baseline justify-between gap-2">
								<span class="text-muted-foreground">Context window</span>
								<span class="text-muted-foreground">Not reported</span>
							</div>
						{/if}
					</div>

					<div>
						{#if summary.hasLast && summary.usage.last}
							<p class="font-medium text-foreground">Last turn</p>
							{@render tokenRows(summary.usage.last)}
						{:else}
							<div class="flex items-baseline justify-between gap-2">
								<span class="text-muted-foreground">Last turn</span>
								<span class="text-muted-foreground">Not reported</span>
							</div>
						{/if}
					</div>

					<div>
						{#if summary.hasTotal && summary.usage.total}
							<p class="font-medium text-foreground">Total</p>
							{@render tokenRows(summary.usage.total)}
						{:else}
							<div class="flex items-baseline justify-between gap-2">
								<span class="text-muted-foreground">Total</span>
								<span class="text-muted-foreground">Not reported</span>
							</div>
						{/if}
					</div>
				</div>

				{#if summary.hasCached}
					<p class="mt-2.5 border-t pt-2 text-[11px] text-muted-foreground">
						Input includes cached tokens.
					</p>
				{/if}
			</Popover.Content>
		</Popover.Portal>
	</Popover.Root>
{/if}

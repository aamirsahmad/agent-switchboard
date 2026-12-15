import type { Run, Session, Tokens, Usage } from './api.svelte.js';

export type UsageTone = 'normal' | 'warn' | 'danger';

export interface ContextSummary {
	used: number;
	window: number;
	/** Unclamped percentage, rounded to the nearest integer for display. */
	percent: number;
	/** Clamped 0..100 fill percentage for the progress meter. */
	meterPercent: number;
	percentLabel: string;
	compactRatio: string;
	tone: UsageTone;
}

export interface UsageSummary {
	usage: Usage;
	context?: ContextSummary;
	/** Compact token summary shown when a context meter cannot be drawn. */
	compactTokens?: string;
	/** Plain-text description for native tooltips and screen readers. */
	label: string;
	hasLast: boolean;
	hasTotal: boolean;
	hasCached: boolean;
}

function isCount(value: unknown): value is number {
	return typeof value === 'number' && Number.isFinite(value) && value >= 0;
}

export function hasTokens(tokens?: Tokens): boolean {
	if (!tokens) return false;
	return isCount(tokens.input) || isCount(tokens.cached) || isCount(tokens.output);
}

/** True when the usage object contains at least one reported token count. */
export function hasUsage(usage?: Usage): boolean {
	if (!usage) return false;
	return hasTokens(usage.last) || hasTokens(usage.total);
}

/** Merge a streamed usage event into the current run usage, matching `Activity::apply`. */
export function mergeUsage(current: Usage | undefined, incoming: Usage): Usage | undefined {
	const merged: Usage = {
		last: incoming.last ?? current?.last,
		total: incoming.total ?? current?.total,
		context_window: incoming.context_window ?? current?.context_window
	};
	return hasUsage(merged) || isCount(merged.context_window) ? merged : undefined;
}

function sameTokens(a?: Tokens, b?: Tokens): boolean {
	return Boolean(a && b) && a?.input === b?.input && a?.cached === b?.cached && a?.output === b?.output;
}

/**
 * Pick the usage to display for a chat.
 * Active runs take precedence over the saved session.
 */
export function selectUsage(
	session?: Pick<Session, 'usage' | 'updated'>,
	run?: Pick<Run, 'usage' | 'state' | 'started'>
): Usage | undefined {
	const saved = hasUsage(session?.usage) ? session!.usage : undefined;
	const live = hasUsage(run?.usage) ? run!.usage : undefined;
	if (run?.state === 'running') {
		return live ?? saved;
	}
	if (!saved) return live;
	if (!live) return saved;
	if (session && run && run.started >= session.updated) {
		return live;
	}
	// A finished Claude run carries `total` and `context_window` from its final
	// result event, while the saved transcript only stores `last`. Keep them
	// while the saved transcript still matches the run's last turn.
	if (sameTokens(saved.last, live.last)) {
		return {
			last: saved.last,
			total: saved.total ?? live.total,
			context_window: saved.context_window ?? live.context_window
		};
	}
	return saved;
}

/** Format a token count compactly, for example `850`, `1.2k`, `128k`, or `1M`. */
export function formatTokens(count: number): string {
	if (!Number.isFinite(count) || count < 0) return '0';
	if (count < 1_000) return String(Math.round(count));
	if (count < 999_500) {
		if (count < 9_950) {
			return `${(count / 1_000).toFixed(1).replace(/\.0$/, '')}k`;
		}
		return `${Math.round(count / 1_000)}k`;
	}
	if (count < 9_950_000) {
		return `${(count / 1_000_000).toFixed(1).replace(/\.0$/, '')}M`;
	}
	return `${Math.round(count / 1_000_000)}M`;
}

/** Format a token count with grouping separators for detailed breakdowns. */
export function formatExactTokens(count: number): string {
	if (!Number.isFinite(count) || count < 0) return '0';
	return Math.round(count).toLocaleString('en-US');
}

/** Format context usage as a percentage without rounding small non-zero values down to 0%. */
export function formatPercent(used: number, window: number): string {
	if (!isCount(used) || !isCount(window) || window <= 0) return '';
	const pct = (used / window) * 100;
	if (used > 0 && pct < 0.5) return '<1%';
	return `${Math.round(pct)}%`;
}

function compactParts(tokens: Tokens): string {
	const parts: string[] = [];
	if (isCount(tokens.input)) parts.push(`${formatTokens(tokens.input)} in`);
	if (isCount(tokens.output)) parts.push(`${formatTokens(tokens.output)} out`);
	if (parts.length === 0 && isCount(tokens.cached)) {
		parts.push(`${formatTokens(tokens.cached)} cached`);
	}
	return parts.join(' · ');
}

function exactParts(tokens: Tokens): string {
	const parts: string[] = [];
	if (isCount(tokens.input)) parts.push(`${formatExactTokens(tokens.input)} input`);
	if (isCount(tokens.cached)) parts.push(`${formatExactTokens(tokens.cached)} cached`);
	if (isCount(tokens.output)) parts.push(`${formatExactTokens(tokens.output)} output`);
	return parts.join(', ');
}

/** Derive header display values from agent-reported usage. Returns undefined when no counts exist. */
export function summarizeUsage(usage?: Usage): UsageSummary | undefined {
	if (!hasUsage(usage) || !usage) return undefined;
	const hasLast = hasTokens(usage.last);
	const hasTotal = hasTokens(usage.total);
	const hasCached = isCount(usage.last?.cached) || isCount(usage.total?.cached);

	let context: ContextSummary | undefined;
	if (isCount(usage.last?.input) && isCount(usage.context_window) && usage.context_window > 0) {
		const used = usage.last.input;
		const window = usage.context_window;
		const raw = (used / window) * 100;
		const percent = Math.round(raw);
		const tone: UsageTone = raw >= 95 ? 'danger' : raw >= 80 ? 'warn' : 'normal';
		context = {
			used,
			window,
			percent,
			meterPercent: Math.min(100, Math.max(0, raw)),
			percentLabel: formatPercent(used, window),
			compactRatio: `${formatTokens(used)} / ${formatTokens(window)}`,
			tone
		};
	}

	let compactTokens: string | undefined;
	if (!context) {
		if (hasLast && usage.last) {
			compactTokens = compactParts(usage.last);
		} else if (hasTotal && usage.total) {
			compactTokens = `Total ${compactParts(usage.total)}`;
		}
	}

	let label: string;
	if (context) {
		label = `Context: ${formatExactTokens(context.used)} / ${formatExactTokens(context.window)} tokens (${context.percentLabel}), reported by agent`;
	} else if (hasLast && usage.last) {
		label = `Last turn: ${exactParts(usage.last)}, reported by agent`;
	} else if (hasTotal && usage.total) {
		label = `Total: ${exactParts(usage.total)}, reported by agent`;
	} else {
		label = 'Usage reported by agent';
	}

	return {
		usage,
		context,
		compactTokens,
		label,
		hasLast,
		hasTotal,
		hasCached
	};
}

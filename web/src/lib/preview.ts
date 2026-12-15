import type { ToolCall } from './api.svelte.js';
import type { Entry } from './sessions.js';

/** Collapse whitespace to one line and cut it to `max` characters. */
export function oneLine(text: string, max = 200): string {
	const line = text.split(/\s+/).filter(Boolean).join(' ');
	const chars = [...line];
	return chars.length > max ? `${chars.slice(0, max).join('')}…` : line;
}

/** Elapsed time as `m:ss`, or `h:mm:ss` after an hour. */
export function elapsed(seconds: number): string {
	const s = Math.max(0, Math.floor(seconds));
	const pad = (n: number) => String(n).padStart(2, '0');
	const h = Math.floor(s / 3600);
	const m = Math.floor((s % 3600) / 60);
	return h ? `${h}:${pad(m)}:${pad(s % 60)}` : `${m}:${pad(s % 60)}`;
}

/** The tool that a running session uses now. Idle sessions have none, even if the file has one. */
export function currentTool(entry: Entry): ToolCall | undefined {
	if (entry.status !== 'running') return undefined;
	return entry.run?.current_tool ?? entry.current_tool;
}

export function toolLine(tool: ToolCall): string {
	return oneLine(tool.summary ? `${tool.name} ${tool.summary}` : tool.name);
}

/** The last answer, for sessions that do not run now. */
export function lastAnswer(entry: Entry): string | undefined {
	if (entry.status === 'running' || !entry.last_answer) return undefined;
	return oneLine(entry.last_answer);
}

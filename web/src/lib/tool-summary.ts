import type { Tool } from '#lib/api.svelte.js';

function inputRecord(tool: Tool | undefined): Record<string, unknown> {
	if (!tool || typeof tool.input !== 'object' || tool.input === null) return {};
	return tool.input as Record<string, unknown>;
}

/** The shell command of a tool call, if it has one. */
export function toolCommand(tool: Tool | undefined): string | undefined {
	const input = inputRecord(tool);
	const c = input.command ?? input.cmd ?? input.CommandLine;
	return Array.isArray(c) ? c.join(' ') : typeof c === 'string' ? c : undefined;
}

/** One line that says what the tool call does. */
export function toolSummary(tool: Tool | undefined): string {
	const input = inputRecord(tool);
	const keys = [
		'description',
		'toolSummary',
		'file_path',
		'path',
		'Path',
		'pattern',
		'query',
		'url'
	];
	const value = keys.map((k) => input[k]).find((v) => typeof v === 'string' && v.trim().length > 0);
	return (value as string | undefined) ?? toolCommand(tool) ?? '';
}

/** Compact headline for a collapsed tool-call group, e.g. `Searched the web for ...` or `Read src/main.rs`. */
export function toolHeadline(tool: Tool | undefined): string {
	if (!tool) return '';
	const input = inputRecord(tool);
	const descriptive = [input.toolSummary, input.description].find(
		(v): v is string => typeof v === 'string' && v.trim().length > 0
	);
	if (descriptive) return descriptive.trim();
	const summary = toolSummary(tool).trim();
	return summary ? `${tool.name} ${summary}` : tool.name;
}

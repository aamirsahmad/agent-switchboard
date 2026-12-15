import type { Block, Tool } from './api.svelte.js';

export interface FileChange {
	path: string;
	status: 'modified' | 'added' | 'deleted' | 'renamed' | 'copied' | 'type changed' | 'conflicted' | 'untracked';
	from?: string;
}

export interface Changes {
	/** False when the session directory is not in a Git work tree. */
	git: boolean;
	root?: string;
	files: FileChange[];
	truncated: boolean;
}

export interface FileDiff {
	path: string;
	diff: string;
	truncated: boolean;
}

export interface DiffLine {
	kind: 'meta' | 'hunk' | 'add' | 'del' | 'context';
	text: string;
	/** Line number in the new file, for added and context lines. */
	line?: number;
}

/** Split a unified diff into lines with their kind and new-file line number. */
export function parseDiff(diff: string): DiffLine[] {
	const lines = diff.split('\n');
	if (lines.at(-1) === '') lines.pop();
	const result: DiffLine[] = [];
	let next: number | undefined;
	for (const text of lines) {
		const hunk = /^@@ -\d+(?:,\d+)? \+(\d+)(?:,\d+)? @@/.exec(text);
		if (hunk) {
			next = Number(hunk[1]);
			result.push({ kind: 'hunk', text });
		} else if (next === undefined) {
			result.push({ kind: 'meta', text });
		} else if (text.startsWith('+')) {
			result.push({ kind: 'add', text, line: next++ });
		} else if (text.startsWith('-')) {
			result.push({ kind: 'del', text });
		} else if (text.startsWith(' ') || text === '') {
			result.push({ kind: 'context', text, line: next++ });
		} else if (text.startsWith('\\')) {
			result.push({ kind: 'meta', text });
		} else {
			// The header of the next file, for example in a rename.
			next = undefined;
			result.push({ kind: 'meta', text });
		}
	}
	return result;
}

/** The reference that a review comment puts in the composer. */
export function commentRef(path: string, line?: number): string {
	return `${line === undefined ? path : `${path}:${line}`} — `;
}

const TEST_RUNNER =
	/(^|[\s;&|('"])(cargo (test|nextest)|(npm|pnpm|yarn|bun)( run)? test|pytest|python3? -m (pytest|unittest)|go test|npx (jest|vitest)|jest|vitest|(bundle exec )?rspec|rake test|mix test|dotnet test|mvn test|gradlew? test|make (test|check)|node --test)\b/;

function command(tool: Tool | undefined): string | undefined {
	const input = (typeof tool?.input === 'object' && tool.input) as Record<string, unknown> | false;
	const c = input && (input.command ?? input.cmd ?? input.CommandLine);
	return Array.isArray(c) ? c.join(' ') : typeof c === 'string' ? c : undefined;
}

export function isTestCommand(text: string): boolean {
	return TEST_RUNNER.test(text);
}

export interface TestRun {
	command: string;
	state: Tool['state'];
	/** Last lines of the output. */
	tail: string;
}

/** The last test-runner tool call after the last user message, if there is one. */
export function latestTestRun(blocks: Block[], lines = 8): TestRun | undefined {
	const start = blocks.findLastIndex((block) => block.kind === 'user') + 1;
	for (let i = blocks.length - 1; i >= start; i--) {
		const tool = blocks[i].tool;
		const text = command(tool);
		if (tool && text && isTestCommand(text)) {
			const output = (tool.output ?? '').trimEnd().split('\n');
			return { command: text, state: tool.state, tail: output.slice(-lines).join('\n') };
		}
	}
	return undefined;
}

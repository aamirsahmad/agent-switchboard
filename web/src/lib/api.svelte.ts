// Types and calls for the agent-switchboard API.

export type Agent = 'claude' | 'codex' | 'agy';
export type Kind = 'user' | 'text' | 'reasoning' | 'tool' | 'notice';
export type RunState = 'running' | 'done' | 'error' | 'stopped';
export type Mode = 'read' | 'edit' | 'full';

export interface Tool {
	name: string;
	input: unknown;
	output: string | null;
	state: 'running' | 'done' | 'error';
}

export interface Block {
	id: string;
	kind: Kind;
	text: string;
	tool?: Tool;
	streaming: boolean;
}

export type AgentEvent =
	| { type: 'session'; session_id: string }
	| ({ type: 'model' } & ModelInfo)
	| ({ type: 'usage' } & Usage)
	| ({ type: 'block' } & Block)
	| { type: 'delta'; id: string; kind: Kind; text: string }
	| { type: 'tool_result'; id: string; output: string; error: boolean }
	| { type: 'status'; state: RunState; detail: string | null };

export interface ModelInfo {
	model?: string;
	effort?: string;
}

/** Token counts reported by an agent. Omitted values were not reported. */
export interface Tokens {
	/** All input tokens, cached tokens included. */
	input?: number;
	/** The part of `input` that the provider read from its cache. */
	cached?: number;
	output?: number;
}

/** Token usage reported by an agent. Each field is optional. */
export interface Usage {
	/** The latest model call. `input` is the context that the call used. */
	last?: Tokens;
	/** Totals for the run or session, as the agent counts them. */
	total?: Tokens;
	/** Size of the context window of the model, in tokens. */
	context_window?: number;
}

export interface ToolCall {
	id: string;
	name: string;
	summary: string;
}

export type PendingKind = 'question' | 'approval';

/** An open question or approval request that the agent reported. */
export interface Pending extends ToolCall {
	kind: PendingKind;
}

export interface Activity {
	usage?: Usage;
	current_tool?: ToolCall;
	pending?: Pending;
}

export interface Project {
	root: string;
	name: string;
	branch?: string;
	worktree?: string;
	git_common_dir?: string;
}

export interface Session extends ModelInfo, Activity {
	agent: Agent;
	id: string;
	title: string;
	cwd: string;
	project?: Project;
	/** The newest assistant text, on one short line. */
	last_answer?: string;
	/** Seconds since the Unix epoch. */
	updated: number;
}

/** One piece of a search snippet. `hit` is true for text that matches the query. */
export interface SnippetPart {
	text: string;
	hit: boolean;
}

export interface SearchResult {
	hits: { session: Session; snippet: SnippetPart[] }[];
	/** Number of sessions in the search index. */
	indexed: number;
	/** True while the server makes the index for the first time. */
	indexing: boolean;
}

export interface Run extends ModelInfo, Activity {
	id: number;
	agent: Agent;
	session_id: string | null;
	cwd: string;
	project?: Project;
	prompt: string;
	mode: Mode;
	state: RunState;
	detail?: string;
	/** Number of transcript events that the session had before this run. */
	base: number;
	started: number;
	finished?: number;
}

export interface QueuedMessage {
	id: number;
	prompt: string;
	mode: Mode;
	model?: string;
	effort?: string;
	created: number;
}

export interface MessageQueue {
	id: number;
	agent: Agent;
	session_id: string | null;
	run_id: number;
	origin_run_id: number;
	items: QueuedMessage[];
	paused: boolean;
	error?: string | null;
	/** Loaded after a server restart and not resumed yet. */
	restored?: boolean;
}

export type DirMatchKind = 'child' | 'prefix' | 'substring';

export interface DirEntry {
	path: string;
	name: string;
	kind: DirMatchKind;
}

export interface DirSuggestions {
	query: string;
	exists: boolean;
	base: string;
	completion: string | null;
	entries: DirEntry[];
}

export const AGENTS: { id: Agent; name: string; dot: string }[] = [
	{ id: 'claude', name: 'Claude Code', dot: 'bg-orange-500' },
	{ id: 'codex', name: 'Codex', dot: 'bg-emerald-500' },
	{ id: 'agy', name: 'agy', dot: 'bg-sky-500' }
];

export const MODES: { id: Mode; name: string }[] = [
	{ id: 'read', name: 'Read only' },
	{ id: 'edit', name: 'Edit files' },
	{ id: 'full', name: 'Full access' }
];

/** `required` is true when the server refused a call because there is no valid token. */
export const auth = $state({ required: false });

/** Call the API. A `body` makes the call a POST. */
export async function api<T>(path: string, body?: unknown): Promise<T> {
	const res = await fetch(
		`/api${path}`,
		body === undefined
			? undefined
			: {
					method: 'POST',
					headers: { 'content-type': 'application/json' },
					body: JSON.stringify(body)
				}
	);
	if (res.status === 401 && path !== '/login') {
		auth.required = true;
	}
	if (!res.ok) {
		throw new Error((await res.text()) || res.statusText);
	}
	return res.json();
}

/** Apply one event to a list of blocks. `index` maps a block ID to its position. */
export function applyEvent(blocks: Block[], index: Map<string, number>, e: AgentEvent) {
	const at = 'id' in e ? index.get(e.id) : undefined;
	switch (e.type) {
		case 'block': {
			const { type: _, ...block } = e;
			if (at === undefined) {
				index.set(block.id, blocks.push(block) - 1);
			} else {
				blocks[at] = block;
			}
			break;
		}
		case 'delta':
			if (at === undefined) {
				const block = { id: e.id, kind: e.kind, text: e.text, streaming: true };
				index.set(e.id, blocks.push(block) - 1);
			} else {
				blocks[at].text += e.text;
			}
			break;
		case 'tool_result': {
			const tool = at === undefined ? undefined : blocks[at].tool;
			if (tool) {
				tool.output = e.output;
				tool.state = e.error ? 'error' : 'done';
				blocks[at!].streaming = false;
			}
			break;
		}
		case 'status':
			// The run ended, so nothing is in progress.
			if (e.state !== 'running') {
				for (const block of blocks) {
					block.streaming = false;
					if (block.tool?.state === 'running') {
						block.tool.state = e.state === 'done' ? 'done' : 'error';
					}
				}
			}
			break;
	}
}

/** Show a time as the age from now, for example `5m` or `3d`. */
export function age(seconds: number): string {
	const s = Math.max(0, Date.now() / 1000 - seconds);
	if (s < 60) return 'now';
	if (s < 3600) return `${Math.floor(s / 60)}m`;
	if (s < 86400) return `${Math.floor(s / 3600)}h`;
	return `${Math.floor(s / 86400)}d`;
}

/** Show a path with `~` for the home directory. */
export function shortPath(path: string): string {
	return path.replace(/^\/(Users|home)\/[^/]+/, '~');
}

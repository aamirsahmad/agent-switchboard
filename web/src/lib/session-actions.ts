import type { Agent, Run, Session, SnippetPart } from './api.svelte.js';
import type { Entry } from './sessions.js';

export const ARCHIVE_STORAGE_KEY = 'sb_archived_sessions';
export const RENAME_STORAGE_KEY = 'sb_session_titles';
export const TAGS_STORAGE_KEY = 'sb_session_tags';
export const MAX_TITLE_LENGTH = 200;
export const MAX_TAG_LENGTH = 32;

export function isAgent(value: unknown): value is Agent {
	return value === 'claude' || value === 'codex' || value === 'agy';
}

function isSessionId(value: unknown): value is string {
	return typeof value === 'string' && /^[a-zA-Z0-9][a-zA-Z0-9_-]*$/.test(value);
}

/** Run numbers are process-local and must never be persisted as session keys. */
export function isSessionKey(value: unknown): value is string {
	if (typeof value !== 'string') return false;
	const colon = value.indexOf(':');
	return colon > 0 && isAgent(value.slice(0, colon)) && isSessionId(value.slice(colon + 1));
}

export function currentChat(
	url: { pathname: string; searchParams: Pick<URLSearchParams, 'get'> },
	entries: Entry[]
) {
	const params = url.searchParams;
	if (url.pathname === '/compare') {
		const key = params.get(comparePane(params));
		return entries.find((entry) => entry.key === key);
	}
	if (url.pathname !== '/chat') return;
	const agent = params.get('agent');
	const id = params.get('id');
	if (agent && id) return entries.find((entry) => entry.agent === agent && entry.id === id);
	const run = params.get('run');
	if (run) return entries.find((entry) => entry.run && String(entry.run.id) === run);
}

export function hasLiveRun(key: string, runs: Run[]): boolean {
	return runs.some(
		(run) => run.state === 'running' && run.session_id !== null && `${run.agent}:${run.session_id}` === key
	);
}

/** Quote one literal POSIX shell argument, including embedded single quotes. */
export function shellQuote(value: string): string {
	if (value.includes('\0')) throw new Error('Shell arguments cannot contain a null byte.');
	return `'${value.replaceAll("'", "'\\''")}'`;
}

type ResumeTarget = Pick<Session, 'agent' | 'id' | 'cwd'>;

export function resumeCommand(session: ResumeTarget): string {
	if (!isAgent(session.agent)) throw new Error('This agent does not support terminal resume.');
	// IDs must be identifiers, not option names, picker queries, or transcript paths.
	if (!isSessionId(session.id)) {
		throw new Error('This session does not have a valid resume ID yet.');
	}
	if (!session.cwd.startsWith('/') || /[\x00-\x1f\x7f]/.test(session.cwd)) {
		throw new Error('An absolute working directory is required to resume this session.');
	}
	// Verified with the installed CLIs' help; never substitute "continue" or "last".
	const command = {
		claude: 'claude --resume',
		codex: 'codex resume',
		agy: 'agy --conversation'
	}[session.agent];
	return `cd -- ${shellQuote(session.cwd)} && ${command} ${shellQuote(session.id)}`;
}

export async function copyResumeCommand(session: ResumeTarget, clipboard?: Pick<Clipboard, 'writeText'>) {
	const command = resumeCommand(session);
	if (!clipboard?.writeText) throw new Error('Clipboard unavailable. Open Switchboard over HTTPS or localhost.');
	try {
		await clipboard.writeText(command);
	} catch {
		throw new Error('Could not copy the resume command. Allow clipboard access and try again.');
	}
}

export function newSessionHref(agent: Agent, cwd: string): string {
	if (!isAgent(agent)) throw new Error('Unknown agent.');
	return `/new?${new URLSearchParams({ agent, cwd })}`;
}

export type ComparePane = 'a' | 'b';

/** The focused pane of a compare view. The mobile view shows only this pane. */
export function comparePane(params: Pick<URLSearchParams, 'get'>): ComparePane {
	return params.get('focus') === 'b' ? 'b' : 'a';
}

/** Read a compare pane parameter, `<agent>:<id>`. */
export function parseCompareTarget(value: string | null): { agent: Agent; id: string } | undefined {
	if (!isSessionKey(value)) return;
	const colon = value.indexOf(':');
	return { agent: value.slice(0, colon) as Agent, id: value.slice(colon + 1) };
}

export function compareHref(a: string, b: string, focus: ComparePane = 'a'): string {
	if (!isSessionKey(a) || !isSessionKey(b)) throw new Error('Compare needs two saved sessions.');
	return `/compare?a=${a}&b=${b}${focus === 'b' ? '&focus=b' : ''}`;
}

type SessionDefaults = Pick<Session, 'agent' | 'cwd'>;

export function readSessionDefaults(): SessionDefaults {
	try {
		const agent = localStorage.getItem('agent');
		return { agent: isAgent(agent) ? agent : 'claude', cwd: localStorage.getItem('cwd') ?? '' };
	} catch {
		return { agent: 'claude', cwd: '' };
	}
}

export function saveSessionDefaults({ agent, cwd }: SessionDefaults): void {
	try {
		localStorage.setItem('agent', agent);
		localStorage.setItem('cwd', cwd);
	} catch {
		// Remembering preferences must not interrupt navigation to an accepted run.
	}
}

export function parseArchived(raw: string | null): string[] {
	try {
		const value: unknown = JSON.parse(raw ?? '[]');
		if (!Array.isArray(value)) return [];
		return [...new Set(value.filter(isSessionKey))];
	} catch {
		return [];
	}
}

export function persistArchived(
	storage: Pick<Storage, 'getItem' | 'setItem'>,
	key: string,
	value: boolean
): string[] {
	if (!isSessionKey(key)) throw new Error('A valid session key is required.');
	const keys = new Set(parseArchived(storage.getItem(ARCHIVE_STORAGE_KEY)));
	if (value) keys.add(key);
	else keys.delete(key);
	const next = [...keys];
	// Only publish the new state after persistence succeeds.
	storage.setItem(ARCHIVE_STORAGE_KEY, JSON.stringify(next));
	return next;
}

export function normalizeTitle(value: unknown): string {
	if (typeof value !== 'string') return '';
	return value
		.replace(/[\x00-\x1f\x7f]+/g, ' ')
		.replace(/\s+/g, ' ')
		.trim()
		.slice(0, MAX_TITLE_LENGTH)
		.trim();
}

export function parseTitles(raw: string | null): Record<string, string> {
	try {
		const value: unknown = JSON.parse(raw ?? '{}');
		if (!value || typeof value !== 'object' || Array.isArray(value)) return {};
		const titles: Record<string, string> = {};
		for (const [key, title] of Object.entries(value)) {
			if (!isSessionKey(key)) continue;
			const normalized = normalizeTitle(title);
			if (normalized) titles[key] = normalized;
		}
		return titles;
	} catch {
		return {};
	}
}

export function persistTitle(
	storage: Pick<Storage, 'getItem' | 'setItem'>,
	key: string,
	title: string
): Record<string, string> {
	if (!isSessionKey(key)) throw new Error('A valid session key is required.');
	const titles = parseTitles(storage.getItem(RENAME_STORAGE_KEY));
	const normalized = normalizeTitle(title);
	if (normalized) titles[key] = normalized;
	else delete titles[key];
	storage.setItem(RENAME_STORAGE_KEY, JSON.stringify(titles));
	return titles;
}

export function normalizeTag(value: unknown): string | null {
	if (typeof value !== 'string') return null;
	if (/[\x00-\x1f\x7f]/.test(value)) return null;
	const cleaned = value
		.trim()
		.replace(/^#+/, '')
		.trim()
		.toLowerCase()
		.replace(/\s+/g, '-');
	if (!cleaned || cleaned.length > MAX_TAG_LENGTH || cleaned.includes('#')) return null;
	return cleaned;
}

export function parseTags(raw: string | null): Record<string, string[]> {
	try {
		const value: unknown = JSON.parse(raw ?? '{}');
		if (!value || typeof value !== 'object' || Array.isArray(value)) return {};
		const tags: Record<string, string[]> = {};
		for (const [key, list] of Object.entries(value)) {
			if (!isSessionKey(key) || !Array.isArray(list)) continue;
			const normalized = [...new Set(list.map(normalizeTag).filter((tag): tag is string => tag !== null))];
			if (normalized.length) tags[key] = normalized;
		}
		return tags;
	} catch {
		return {};
	}
}

export function persistTag(
	storage: Pick<Storage, 'getItem' | 'setItem'>,
	key: string,
	tag: string,
	present: boolean
): Record<string, string[]> {
	if (!isSessionKey(key)) throw new Error('A valid session key is required.');
	const normalized = normalizeTag(tag);
	if (!normalized) throw new Error(`Enter a tag up to ${MAX_TAG_LENGTH} characters without #.`);
	const tags = parseTags(storage.getItem(TAGS_STORAGE_KEY));
	const next = new Set(tags[key] ?? []);
	if (present) next.add(normalized);
	else next.delete(normalized);
	if (next.size) tags[key] = [...next];
	else delete tags[key];
	storage.setItem(TAGS_STORAGE_KEY, JSON.stringify(tags));
	return tags;
}

export function collectTags(tagsBySession: Record<string, readonly string[]>): string[] {
	const unique = new Set<string>();
	for (const list of Object.values(tagsBySession)) {
		for (const tag of list) unique.add(tag);
	}
	return [...unique].sort();
}

export interface ParsedQuery {
	/** Lowercased tag filters extracted from `#tag` tokens (without leading `#`). */
	tags: string[];
	/** Remaining non-tag query text for server search and transcript highlights. */
	text: string;
	/** Lowercased whitespace-separated non-tag terms. */
	terms: string[];
}

export function parseSearchQuery(raw: string): ParsedQuery {
	const tags: string[] = [];
	const textTokens: string[] = [];
	for (const token of raw.trim().split(/\s+/)) {
		if (!token) continue;
		if (token.startsWith('#') && token.length > 1) {
			const filter = token.slice(1).toLowerCase();
			if (filter && !tags.includes(filter)) tags.push(filter);
		} else {
			textTokens.push(token);
		}
	}
	const text = textTokens.join(' ');
	return {
		tags,
		text,
		terms: textTokens.map((token) => token.toLowerCase())
	};
}

export function matchesTagFilters(tags: readonly string[], filters: readonly string[]): boolean {
	return filters.every((filter) => tags.some((tag) => tag.startsWith(filter)));
}

export function matchesSessionQuery(
	entry: Pick<Entry, 'title' | 'cwd' | 'agent' | 'key' | 'model' | 'effort'>,
	query: string | ParsedQuery,
	customTitle?: string,
	tags: readonly string[] = []
): boolean {
	const parsed = typeof query === 'string' ? parseSearchQuery(query) : query;
	if (!matchesTagFilters(tags, parsed.tags)) return false;
	if (!parsed.terms.length) return true;
	const text = [customTitle, entry.title, ...tags, entry.cwd, entry.agent, entry.key, entry.model, entry.effort]
		.filter(Boolean)
		.join(' ')
		.toLowerCase();
	return parsed.terms.every((term) => text.includes(term));
}

export interface SessionHit<T extends Pick<Entry, 'key' | 'title'> = Entry> {
	entry: T;
	snippet: SnippetPart[];
}

/** Combine local custom-name/tag matches with server full-text hits without duplicates. */
export function mergeSearchHits<T extends Pick<Entry, 'key' | 'title'>>(
	entries: readonly T[],
	serverHits: readonly SessionHit<T>[],
	parsed: ParsedQuery,
	getTitle: (key: string) => string | undefined,
	getTags: (key: string) => readonly string[]
): SessionHit<T>[] {
	const byKey = new Map(serverHits.map((hit) => [hit.entry.key, hit]));
	const merged: SessionHit<T>[] = [];
	const seen = new Set<string>();
	for (const entry of entries) {
		const custom = getTitle(entry.key);
		const tags = getTags(entry.key);
		if (!custom && !tags.length) continue;
		const meta = [custom, ...tags].filter(Boolean).join(' ').toLowerCase();
		const all = [custom, entry.title, ...tags].filter(Boolean).join(' ').toLowerCase();
		const hitsMeta = parsed.terms.some((term) => meta.includes(term));
		if (hitsMeta && parsed.terms.every((term) => all.includes(term))) {
			merged.push(byKey.get(entry.key) ?? { entry, snippet: [] });
			seen.add(entry.key);
		}
	}
	for (const hit of serverHits) {
		if (!seen.has(hit.entry.key)) merged.push(hit);
	}
	return merged;
}

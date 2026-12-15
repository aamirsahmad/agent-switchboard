import type { Project, SnippetPart } from './api.svelte.js';
import type { Entry } from './sessions.js';

export interface Checkout {
	key: string;
	branch?: string;
	worktree?: string;
	entries: Entry[];
}

export function projectKey(project?: Project, cwd = ''): string | undefined {
	const trimmed = cwd.trim();
	const root = project?.root || trimmed.replace(/\/+$/, '') || trimmed;
	if (project?.git_common_dir) return `git:${project.git_common_dir}`;
	return root ? `cwd:${root}` : undefined;
}

interface ProjectGroup {
	key: string;
	name: string;
	root: string;
	count: number;
	checkouts: Checkout[];
}

export function groupProjects(entries: readonly Entry[]): ProjectGroup[] {
	// Run-only rows have no repository metadata yet. Only reuse an exact cwd,
	// never a parent path (which might contain an independent nested repo).
	const metadata = new Map<string, Project>();
	for (const { cwd, project } of entries) {
		if (cwd && project) metadata.set(cwd, project);
	}
	const groups = new Map<string, ProjectGroup>();
	const checkouts = new Map<string, Checkout>();
	// First insertion orders both levels by their newest session.
	const newest = [...entries].sort((a, b) => b.updated - a.updated || a.key.localeCompare(b.key));
	for (const entry of newest) {
		const cwd = entry.cwd.trim() ? entry.cwd : '';
		const project = cwd ? entry.project ?? metadata.get(cwd) : undefined;
		const root = project?.root || cwd.replace(/\/+$/, '') || cwd;
		const common = project?.git_common_dir;
		const key = projectKey(project, cwd) ?? 'cwd:';
		let group = groups.get(key);
		if (!group) {
			const name = project?.name || root.split('/').pop() || root || 'No directory';
			group = { key, name, root, count: 0, checkouts: [] };
			groups.set(key, group);
		}
		group.count++;
		const worktree = common ? project?.worktree : undefined;
		const branch = common ? project?.branch || 'Detached HEAD' : undefined;
		const checkoutKey = JSON.stringify([key, worktree, branch]);
		let checkout = checkouts.get(checkoutKey);
		if (!checkout) {
			checkout = { key: checkoutKey, worktree, branch, entries: [] };
			checkouts.set(checkoutKey, checkout);
			group.checkouts.push(checkout);
		}
		checkout.entries.push(entry);
	}
	return [...groups.values()];
}

export function searchHref(href: string, query: string, snippet: SnippetPart[]): string {
	const q = query.trim();
	if (!q) return href;
	const match = JSON.stringify(snippet.filter((part) => part.hit).map((part) => part.text));
	return `${href}${href.includes('?') ? '&' : '?'}${new URLSearchParams({ q, match })}`;
}

const STORAGE_KEY = 'sb_session_list';
const PREFERENCE_VERSION = 2;
type StorageAccess = Pick<Storage, 'getItem' | 'setItem'>;
export interface ListPreferences {
	view: 'projects' | 'recent';
	collapsed: Set<string>;
}

export function readPreferences(storage?: StorageAccess): ListPreferences {
	try {
		const value = JSON.parse((storage ?? localStorage).getItem(STORAGE_KEY) ?? 'null');
		return {
			// Old defaults favored grouping. Start existing browsers in chronological order too.
			view: value?.version === PREFERENCE_VERSION && value?.view === 'projects' ? 'projects' : 'recent',
			collapsed: new Set(Array.isArray(value?.collapsed)
				? value.collapsed.filter((key: unknown) => typeof key === 'string' && key.length > 0)
				: [])
		};
	} catch {
		return { view: 'recent', collapsed: new Set() };
	}
}

export function savePreferences({ view, collapsed }: ListPreferences, storage?: StorageAccess) {
	try {
		(storage ?? localStorage).setItem(STORAGE_KEY, JSON.stringify({ version: PREFERENCE_VERSION, view, collapsed: [...collapsed] }));
	} catch {
		// The controls still work in memory when storage is unavailable or full.
	}
}

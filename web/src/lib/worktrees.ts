import type { Project } from './api.svelte.js';
import type { Entry } from './sessions.js';

/** Repository facts from `GET /api/worktrees`. */
export interface WorktreeTarget {
	project: Project;
	/** Directory that holds new worktrees of this repository. */
	dir: string;
}

export interface CreatedWorktree {
	path: string;
	branch: string;
	base: string;
}

/** A default branch name, for example `agent/k3x9a`. */
export function suggestBranch(random = Math.random): string {
	return `agent/${random().toString(36).slice(2, 7).padEnd(5, '0')}`;
}

/** Same rule as the server: one directory per branch, `/` becomes `-`. */
export function worktreePath(dir: string, branch: string): string {
	return `${dir.replace(/\/+$/, '')}/${branch.trim().replaceAll('/', '-')}`;
}

export function removeCommand(path: string): string {
	// Same quoting as `shellQuote` in session-actions.ts. Tests import this file without a bundler.
	return `git worktree remove '${path.replaceAll("'", "'\\''")}'`;
}

/** Live Switchboard runs in the checkout `worktree`, other than the entry `exclude`. */
export function runsInCheckout(entries: readonly Entry[] | undefined, worktree?: string, exclude?: string): Entry[] {
	if (!worktree) return [];
	return (entries ?? []).filter((entry) =>
		entry.key !== exclude && entry.run?.state === 'running' && entry.project?.worktree === worktree
	);
}

/** The Switchboard-created worktree that holds `project`, if any. */
export function createdWorktree(worktrees: readonly string[], project?: Project): string | undefined {
	const path = project?.worktree;
	return path && worktrees.includes(path) ? path : undefined;
}

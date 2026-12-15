import type { ModelInfo, Run, RunState, Session } from './api.svelte.js';

export const STATUS = {
	running: 'Live',
	done: 'Done',
	error: 'Failed',
	stopped: 'Stopped',
	idle: 'Idle'
};
export type Status = RunState | 'idle';

export interface Entry extends Session {
	key: string;
	href: string;
	status: Status;
	run?: Run;
}

export function sessionKey(session: Session) {
	return `${session.agent}:${session.id}`;
}

/** Keep the model and its effort together. A newer transcript can supersede a finished run. */
export function modelSettings(session?: Session, run?: Run): ModelInfo {
	if (run?.model && (run.state === 'running' || !session?.model || run.started >= session.updated)) {
		// Init events can name the model before the transcript records its effort.
		const sameTurn = session?.model === run.model && session.updated > run.started;
		return { model: run.model, effort: run.effort ?? (sameTurn ? session.effort : undefined) };
	}
	return { model: session?.model, effort: session?.effort };
}

export function savedEntry(session: Session, run?: Run): Entry {
	return {
		...session,
		...modelSettings(session, run),
		project: session.project ?? run?.project,
		key: sessionKey(session),
		href: `/chat?agent=${session.agent}&id=${encodeURIComponent(session.id)}`,
		updated: Math.max(session.updated, run?.started ?? 0),
		status: run?.state ?? 'idle',
		run
	};
}

export function sessionList(sessions: Session[], runs: Run[]): Entry[] {
	// /runs is newest first. An older failure must not mask a successful retry.
	const latest = new Map<string, Run>();
	for (const run of runs) {
		const key = run.session_id ? `${run.agent}:${run.session_id}` : `run:${run.id}`;
		if (!latest.has(key)) latest.set(key, run);
	}
	const entries = sessions.map((session) => {
		const key = sessionKey(session);
		const entry = savedEntry(session, latest.get(key));
		latest.delete(key);
		return entry;
	});
	// A new run can be live or fail before the transcript exists on disk.
	for (const [key, run] of latest) {
		entries.push({
			key,
			...modelSettings(undefined, run),
			agent: run.agent,
			id: run.session_id ?? '',
			title: run.prompt || 'New session',
			cwd: run.cwd,
			project: run.project,
			updated: run.started,
			href: `/chat?run=${run.id}`,
			status: run.state,
			run
		});
	}
	return entries.sort((a, b) => b.updated - a.updated);
}

export function runKey(run: Run) {
	return `${run.started}:${run.id}`;
}

import assert from 'node:assert/strict';
import test from 'node:test';
import { sessionList } from '../src/lib/sessions.ts';

const session = { agent: 'codex', id: 'a/b', title: 'Tests', cwd: '/app', updated: 1 };
const run = {
	id: 3, agent: session.agent, session_id: session.id, prompt: 'Run tests',
	cwd: session.cwd, state: 'running', started: 4, base: 0
};

test('only the latest run determines status, scoped to both session ID and agent', () => {
	const [active, idle] = sessionList(
		[{ ...session, agent: 'agy', updated: 2 }, session],
		[run, { ...run, id: 2, started: 2, state: 'error' }]
	);
	assert.equal(active.status, 'running');
	assert.equal(active.href, '/chat?agent=codex&id=a%2Fb');
	assert.equal(active.run.id, run.id);
	assert.equal(idle.key, 'agy:a/b');
	assert.equal(idle.status, 'idle');
});

test('the homepage list is newest-first across agents, projects and unsaved runs', () => {
	const entries = sessionList([
		{ ...session, id: 'old', cwd: '/one', updated: 10 },
		{ ...session, agent: 'claude', id: 'new', cwd: '/two', updated: 40 },
		{ ...session, agent: 'agy', id: 'middle', cwd: '/three', updated: 20 },
		{ ...session, id: 'resumed', cwd: '/one', updated: 5 }
	], [
		{ ...run, id: 5, session_id: 'resumed', started: 50 },
		{ ...run, id: 4, session_id: null, started: 30 }
	]);
	assert.deepEqual(entries.map((entry) => entry.key), [
		'codex:resumed', 'claude:new', 'run:4', 'agy:middle', 'codex:old'
	]);
	assert.deepEqual(entries.map((entry) => entry.updated), [50, 40, 30, 20, 10]);
});

test('runs with no session ID stay distinct and can be opened before a transcript exists', () => {
	const entries = sessionList([], [
		{ ...run, session_id: null },
		{ ...run, session_id: null, id: 2, started: 2, state: 'error' }
	]);
	assert.deepEqual(entries.map((item) => item.href), ['/chat?run=3', '/chat?run=2']);
	assert.equal(entries[1].status, 'error');
});

test('the session replaces a run-only row without changing its pin key', () => {
	const pending = sessionList([], [run]);
	const saved = sessionList([session], [{ ...run, state: 'done' }]);
	assert.equal(pending[0].href, '/chat?run=3');
	assert.equal(saved.length, 1);
	assert.equal(saved[0].key, pending[0].key);
	assert.equal(saved[0].status, 'done');
});

test('new runs retain repository metadata before a transcript exists', () => {
	const project = { root: '/repo', name: 'repo', git_common_dir: '/repo/.git', worktree: '/feature', branch: 'feature' };
	const pending = sessionList([], [{ ...run, session_id: null, project }]);
	assert.deepEqual(pending[0].project, project);
	const saved = sessionList([session], [{ ...run, project }]);
	assert.deepEqual(saved[0].project, project);
});

test('live model settings supersede the previous turn without inheriting its effort', () => {
	const previous = { ...session, model: 'older', effort: 'high' };
	const [active] = sessionList([previous], [{ ...run, model: 'current' }]);
	assert.equal(active.model, 'current');
	assert.equal(active.effort, undefined);
	const [pending] = sessionList([], [{ ...run, session_id: null, model: 'new', effort: 'low' }]);
	assert.equal(pending.model, 'new');
	assert.equal(pending.effort, 'low');
});

test('a newer saved turn supersedes finished run settings and supplies missing live metadata', () => {
	const saved = { ...session, updated: 10, model: 'saved', effort: 'medium' };
	for (const info of [run, { ...run, state: 'done', model: 'old', effort: 'low' }]) {
		const [entry] = sessionList([saved], [info]);
		assert.equal(entry.model, 'saved');
		assert.equal(entry.effort, 'medium');
	}
});

test('only supplement an incomplete live model with effort from a matching fresh transcript', () => {
	const active = { ...run, model: 'same-model' };
	const saved = { ...session, model: 'same-model', effort: 'low' };
	assert.equal(sessionList([saved], [active])[0].effort, undefined);
	const fresh = { ...saved, updated: run.started + 1 };
	assert.equal(sessionList([fresh], [active])[0].effort, 'low');
	assert.equal(sessionList([fresh], [{ ...active, model: 'other' }])[0].effort, undefined);
	assert.equal(sessionList([fresh], [{ ...active, effort: 'high' }])[0].effort, 'high');
});

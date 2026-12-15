import assert from 'node:assert/strict';
import test from 'node:test';
import { createdWorktree, removeCommand, runsInCheckout, suggestBranch, worktreePath } from '../src/lib/worktrees.ts';

const project = (worktree) => ({ root: '/r/app', name: 'app', git_common_dir: '/r/app/.git', worktree });
const entry = (key, worktree, state) => ({
	key, project: project(worktree), run: state ? { state } : undefined
});

test('suggested branch and worktree path follow the server rule', () => {
	assert.equal(suggestBranch(() => 0.5), 'agent/i0000');
	assert.match(suggestBranch(), /^agent\/[0-9a-z]{5}$/);
	assert.equal(worktreePath('/r/app-worktrees/', ' feature/a/b '), '/r/app-worktrees/feature-a-b');
});

test('remove command quotes the path', () => {
	assert.equal(removeCommand("/r/it's here"), "git worktree remove '/r/it'\\''s here'");
});

test('only live runs in the same checkout warn, excluding the current session', () => {
	const entries = [
		entry('a', '/r/app', 'running'),
		entry('b', '/r/app', 'done'),
		entry('c', '/r/app-worktrees/x', 'running'),
		entry('d', '/r/app', undefined),
		entry('self', '/r/app', 'running')
	];
	assert.deepEqual(runsInCheckout(entries, '/r/app', 'self').map((e) => e.key), ['a']);
	assert.deepEqual(runsInCheckout(entries, '/r/app-worktrees/x').map((e) => e.key), ['c']);
	assert.deepEqual(runsInCheckout(entries, undefined), []);
	assert.deepEqual(runsInCheckout(undefined, '/r/app'), []);
});

test('labels only Switchboard-created worktrees', () => {
	const created = ['/r/app-worktrees/x'];
	assert.equal(createdWorktree(created, project('/r/app-worktrees/x')), '/r/app-worktrees/x');
	assert.equal(createdWorktree(created, project('/r/app')), undefined);
	assert.equal(createdWorktree(created, undefined), undefined);
});

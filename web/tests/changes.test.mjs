import assert from 'node:assert/strict';
import test from 'node:test';
import { commentRef, isTestCommand, latestTestRun, parseDiff } from '../src/lib/changes.ts';

test('parseDiff numbers new-file lines across hunks', () => {
	const diff = [
		'diff --git a/x.rs b/x.rs',
		'--- a/x.rs',
		'+++ b/x.rs',
		'@@ -1,3 +1,3 @@ fn main',
		' keep',
		'-old',
		'+new',
		' tail',
		'@@ -10,2 +10,3 @@',
		' ten',
		'+added',
		'\\ No newline at end of file',
		''
	].join('\n');
	const lines = parseDiff(diff);
	assert.deepEqual(lines.map((l) => l.kind), [
		'meta', 'meta', 'meta', 'hunk', 'context', 'del', 'add', 'context', 'hunk', 'context', 'add', 'meta'
	]);
	assert.deepEqual(lines.map((l) => l.line ?? null), [
		null, null, null, null, 1, null, 2, 3, null, 10, 11, null
	]);
	// Header lines that start with +/- are not counted as changes.
	assert.equal(lines[2].text, '+++ b/x.rs');
});

test('parseDiff keeps markup as plain text and handles empty input', () => {
	assert.deepEqual(parseDiff(''), []);
	const [, line] = parseDiff('@@ -0,0 +1 @@\n+<img src=x onerror=alert(1)>\n');
	assert.equal(line.text, '+<img src=x onerror=alert(1)>');
	assert.equal(line.line, 1);
});

test('commentRef formats file and line references', () => {
	assert.equal(commentRef('src/a.rs', 42), 'src/a.rs:42 — ');
	assert.equal(commentRef('src/a.rs'), 'src/a.rs — ');
});

test('isTestCommand recognizes common test runners only', () => {
	for (const cmd of ['cargo test', 'cd server && cargo test -q', 'npm test', 'npm run test', 'pnpm test',
		'pytest -x', 'python -m pytest', 'go test ./...', "bash -lc 'go test ./...'", 'bundle exec rspec', 'npx vitest run']) {
		assert.ok(isTestCommand(cmd), cmd);
	}
	for (const cmd of ['ls', 'cat test.txt', 'git commit -m "cargo testing"x', 'mytest', 'echo protest']) {
		assert.ok(!isTestCommand(cmd), cmd);
	}
});

test('latestTestRun uses only the run after the last user message', () => {
	const tool = (id, command, output, state = 'done') =>
		({ id, kind: 'tool', text: '', streaming: false, tool: { name: 'Bash', input: { command }, output, state } });
	const user = { id: 'u', kind: 'user', text: 'go', streaming: false };
	const old = tool('t0', 'cargo test', 'ok');
	assert.equal(latestTestRun([old, user]), undefined);
	const blocks = [old, user, tool('t1', 'npm test', 'a\nb\nc\n', 'error'), tool('t2', 'ls', 'x'),
		{ id: 't3', kind: 'tool', text: '', streaming: false, tool: { name: 'shell', input: { command: ['pytest', '-q'] }, output: null, state: 'running' } }];
	assert.deepEqual(latestTestRun(blocks), { command: 'pytest -q', state: 'running', tail: '' });
	assert.deepEqual(latestTestRun(blocks.slice(0, 4), 2), { command: 'npm test', state: 'error', tail: 'b\nc' });
});

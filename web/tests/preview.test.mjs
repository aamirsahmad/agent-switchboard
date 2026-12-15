import assert from 'node:assert/strict';
import test from 'node:test';
import { currentTool, elapsed, lastAnswer, oneLine, toolLine } from '../src/lib/preview.ts';

const tool = { id: 't1', name: 'Bash', summary: 'cargo test' };

test('elapsed time uses m:ss, then h:mm:ss', () => {
	assert.equal(elapsed(0), '0:00');
	assert.equal(elapsed(-5), '0:00');
	assert.equal(elapsed(42.9), '0:42');
	assert.equal(elapsed(725), '12:05');
	assert.equal(elapsed(3723), '1:02:03');
});

test('one line collapses whitespace and truncates by character', () => {
	assert.equal(oneLine('  Fixed\n\n the   bug. '), 'Fixed the bug.');
	assert.equal(oneLine('abcdef', 3), 'abc…');
	assert.equal(oneLine('😀😀😀', 2), '😀😀…');
	assert.equal(oneLine('abc', 3), 'abc');
});

test('current tool shows only for running sessions and prefers the live run', () => {
	const saved = { ...tool, id: 'old', summary: 'stale' };
	assert.equal(currentTool({ status: 'idle', current_tool: saved }), undefined);
	assert.equal(currentTool({ status: 'done', current_tool: saved, run: { current_tool: tool } }), undefined);
	assert.equal(currentTool({ status: 'running', current_tool: saved, run: { current_tool: tool } }), tool);
	assert.equal(currentTool({ status: 'running', current_tool: saved, run: {} }), saved);
	assert.equal(toolLine(tool), 'Bash cargo test');
	assert.equal(toolLine({ ...tool, summary: '' }), 'Bash');
});

test('last answer shows only when the session does not run', () => {
	assert.equal(lastAnswer({ status: 'idle', last_answer: 'Done.\nAll good.' }), 'Done. All good.');
	assert.equal(lastAnswer({ status: 'running', last_answer: 'Done.' }), undefined);
	assert.equal(lastAnswer({ status: 'done' }), undefined);
});

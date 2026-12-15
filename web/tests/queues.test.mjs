import test from 'node:test';
import assert from 'node:assert/strict';
import { queueForChat, queueStatus } from '../src/lib/queues.ts';

const queues = [
	{ id: 1, agent: 'codex', session_id: 'a', run_id: 8, origin_run_id: 4, items: [] },
	{ id: 2, agent: 'claude', session_id: 'a', run_id: 9, origin_run_id: 5, items: [] }
];

test('queues match sessions scoped to their agent', () => {
	assert.equal(queueForChat(queues, undefined, 'codex', 'a')?.id, 1);
	assert.equal(queueForChat(queues, undefined, 'claude', 'a')?.id, 2);
	assert.equal(queueForChat(queues, undefined, 'agy', 'a'), undefined);
});

test('new chats find their queue before a session ID exists', () => {
	assert.equal(queueForChat(queues, undefined, null, null, undefined, 4)?.id, 1);
	assert.equal(queueForChat(queues, undefined, null, null, 9)?.id, 2);
	assert.equal(queueForChat(queues, undefined, null, null), undefined);
});

test('tracking a queue follows changed session IDs after a fork', () => {
	const forked = [{ ...queues[0], session_id: 'forked', run_id: 10 }];
	assert.equal(queueForChat(forked, 1, 'codex', 'a', 8)?.id, 1);
	assert.equal(queueForChat(forked, undefined, 'codex', 'a', 8), undefined);
});

test('reused run numbers cannot attach a queue for a different known session or agent', () => {
	assert.equal(queueForChat(queues, undefined, 'agy', 'a', 8), undefined);
	assert.equal(queueForChat(queues, undefined, 'codex', 'other', 8, 4), undefined);
	assert.equal(queueForChat(queues, 2, 'codex', 'other', 9), undefined);
});

test('restored queues say why they are paused', () => {
	assert.equal(queueStatus({ paused: true, restored: true }), 'Paused after server restart');
	assert.equal(queueStatus({ paused: true }), 'Paused');
	assert.equal(queueStatus({ paused: false }), 'Send in order');
});

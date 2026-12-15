import assert from 'node:assert/strict';
import test from 'node:test';
import { attentionItem, attentionList, isSnoozed, parseSnoozes, snoozeUntil } from '../src/lib/attention.ts';

const run = (state, started = 10, extra = {}) => ({ id: started, state, started, ...extra });
const entry = (key, status, updated, extra = {}) => ({
	key, status, updated, run: status === 'idle' ? undefined : run(status, updated), ...extra
});
const question = { kind: 'question', id: 'toolu_1', name: 'AskUserQuestion', summary: 'Which DB?' };
const none = new Set();

test('categories come only from reported states', () => {
	assert.equal(attentionItem(entry('a', 'done', 5), none).category, 'review');
	assert.equal(attentionItem(entry('a', 'error', 5), none).category, 'failed');
	assert.equal(attentionItem(entry('a', 'idle', 5, { pending: question }), none).category, 'question');
	const approval = { ...question, kind: 'approval', id: 'toolu_2' };
	assert.equal(attentionItem(entry('a', 'running', 5, { run: run('running', 5, { pending: approval }) }), none).category, 'approval');
	// A quiet live or idle session never needs attention by itself.
	assert.equal(attentionItem(entry('a', 'running', 5), none), undefined);
	assert.equal(attentionItem(entry('a', 'idle', 5), none), undefined);
	assert.equal(attentionItem(entry('a', 'stopped', 5), none), undefined);
});

test('review markers dismiss pending items and runs separately', () => {
	const e = entry('a', 'done', 5, { pending: question });
	assert.equal(attentionItem(e, none).key, 'pending:toolu_1');
	const next = attentionItem(e, new Set(['pending:toolu_1']));
	assert.deepEqual([next.category, next.key], ['review', '5:5']);
	assert.equal(attentionItem(e, new Set(['pending:toolu_1', '5:5'])), undefined);
});

test('the list orders by category priority, then recency', () => {
	const list = attentionList([
		entry('review-new', 'done', 9),
		entry('failed', 'error', 2),
		entry('review-old', 'done', 1),
		entry('question', 'idle', 3, { pending: question }),
		entry('approval', 'idle', 4, { pending: { ...question, kind: 'approval', id: 'x' } }),
		entry('archived', 'error', 8)
	], none, {}, 0, (key) => key === 'archived');
	assert.deepEqual(list.map((item) => item.entry.key), ['question', 'approval', 'failed', 'review-new', 'review-old']);
});

test('a snooze ends at its time or on new activity', () => {
	const snooze = { since: 10_000, until: 20_000 };
	assert.equal(isSnoozed(snooze, entry('a', 'done', 9), 15_000), true);
	assert.equal(isSnoozed(snooze, entry('a', 'done', 9), 20_000), false);
	assert.equal(isSnoozed(snooze, entry('a', 'done', 11), 15_000), false);
	assert.equal(isSnoozed(undefined, entry('a', 'done', 9), 15_000), false);
	const list = attentionList([entry('a', 'done', 9), entry('b', 'done', 8)], none, { a: snooze }, 15_000);
	assert.deepEqual(list.map((item) => item.entry.key), ['b']);
});

test('snooze durations', () => {
	const now = new Date(2026, 0, 5, 22, 30).getTime();
	assert.equal(snoozeUntil('hour', now), now + 3_600_000);
	assert.equal(snoozeUntil('four', now), now + 4 * 3_600_000);
	assert.equal(snoozeUntil('tomorrow', now), new Date(2026, 0, 6, 9).getTime());
});

test('stored snoozes drop expired and invalid values', () => {
	const raw = JSON.stringify({ a: { since: 1, until: 50 }, b: { since: 1, until: 5 }, c: { until: 'x' } });
	assert.deepEqual(parseSnoozes(raw, 10), { a: { since: 1, until: 50 } });
	assert.deepEqual(parseSnoozes('not json', 10), {});
	assert.deepEqual(parseSnoozes('[1]', 10), {});
	assert.deepEqual(parseSnoozes(null, 10), {});
});

import assert from 'node:assert/strict';
import test from 'node:test';
import {
	formatExactTokens,
	formatPercent,
	formatTokens,
	hasTokens,
	hasUsage,
	mergeUsage,
	selectUsage,
	summarizeUsage
} from '../src/lib/usage.ts';

test('formatTokens formats small, thousands, and millions compactly', () => {
	assert.equal(formatTokens(0), '0');
	assert.equal(formatTokens(850), '850');
	assert.equal(formatTokens(1000), '1k');
	assert.equal(formatTokens(1250), '1.3k');
	assert.equal(formatTokens(9940), '9.9k');
	assert.equal(formatTokens(9950), '10k');
	assert.equal(formatTokens(128400), '128k');
	assert.equal(formatTokens(200000), '200k');
	assert.equal(formatTokens(999500), '1M');
	assert.equal(formatTokens(1250000), '1.3M');
	assert.equal(formatTokens(12400000), '12M');
});

test('formatExactTokens formats integers with grouping separators', () => {
	assert.equal(formatExactTokens(0), '0');
	assert.equal(formatExactTokens(128450), '128,450');
	assert.equal(formatExactTokens(1000000), '1,000,000');
});

test('formatPercent preserves zero and avoids rounding tiny non-zero usage to 0%', () => {
	assert.equal(formatPercent(0, 200000), '0%');
	assert.equal(formatPercent(500, 200000), '<1%');
	assert.equal(formatPercent(1000, 200000), '1%');
	assert.equal(formatPercent(128000, 200000), '64%');
	assert.equal(formatPercent(220000, 200000), '110%');
	assert.equal(formatPercent(100, 0), '');
});

test('hasTokens and hasUsage distinguish reported zero counts from absent data', () => {
	assert.equal(hasTokens(undefined), false);
	assert.equal(hasTokens({}), false);
	assert.equal(hasTokens({ input: 0 }), true);
	assert.equal(hasUsage(undefined), false);
	assert.equal(hasUsage({}), false);
	assert.equal(hasUsage({ context_window: 200000 }), false);
	assert.equal(hasUsage({ last: { input: 0 } }), true);
	assert.equal(hasUsage({ total: { output: 5 } }), true);
});

test('mergeUsage merges streamed usage fields without dropping previously reported parts', () => {
	const first = mergeUsage(undefined, { last: { input: 1000, cached: 400, output: 50 } });
	const second = mergeUsage(first, {
		total: { input: 5000, cached: 2000, output: 300 },
		context_window: 200000
	});
	assert.deepEqual(second, {
		last: { input: 1000, cached: 400, output: 50 },
		total: { input: 5000, cached: 2000, output: 300 },
		context_window: 200000
	});
	const third = mergeUsage(second, { last: { input: 2000, output: 80 } });
	assert.deepEqual(third, {
		last: { input: 2000, output: 80 },
		total: { input: 5000, cached: 2000, output: 300 },
		context_window: 200000
	});
});

test('selectUsage prefers active run usage over saved session usage', () => {
	const saved = {
		updated: 100,
		usage: { last: { input: 10000, output: 200 }, context_window: 200000 }
	};
	const running = {
		state: 'running',
		started: 120,
		usage: { last: { input: 25000, output: 300 } }
	};
	assert.deepEqual(selectUsage(saved, running), running.usage);
	// Before a live run emits usage (e.g. agy or start of turn), keep saved usage visible.
	assert.deepEqual(selectUsage(saved, { state: 'running', started: 120 }), saved.usage);
	assert.equal(selectUsage(undefined, { state: 'running', started: 120 }), undefined);
});

test('selectUsage keeps Claude finished-run totals and context window while transcript matches last turn', () => {
	const last = { input: 42000, cached: 30000, output: 600 };
	const run = {
		state: 'done',
		started: 100,
		usage: { last, total: { input: 90000, output: 1200 }, context_window: 200000 }
	};
	const sameTurnSaved = { updated: 105, usage: { last: { ...last } } };
	assert.deepEqual(selectUsage(sameTurnSaved, run), run.usage);

	const newerExternalSaved = { updated: 200, usage: { last: { input: 55000, output: 400 } } };
	assert.deepEqual(selectUsage(newerExternalSaved, run), newerExternalSaved.usage);
});

test('selectUsage upgrades finished Codex run to richer saved transcript once updated', () => {
	const run = {
		state: 'done',
		started: 100,
		usage: { total: { input: 80000, cached: 50000, output: 1500 } }
	};
	const staleSaved = {
		updated: 100,
		usage: { last: { input: 20000 }, total: { input: 20000 }, context_window: 258400 }
	};
	assert.deepEqual(selectUsage(staleSaved, run), run.usage);

	const freshSaved = {
		updated: 105,
		usage: {
			last: { input: 45000, cached: 30000, output: 900 },
			total: { input: 80000, cached: 50000, output: 1500 },
			context_window: 258400
		}
	};
	assert.deepEqual(selectUsage(freshSaved, run), freshSaved.usage);
});

test('summarizeUsage builds context meter and tone when last.input and context_window are reported', () => {
	const normal = summarizeUsage({
		last: { input: 100000, cached: 60000, output: 1200 },
		total: { input: 300000, cached: 200000, output: 4500 },
		context_window: 200000
	});
	assert.ok(normal?.context);
	assert.equal(normal.context.percent, 50);
	assert.equal(normal.context.meterPercent, 50);
	assert.equal(normal.context.percentLabel, '50%');
	assert.equal(normal.context.compactRatio, '100k / 200k');
	assert.equal(normal.context.tone, 'normal');
	assert.equal(normal.compactTokens, undefined);
	assert.equal(normal.hasCached, true);

	const warn = summarizeUsage({ last: { input: 165000 }, context_window: 200000 });
	assert.equal(warn?.context?.tone, 'warn');

	const danger = summarizeUsage({ last: { input: 210000 }, context_window: 200000 });
	assert.equal(danger?.context?.tone, 'danger');
	assert.equal(danger?.context?.percentLabel, '105%');
	assert.equal(danger?.context?.meterPercent, 100);
});

test('summarizeUsage omits meter and percentage when context_window is missing or only totals exist', () => {
	const noWindow = summarizeUsage({ last: { input: 42000, cached: 30000, output: 1200 } });
	assert.equal(noWindow?.context, undefined);
	assert.equal(noWindow?.compactTokens, '42k in · 1.2k out');
	assert.equal(noWindow?.hasLast, true);
	assert.equal(noWindow?.hasTotal, false);

	const totalOnly = summarizeUsage({
		total: { input: 50000, cached: 20000, output: 3000 },
		context_window: 200000
	});
	assert.equal(totalOnly?.context, undefined);
	assert.equal(totalOnly?.compactTokens, 'Total 50k in · 3k out');
	assert.equal(totalOnly?.hasLast, false);
	assert.equal(totalOnly?.hasTotal, true);

	assert.equal(summarizeUsage(undefined), undefined);
	assert.equal(summarizeUsage({}), undefined);
	assert.equal(summarizeUsage({ context_window: 200000 }), undefined);
});

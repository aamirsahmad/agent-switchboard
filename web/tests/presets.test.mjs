import assert from 'node:assert/strict';
import test from 'node:test';
import {
	allowedEfforts,
	applyPreset,
	buildPreset,
	effortLabel,
	findProjectForCwd,
	isEffort,
	matchesPreset,
	presetSummary
} from '../src/lib/presets.ts';

test('allowedEfforts and isEffort enforce per-agent effort lists', () => {
	assert.deepEqual(allowedEfforts('claude'), ['low', 'medium', 'high', 'xhigh', 'max']);
	assert.deepEqual(allowedEfforts('codex'), ['none', 'minimal', 'low', 'medium', 'high', 'xhigh', 'max']);
	assert.deepEqual(allowedEfforts('agy'), ['none', 'low', 'medium', 'high', 'xhigh', 'max']);
	assert.deepEqual(allowedEfforts(null), []);

	assert.ok(isEffort('minimal', 'codex'));
	assert.ok(!isEffort('minimal', 'claude'));
	assert.ok(!isEffort('minimal', 'agy'));
	assert.ok(isEffort('none', 'agy'));
	assert.ok(!isEffort('none', 'claude'));
	assert.ok(!isEffort('turbo'));
});

test('effortLabel formats default and named levels', () => {
	assert.equal(effortLabel(''), 'Default effort');
	assert.equal(effortLabel(undefined), 'Default effort');
	assert.equal(effortLabel('none'), 'No effort');
	assert.equal(effortLabel('low'), 'Low effort');
	assert.equal(effortLabel('xhigh'), 'Extra high effort');
});

test('buildPreset trims, validates, and omits default model/effort', () => {
	assert.deepEqual(
		buildPreset('  Quick fix  ', { mode: 'edit', model: ' gpt-5.4-mini ', effort: 'low' }),
		{ name: 'Quick fix', mode: 'edit', model: 'gpt-5.4-mini', effort: 'low' }
	);
	assert.deepEqual(
		buildPreset('Default edit', { mode: 'edit', model: '  ', effort: '' }),
		{ name: 'Default edit', mode: 'edit' }
	);
	assert.equal(buildPreset('   ', { mode: 'edit', model: '', effort: '' }), null);
	assert.equal(buildPreset('x'.repeat(65), { mode: 'edit', model: '', effort: '' }), null);
	assert.equal(buildPreset('bad\nname', { mode: 'edit', model: '', effort: '' }), null);
	assert.equal(buildPreset('Bad model', { mode: 'edit', model: 'a b', effort: '' }), null);
	assert.equal(buildPreset('Bad effort', { mode: 'edit', model: '', effort: 'turbo' }), null);
});

test('applyPreset fills mode, model, effort and drops unsupported effort per agent', () => {
	const deep = { name: 'Deep review', mode: 'read', model: 'opus', effort: 'high' };
	assert.deepEqual(applyPreset(deep, 'claude'), {
		changes: { mode: 'read', model: 'opus', effort: 'high' },
		unsupportedEffort: undefined
	});

	const minimal = { name: 'Minimal codex', mode: 'edit', effort: 'minimal' };
	assert.deepEqual(applyPreset(minimal, 'codex'), {
		changes: { mode: 'edit', model: '', effort: 'minimal' },
		unsupportedEffort: undefined
	});
	assert.deepEqual(applyPreset(minimal, 'claude'), {
		changes: { mode: 'edit', model: '', effort: '' },
		unsupportedEffort: 'minimal'
	});

	const modelOnly = { name: 'Sonnet only', model: 'sonnet' };
	assert.deepEqual(applyPreset(modelOnly, 'claude'), {
		changes: { model: 'sonnet', effort: '' },
		unsupportedEffort: undefined
	});
});

test('matchesPreset and presetSummary reflect current selection', () => {
	const preset = { name: 'Deep review', mode: 'read', model: 'opus', effort: 'high' };
	assert.ok(matchesPreset(preset, { mode: 'read', model: ' opus ', effort: 'high' }));
	assert.ok(!matchesPreset(preset, { mode: 'edit', model: 'opus', effort: 'high' }));
	assert.ok(!matchesPreset(preset, { mode: 'read', model: 'opus', effort: 'low' }));
	assert.equal(presetSummary(preset), 'Read only · opus · High effort');
	assert.equal(presetSummary({ name: 'Plain' }), 'Default');
});

test('findProjectForCwd matches exact, trailing-slash, tilde, and worktree paths', () => {
	const project = {
		name: 'app',
		root: '/Users/alice/dev/app',
		worktree: '/Users/alice/dev/app-wt',
		git_common_dir: '/Users/alice/dev/app/.git'
	};
	const entries = [{ cwd: '/Users/alice/dev/app-wt/sub', project }];
	assert.equal(findProjectForCwd(entries, '/Users/alice/dev/app-wt/sub/'), project);
	assert.equal(findProjectForCwd(entries, '~/dev/app-wt/sub'), project);
	assert.equal(findProjectForCwd(entries, '~/dev/app-wt'), project);
	assert.equal(findProjectForCwd(entries, '~/dev/other'), undefined);
	assert.equal(findProjectForCwd(entries, '   '), undefined);
});

import assert from 'node:assert/strict';
import test from 'node:test';
import { buildHandoff, handoffFilename } from '../src/lib/handoff.ts';

const user = (id, text) => ({ id, kind: 'user', text, streaming: false });
const say = (id, text) => ({ id, kind: 'text', text, streaming: false });
const shell = (id, command, output, state = 'done') => ({
	id, kind: 'tool', text: '', streaming: false, tool: { name: 'Bash', input: { command }, output, state }
});

function section(markdown, heading) {
	const start = markdown.indexOf(`## ${heading}\n`);
	assert.ok(start >= 0, `missing section ${heading}`);
	const rest = markdown.slice(start + heading.length + 4);
	const end = rest.search(/^## /m);
	return end < 0 ? rest : rest.slice(0, end);
}

test('buildHandoff assembles every section from the evidence', () => {
	const md = buildHandoff({
		agent: 'claude',
		sessionId: 'abc-123',
		cwd: '/Users/me/dev/app',
		title: 'Fix   login',
		model: { model: 'claude-opus', effort: 'high' },
		project: { root: '/Users/me/dev/app', name: 'app', branch: 'feature/login', worktree: 'login' },
		blocks: [
			user('1', 'Fix the login bug'),
			shell('2', 'cargo test', 'old run', 'error'),
			say('3', 'First answer'),
			user('4', 'Also add\na test'),
			shell('5', 'npm test', 'a\nb\nok 3 passed'),
			say('6', 'Done: login fixed and tested.')
		],
		changes: {
			git: true,
			root: '/Users/me/dev/app',
			truncated: false,
			files: [
				{ path: 'src/login.ts', status: 'modified' },
				{ path: 'src/new.ts', status: 'renamed', from: 'src/old.ts' }
			]
		}
	});
	assert.ok(md.startsWith('# Handoff: Fix login\n'));
	const goal = section(md, 'Goal');
	assert.match(goal, /> Fix the login bug/);
	assert.match(goal, /Follow-ups:\n\n- Also add a test/);
	assert.match(section(md, 'Decisions'), /### Latest agent summary\n\n> Done: login fixed and tested\./);
	const files = section(md, 'Changed files');
	assert.match(files, /- modified: `src\/login.ts`/);
	assert.match(files, /- renamed: `src\/new.ts` \(from `src\/old.ts`\)/);
	const tests = section(md, 'Test results');
	assert.match(tests, /from the transcript\): \*\*succeeded\*\*/);
	assert.match(tests, /\$ npm test/);
	assert.match(tests, /ok 3 passed/);
	assert.doesNotMatch(tests, /cargo test/);
	assert.match(section(md, 'Remaining work'), /_Add the work/);
	const context = section(md, 'Context');
	assert.match(context, /- Agent: Claude Code/);
	assert.match(context, /- Model: claude-opus \(effort: high\)/);
	assert.match(context, /- Branch: `feature\/login`/);
	assert.match(context, /- Worktree: `login`/);
	assert.match(context, /- Session ID: `abc-123`/);
	assert.match(context, /- Resume: `cd -- '\/Users\/me\/dev\/app' && claude --resume 'abc-123'`/);
});

test('buildHandoff marks missing evidence explicitly', () => {
	const md = buildHandoff({ agent: null, sessionId: null, cwd: '', model: {}, blocks: [] });
	assert.ok(md.startsWith('# Handoff\n'));
	assert.match(section(md, 'Goal'), /No user prompt found/);
	assert.match(section(md, 'Decisions'), /No agent message found/);
	assert.match(section(md, 'Changed files'), /the session is not saved yet/);
	assert.match(section(md, 'Test results'), /No test run found/);
	const context = section(md, 'Context');
	assert.match(context, /- Agent: _Unknown_/);
	assert.match(context, /- Model: _Not reported_/);
	assert.match(context, /- Repository: _No Git project information_/);
	assert.match(context, /- Resume: _No session ID yet_/);

	const base = { agent: 'codex', sessionId: 'x1', cwd: 'relative', model: {}, blocks: [] };
	assert.match(buildHandoff({ ...base, changes: { git: false, files: [], truncated: false } }), /No Git repository/);
	assert.match(buildHandoff({ ...base, changes: { git: true, files: [], truncated: false } }), /No uncommitted changes/);
	assert.match(buildHandoff({ ...base, changes: { error: 'timeout' } }), /Could not load changed files: timeout/);
	assert.match(buildHandoff(base), /- Resume: _An absolute working directory is required/);
});

test('buildHandoff truncates long prompts and keeps fences closed', () => {
	const follow = Array.from({ length: 12 }, (_, i) => user(`f${i}`, `follow ${i}`));
	const md = buildHandoff({
		agent: 'agy', sessionId: 's', cwd: '/w', model: {},
		blocks: [user('0', 'x'.repeat(5000)), ...follow, shell('t', 'pytest', 'has ``` inside', 'error')],
		changes: { git: true, files: [{ path: 'a', status: 'added' }], truncated: true }
	});
	assert.match(md, /x{2000} \[…\]/);
	assert.match(md, /_2 earlier follow-ups omitted\._/);
	assert.doesNotMatch(md, /- follow 1\n/);
	assert.match(md, /- follow 11/);
	assert.match(md, /\*\*failed\*\*/);
	assert.match(md, /````\nhas ``` inside\n````/);
	assert.match(md, /The list is incomplete/);
});

test('handoffFilename makes a safe slug', () => {
	assert.equal(handoffFilename('Fix: login / SSO!', 'abc'), 'handoff-fix-login-sso.md');
	assert.equal(handoffFilename('', 'abc'), 'handoff-abc.md');
	assert.equal(handoffFilename(undefined, null), 'handoff-session.md');
});

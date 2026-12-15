import assert from 'node:assert/strict';
import test from 'node:test';
import { editDraft, isModelId, readDraft, readResolvedDraft, sendDraft, switchDraft } from '../src/lib/drafts.ts';

test.beforeEach(() => {
	const items = new Map();
	globalThis.localStorage = {
		getItem: (key) => items.get(key) ?? null,
		setItem: (key, value) => items.set(key, value),
		removeItem: (key) => items.delete(key)
	};
});
test.afterEach(() => {
	delete globalThis.localStorage;
});

test('drafts preserve exact text and mode independently across agents and new sessions', () => {
	localStorage.setItem('mode', 'read');
	let draft = readDraft('codex:a');
	assert.equal(draft.mode, 'read');
	editDraft(draft, { text: '  first\nline  ', mode: 'edit' });
	draft = switchDraft(draft, 'claude:a');
	assert.equal(draft.text, '');
	editDraft(draft, { text: 'other', mode: 'full' });
	draft = switchDraft(draft, 'new-session');
	editDraft(draft, { mode: 'read' });
	draft = switchDraft(draft, 'codex:a');
	assert.equal(draft.text, '  first\nline  ');
	assert.equal(draft.mode, 'edit');
	assert.equal(readDraft('claude:a').text, 'other');
	assert.equal(readDraft('claude:a').mode, 'full');
	localStorage.setItem('mode', 'full');
	assert.equal(readDraft('new-session').mode, 'read');
	assert.equal(readDraft('new-session').text, '');
});

test('malformed records and invalid modes fall back safely and recover on edit', () => {
	localStorage.setItem('mode', 'invalid');
	assert.equal(readDraft('agy:a').mode, 'edit');
	for (const raw of ['{bad', 'null', '{"text":23,"mode":false}']) {
		localStorage.setItem('sb_draft:agy:a', raw);
		const draft = readDraft('agy:a');
		assert.equal(draft.text, '');
		assert.equal(draft.mode, 'edit');
		assert.equal(draft.warning, true);
	}
	localStorage.setItem('sb_draft:agy:a', '{"text":"recover me","mode":"unknown"}');
	const draft = readDraft('agy:a');
	assert.equal(draft.text, 'recover me');
	assert.equal(draft.mode, 'edit');
	editDraft(draft, { mode: 'read' });
	assert.equal(draft.warning, false);
	assert.equal(readDraft('agy:a').mode, 'read');
});

test('blocked storage access warns but does not block editing or sending', async () => {
	Object.defineProperty(globalThis, 'localStorage', {
		configurable: true,
		get() { throw Error('blocked'); }
	});
	const draft = readDraft('new-session');
	assert.equal(draft.warning, true);
	editDraft(draft, { text: '  send me\n', mode: 'read' });
	await sendDraft(draft, async (prompt, mode) => {
		assert.equal(prompt, 'send me');
		assert.equal(mode, 'read');
		return true;
	});
	assert.equal(draft.text, '');
	assert.equal(draft.warning, true);
});

test('quota failures keep edits in memory and leave the send path available', async () => {
	const draft = readDraft('codex:1');
	localStorage.setItem = () => { throw Error('quota'); };
	editDraft(draft, { text: 'unsaved' });
	assert.equal(draft.warning, true);
	await sendDraft(draft, async () => false);
	assert.equal(draft.text, 'unsaved');
	await sendDraft(draft, async () => true);
	assert.equal(draft.text, '');
	assert.equal(draft.warning, true);
});

test('a previously saved prompt does not return if storage fills up during send', async () => {
	const draft = readDraft('new-session');
	editDraft(draft, { text: 'saved' });
	const pending = sendDraft(draft, async () => true);
	localStorage.setItem = () => { throw Error('quota'); };
	await pending;
	assert.equal(draft.warning, true);
	assert.equal(readDraft('new-session').text, '');
});

test('refused and thrown sends retain the draft for retry; success clears only text', async () => {
	const draft = readDraft('new-session');
	editDraft(draft, { text: '  submit  ', mode: 'read' });
	await sendDraft(draft, async () => false);
	assert.equal(draft.text, '  submit  ');
	await assert.rejects(sendDraft(draft, () => { throw Error('offline'); }), /offline/);
	assert.equal(draft.text, '  submit  ');
	assert.equal(readDraft('new-session').text, draft.text);
	const pending = sendDraft(draft, async () => true);
	editDraft(draft, { mode: 'edit' });
	await pending;
	assert.equal(draft.text, '');
	assert.equal(readDraft('new-session').text, '');
	assert.equal(readDraft('new-session').mode, 'edit');
});

test('a successful send preserves later edits, including retyping the same message', async () => {
	for (const next of ['second', 'first']) {
		const draft = readDraft('codex:1');
		editDraft(draft, { text: 'first' });
		const pending = sendDraft(draft, async () => true);
		editDraft(draft, { text: '' });
		editDraft(draft, { text: next, mode: 'read' });
		await pending;
		assert.equal(draft.text, next);
		assert.equal(readDraft('codex:1').text, next);
		assert.equal(readDraft('codex:1').mode, 'read');
	}
});

test('a late completion cannot overwrite another key or a remounted composer', async () => {
	const draft = readDraft('new-session');
	editDraft(draft, { text: 'first' });
	const pending = sendDraft(draft, async () => true);
	const other = switchDraft(draft, 'run:1');
	editDraft(other, { text: 'follow-up' });
	editDraft(readDraft('new-session'), { text: 'next session' });
	await pending;
	assert.equal(readDraft('run:1').text, 'follow-up');
	assert.equal(readDraft('new-session').text, 'next session');
});

test('a run draft migrates with its mode and pending send to the assigned session', async () => {
	const run = readDraft('run:1');
	editDraft(run, { text: 'question', mode: 'read' });
	const pending = sendDraft(run, async () => true);
	const session = switchDraft(run, 'codex:abc');
	assert.equal(localStorage.getItem('sb_draft:run:1'), null);
	assert.equal(readDraft('codex:abc').text, 'question');
	assert.equal(readDraft('codex:abc').mode, 'read');
	await pending;
	assert.equal(session.text, '');
	assert.equal(readDraft('codex:abc').text, '');
	assert.equal(localStorage.getItem('sb_draft:run:1'), null);
});

test('only run-to-session transitions migrate, and empty runs do not erase saved drafts', () => {
	const run = readDraft('run:1');
	editDraft(run, { text: 'one' });
	assert.equal(switchDraft(run, 'new-session').text, '');
	const other = switchDraft(run, 'run:2');
	assert.equal(other.text, '');
	editDraft(readDraft('agy:1'), { text: 'existing', mode: 'full' });
	const session = switchDraft(other, 'agy:1');
	assert.equal(session.text, 'existing');
	assert.equal(session.mode, 'full');
	assert.equal(readDraft('run:1').text, 'one');
});

test('failed migration keeps the old copy until the next successful save', () => {
	const run = readDraft('run:5');
	editDraft(run, { text: 'do not lose', mode: 'read' });
	const save = localStorage.setItem;
	localStorage.setItem = () => { throw Error('quota'); };
	const session = switchDraft(run, 'claude:xyz');
	assert.equal(session.warning, true);
	assert.equal(session.key, 'claude:xyz');
	assert.equal(session.text, 'do not lose');
	assert.equal(readDraft('run:5').text, session.text);
	localStorage.setItem = save;
	editDraft(session, { text: 'recovered' });
	assert.equal(session.warning, false);
	assert.equal(readDraft('claude:xyz').text, 'recovered');
	assert.equal(localStorage.getItem('sb_draft:run:5'), null);
});

test('reopening a resolved run recovers its timestamped alias before composer mount', () => {
	editDraft(readDraft('run:1700000000:4'), { text: 'saved before ID arrived', mode: 'read' });
	const reopened = readResolvedDraft('codex:resolved', 'run:1700000000:4');
	assert.equal(reopened.text, 'saved before ID arrived');
	assert.equal(reopened.mode, 'read');
	assert.equal(reopened.key, 'codex:resolved');
	assert.equal(localStorage.getItem('sb_draft:run:1700000000:4'), null);
	assert.equal(readResolvedDraft('codex:resolved', 'run:1700000010:4').text, reopened.text);
	editDraft(readDraft('run:4'), { text: 'stale old server' });
	assert.equal(readResolvedDraft('codex:resolved', 'run:4').text, reopened.text);
});

test('failed resolved-draft migration retains text in the new composer', () => {
	editDraft(readDraft('run:100:1'), { text: 'keep me' });
	localStorage.setItem = () => { throw Error('quota'); };
	const reopened = readResolvedDraft('codex:new', 'run:100:1');
	assert.equal(reopened.text, 'keep me');
	assert.equal(reopened.warning, true);
	assert.equal(readDraft('run:100:1').text, 'keep me');
});

test('drafts remember the model per session and send it with the prompt', async () => {
	let draft = readDraft('codex:a');
	assert.equal(draft.model, '');
	assert.equal(draft.effort, '');
	editDraft(draft, { text: 'hi', model: 'openai/gpt-5.5' });
	draft = switchDraft(draft, 'claude:b');
	assert.equal(draft.model, '');
	draft = switchDraft(draft, 'codex:a');
	assert.equal(draft.model, 'openai/gpt-5.5');

	const sent = [];
	await sendDraft(draft, async (...args) => (sent.push(args), true));
	assert.deepEqual(sent, [['hi', 'edit', 'openai/gpt-5.5', undefined]]);
	assert.equal(readDraft('codex:a').model, 'openai/gpt-5.5');

	editDraft(draft, { text: 'again', model: '' });
	await sendDraft(draft, async (...args) => (sent.push(args), true));
	assert.deepEqual(sent[1], ['again', 'edit', undefined, undefined]);

	localStorage.setItem('sb_draft:codex:c', JSON.stringify({ text: '', mode: 'edit', model: '$(x)' }));
	assert.equal(readDraft('codex:c').model, '');
});

test('drafts remember reasoning effort per session, migrate it, and ignore invalid values', async () => {
	let draft = readDraft('codex:a');
	editDraft(draft, { text: 'deep check', effort: 'high' });
	draft = switchDraft(draft, 'claude:b');
	assert.equal(draft.effort, '');
	draft = switchDraft(draft, 'codex:a');
	assert.equal(draft.effort, 'high');

	const sent = [];
	await sendDraft(draft, async (...args) => (sent.push(args), true));
	assert.deepEqual(sent, [['deep check', 'edit', undefined, 'high']]);
	assert.equal(readDraft('codex:a').effort, 'high');

	const run = readDraft('run:10');
	editDraft(run, { text: 'follow-up', effort: 'xhigh' });
	const migrated = switchDraft(run, 'codex:migrated');
	assert.equal(migrated.effort, 'xhigh');
	assert.equal(readDraft('codex:migrated').effort, 'xhigh');

	localStorage.setItem('sb_draft:codex:bad', JSON.stringify({ text: '', mode: 'edit', effort: 'turbo' }));
	assert.equal(readDraft('codex:bad').effort, '');
});

test('model IDs are plain argv words', () => {
	for (const ok of ['opus', 'claude-opus-4-5', 'openai/gpt-5.5', 'opus[1m]', 'a:b@c_d']) {
		assert.ok(isModelId(ok), ok);
	}
	for (const bad of ['', '-m', 'gpt 5', 'a;rm', '$(x)', 'a`b', 'a\nb', 'a|b', "a'b", 'a'.repeat(129)]) {
		assert.ok(!isModelId(bad), bad);
	}
});

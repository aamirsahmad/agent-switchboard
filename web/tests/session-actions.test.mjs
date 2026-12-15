import assert from 'node:assert/strict';
import test from 'node:test';
import {
	ARCHIVE_STORAGE_KEY,
	MAX_TAG_LENGTH,
	MAX_TITLE_LENGTH,
	RENAME_STORAGE_KEY,
	TAGS_STORAGE_KEY,
	collectTags,
	copyResumeCommand,
	compareHref,
	comparePane,
	currentChat,
	hasLiveRun,
	isSessionKey,
	matchesSessionQuery,
	matchesTagFilters,
	mergeSearchHits,
	newSessionHref,
	normalizeTag,
	normalizeTitle,
	parseArchived,
	parseCompareTarget,
	parseSearchQuery,
	parseTags,
	parseTitles,
	persistArchived,
	persistTag,
	persistTitle,
	readSessionDefaults,
	resumeCommand,
	saveSessionDefaults,
	shellQuote
} from '../src/lib/session-actions.ts';

const session = { agent: 'codex', id: 'a0-b_1', cwd: "/work/O'Brien & $(echo hi)" };

test('resume commands quote the directory and explicit ID for each agent', () => {
	assert.equal(shellQuote(''), "''");
	assert.equal(shellQuote("a'b'c"), "'a'\\''b'\\''c'");
	assert.throws(() => shellQuote('a\0b'), /null byte/);
	for (const [agent, command] of [
		['claude', 'claude --resume'],
		['codex', 'codex resume'],
		['agy', 'agy --conversation']
	]) {
		assert.equal(
			resumeCommand({ ...session, agent }),
			`cd -- '/work/O'\\''Brien & $(echo hi)' && ${command} 'a0-b_1'`
		);
	}
});

test('resume rejects unknown agents, missing IDs, options, paths and unsafe directories', () => {
	assert.throws(() => resumeCommand({ ...session, agent: 'other' }), /agent/);
	for (const id of [undefined, null, 123, '', '--last', '-x', 'a/b', 'a b', "a'b", 'a;ls', 'a\n']) {
		assert.throws(() => resumeCommand({ ...session, id }), /resume ID/);
	}
	for (const cwd of ['', '~/app', 'relative', '/app\0', '/app\ncmd', '/app\x1b']) {
		assert.throws(() => resumeCommand({ ...session, cwd }), /directory/);
	}
});

test('copy writes only validated commands and reports missing or rejected clipboard access', async () => {
	const writes = [];
	const clipboard = { writeText: async (text) => writes.push(text) };
	await copyResumeCommand(session, clipboard);
	await assert.rejects(copyResumeCommand({ ...session, id: '--last' }, clipboard), /resume ID/);
	assert.deepEqual(writes, [resumeCommand(session)]);
	await assert.rejects(copyResumeCommand(session, undefined), /Clipboard unavailable/);
	await assert.rejects(copyResumeCommand(session, {
		writeText: async () => { throw new Error('denied'); }
	}), /Allow clipboard access/);
});

test('new session links keep the exact agent and directory without injecting query parameters', () => {
	const cwd = "/work/O'Brien + &agent=agy#?%20";
	const url = new URL(newSessionHref('claude', cwd), 'https://example.test');
	assert.equal(url.pathname, '/new');
	assert.deepEqual([...url.searchParams], [['agent', 'claude'], ['cwd', cwd]]);
	assert.throws(() => newSessionHref('unknown', cwd), /agent/);
});

test('blocked storage does not prevent opening or leaving the new session page', (t) => {
	const original = Object.getOwnPropertyDescriptor(globalThis, 'localStorage');
	t.after(() => {
		if (original) Object.defineProperty(globalThis, 'localStorage', original);
		else delete globalThis.localStorage;
	});
	Object.defineProperty(globalThis, 'localStorage', {
		configurable: true,
		get() { throw new Error('blocked'); }
	});
	assert.deepEqual(readSessionDefaults(), { agent: 'claude', cwd: '' });
	assert.doesNotThrow(() => saveSessionDefaults(session));

	const data = new Map();
	Object.defineProperty(globalThis, 'localStorage', {
		configurable: true,
		value: {
			getItem: (key) => data.get(key) ?? null,
			setItem: (key, value) => data.set(key, value)
		}
	});
	saveSessionDefaults(session);
	assert.deepEqual(readSessionDefaults(), { agent: session.agent, cwd: session.cwd });
	data.set('agent', 'unknown');
	assert.deepEqual(readSessionDefaults(), { agent: 'claude', cwd: session.cwd });
	localStorage.setItem = () => { throw new Error('quota'); };
	assert.doesNotThrow(() => saveSessionDefaults(session));
});

test('current chat resolves both run URLs and saved chats across agents', () => {
	const entries = [{ ...session, agent: 'agy' }, { ...session, run: { id: 17 } }];
	const resolve = (path) => currentChat(new URL(path, 'https://example.test'), entries);
	assert.equal(resolve('/chat?run=17'), entries[1]);
	assert.equal(resolve('/chat?agent=codex&id=a0-b_1&q=term'), entries[1]);
	assert.equal(resolve('/chat?agent=agy&id=a0-b_1'), entries[0]);
	assert.equal(resolve('/chat?run=2'), undefined);
	assert.equal(resolve('/chat'), undefined);
	assert.equal(resolve('/new?agent=codex&id=a0-b_1'), undefined);
});

test('the compare view resolves the focused pane as the current chat', () => {
	const entries = [
		{ key: 'agy:a0-b_1', agent: 'agy', id: 'a0-b_1' },
		{ key: 'codex:x9', agent: 'codex', id: 'x9' }
	];
	const resolve = (path) => currentChat(new URL(path, 'https://example.test'), entries);
	assert.equal(resolve('/compare?a=agy:a0-b_1&b=codex:x9'), entries[0]);
	assert.equal(resolve('/compare?a=agy:a0-b_1&b=codex:x9&focus=b'), entries[1]);
	assert.equal(resolve('/compare?a=agy:a0-b_1&b=codex:x9&focus=c'), entries[0]);
	assert.equal(resolve('/compare?b=codex:x9'), undefined);
});

test('compare addresses round-trip pane targets and focus', () => {
	const href = compareHref('claude:abc-1', 'codex:x_9', 'b');
	assert.equal(href, '/compare?a=claude:abc-1&b=codex:x_9&focus=b');
	assert.equal(compareHref('claude:abc-1', 'codex:x_9'), '/compare?a=claude:abc-1&b=codex:x_9');
	const params = new URL(href, 'https://example.test').searchParams;
	assert.deepEqual(parseCompareTarget(params.get('a')), { agent: 'claude', id: 'abc-1' });
	assert.deepEqual(parseCompareTarget(params.get('b')), { agent: 'codex', id: 'x_9' });
	assert.equal(comparePane(params), 'b');
	assert.deepEqual(parseCompareTarget('claude%3Aabc'), undefined);
	assert.deepEqual(parseCompareTarget(new URLSearchParams('a=claude%3Aabc').get('a')), { agent: 'claude', id: 'abc' });
	for (const bad of [null, '', 'claude', 'gpt:abc', 'claude:', 'claude:a b', 'claude:run:1']) {
		assert.equal(parseCompareTarget(bad), undefined);
	}
	assert.throws(() => compareHref('run:1', 'codex:x'));
});

test('the live archive guard checks both agent and session ID, not unrelated runs', () => {
	const run = { agent: 'codex', session_id: 'abc', state: 'running' };
	assert.equal(hasLiveRun('codex:abc', [run]), true);
	assert.equal(hasLiveRun('agy:abc', [run]), false);
	assert.equal(hasLiveRun('codex:def', [run]), false);
	assert.equal(hasLiveRun('codex:abc', [{ ...run, state: 'done' }, { ...run, session_id: null }]), false);
});

test('archive accepts only stable agent keys, both on read and before writing', () => {
	const valid = ['codex:abc_1', 'agy:abc_1', 'claude:123-456'];
	const invalid = [null, 7, '', 'run:1', 'unknown:id', 'codex', 'codex:', 'agy:a:b', 'claude:--last', 'agy:a/b'];
	for (const key of valid) assert.equal(isSessionKey(key), true);
	for (const key of invalid) {
		assert.equal(isSessionKey(key), false);
		assert.throws(() => persistArchived({}, key, true), /session key/);
	}
	assert.deepEqual(parseArchived(JSON.stringify([...invalid, ...valid, ...valid])), valid);
	for (const raw of [null, 'bad json', '{}', 'null']) assert.deepEqual(parseArchived(raw), []);
});

test('archive and restore merge only local metadata, including changes from another tab', () => {
	const data = new Map([['unrelated', 'keep']]);
	const storage = {
		getItem: (key) => data.get(key) ?? null,
		setItem: (key, value) => data.set(key, value)
	};
	assert.deepEqual(persistArchived(storage, 'codex:x', true), ['codex:x']);
	assert.deepEqual(persistArchived(storage, 'codex:x', true), ['codex:x']);
	data.set(ARCHIVE_STORAGE_KEY, '["codex:x","agy:x"]');
	assert.deepEqual(persistArchived(storage, 'codex:x', false), ['agy:x']);
	assert.deepEqual([...data], [['unrelated', 'keep'], [ARCHIVE_STORAGE_KEY, '["agy:x"]']]);
	assert.deepEqual(persistArchived(storage, 'agy:x', false), []);
});

test('archive storage failures do not report a successful change', () => {
	const storage = {
		getItem: () => '["agy:abc"]',
		setItem: () => { throw new Error('quota'); }
	};
	assert.throws(() => persistArchived(storage, 'agy:abc', false), /quota/);
	assert.throws(() => persistArchived(storage, 'codex:abc', true), /quota/);
	assert.deepEqual(parseArchived(storage.getItem()), ['agy:abc']);
});

test('custom titles normalize whitespace, validate session keys, merge across tabs and clear cleanly', () => {
	assert.equal(normalizeTitle('  Fix\nauth\tbug  '), 'Fix auth bug');
	assert.equal(normalizeTitle('   \n\t '), '');
	assert.equal(normalizeTitle('x'.repeat(MAX_TITLE_LENGTH + 20)).length, MAX_TITLE_LENGTH);
	assert.equal(normalizeTitle(null), '');

	const data = new Map([['unrelated', 'keep']]);
	const storage = {
		getItem: (key) => data.get(key) ?? null,
		setItem: (key, value) => data.set(key, value)
	};
	assert.throws(() => persistTitle(storage, 'run:1', 'Nope'), /session key/);
	assert.deepEqual(persistTitle(storage, 'codex:abc', '  Release\nprep '), {
		'codex:abc': 'Release prep'
	});
	// Simulate another tab renaming a different session before clearing this one.
	data.set(RENAME_STORAGE_KEY, JSON.stringify({
		'codex:abc': 'Release prep',
		'claude:def': 'Incident triage',
		'run:9': 'Invalid key',
		'agy:empty': '   '
	}));
	assert.deepEqual(persistTitle(storage, 'codex:abc', '   '), {
		'claude:def': 'Incident triage'
	});
	assert.deepEqual(parseTitles(data.get(RENAME_STORAGE_KEY)), {
		'claude:def': 'Incident triage'
	});
	assert.equal(data.get('unrelated'), 'keep');
	for (const raw of [null, 'bad json', '[]', 'null', '42']) {
		assert.deepEqual(parseTitles(raw), {});
	}

	const failing = {
		getItem: () => JSON.stringify({ 'codex:abc': 'Old' }),
		setItem: () => { throw new Error('quota'); }
	};
	assert.throws(() => persistTitle(failing, 'codex:abc', 'New'), /quota/);
});

test('tags normalize, deduplicate, reject invalid labels and clean up empty keys', () => {
	assert.equal(normalizeTag('  #Review  '), 'review');
	assert.equal(normalizeTag('Deep  Review'), 'deep-review');
	assert.equal(normalizeTag('v2.1/api_fix'), 'v2.1/api_fix');
	for (const bad of ['', '   ', '###', 'a#b', 'a\nb', 'a'.repeat(MAX_TAG_LENGTH + 1), 123, null]) {
		assert.equal(normalizeTag(bad), null);
	}

	const data = new Map();
	const storage = {
		getItem: (key) => data.get(key) ?? null,
		setItem: (key, value) => data.set(key, value)
	};
	assert.throws(() => persistTag(storage, 'run:1', 'review', true), /session key/);
	assert.throws(() => persistTag(storage, 'codex:a1', '###', true), /tag/);
	assert.deepEqual(persistTag(storage, 'codex:a1', '#Review', true), { 'codex:a1': ['review'] });
	assert.deepEqual(persistTag(storage, 'codex:a1', 'review', true), { 'codex:a1': ['review'] });
	assert.deepEqual(persistTag(storage, 'codex:a1', 'incident', true), {
		'codex:a1': ['review', 'incident']
	});

	// Merge with changes from another tab and drop invalid data.
	data.set(TAGS_STORAGE_KEY, JSON.stringify({
		'codex:a1': ['review', 'incident'],
		'agy:b2': ['experiment', '#REVIEW', 'bad#tag'],
		'run:2': ['review']
	}));
	assert.deepEqual(persistTag(storage, 'codex:a1', 'review', false), {
		'codex:a1': ['incident'],
		'agy:b2': ['experiment', 'review']
	});
	assert.deepEqual(persistTag(storage, 'codex:a1', 'incident', false), {
		'agy:b2': ['experiment', 'review']
	});
	assert.deepEqual(collectTags(parseTags(data.get(TAGS_STORAGE_KEY))), ['experiment', 'review']);
	for (const raw of [null, 'bad json', '[]', 'null']) {
		assert.deepEqual(parseTags(raw), {});
	}

	const failing = {
		getItem: () => JSON.stringify({ 'codex:a1': ['review'] }),
		setItem: () => { throw new Error('quota'); }
	};
	assert.throws(() => persistTag(failing, 'codex:a1', 'incident', true), /quota/);
});

test('search query parsing separates #tag filters from text terms safely', () => {
	assert.deepEqual(parseSearchQuery(''), { tags: [], text: '', terms: [] });
	assert.deepEqual(parseSearchQuery('  #Review   #incident  '), {
		tags: ['review', 'incident'],
		text: '',
		terms: []
	});
	assert.deepEqual(parseSearchQuery('#review Fix C# #'), {
		tags: ['review'],
		text: 'Fix C# #',
		terms: ['fix', 'c#', '#']
	});
	assert.equal(matchesTagFilters(['review', 'incident'], ['rev']), true);
	assert.equal(matchesTagFilters(['review', 'incident'], ['review', 'inc']), true);
	assert.equal(matchesTagFilters(['debug'], ['bug']), false);
	assert.equal(matchesTagFilters(['review'], ['review', 'incident']), false);
});

test('palette matching matches custom names, tags and #tag filters', () => {
	const entry = {
		key: 'codex:a1',
		title: 'Initial prompt about #review',
		cwd: '/work/app',
		agent: 'codex',
		model: 'gpt-5',
		effort: 'high'
	};
	// #review requires the tag; literal "#review" in the title does not satisfy #tag.
	assert.equal(matchesSessionQuery(entry, '#review', undefined, []), false);
	assert.equal(matchesSessionQuery(entry, '#review', undefined, ['review']), true);
	assert.equal(matchesSessionQuery(entry, '#rev deploy', 'Deploy checklist', ['review']), true);
	assert.equal(matchesSessionQuery(entry, '#rev deploy', 'Other name', ['review']), false);
	// Plain text search matches custom name and tag names too.
	assert.equal(matchesSessionQuery(entry, 'checklist', 'Deploy checklist', []), true);
	assert.equal(matchesSessionQuery(entry, 'incident', undefined, ['incident']), true);
	assert.equal(matchesSessionQuery(entry, 'incident checklist', 'Deploy checklist', ['incident']), true);
});

test('session-list search merges local custom-name and tag hits with server hits without duplicates', () => {
	const a = { key: 'codex:a', title: 'Old derived title' };
	const b = { key: 'claude:b', title: 'Fix login' };
	const c = { key: 'agy:c', title: 'Unrelated' };
	const titles = { 'codex:a': 'Deploy checklist' };
	const tags = { 'claude:b': ['incident'] };
	const getTitle = (key) => titles[key];
	const getTags = (key) => tags[key] ?? [];

	// Matches custom title even when server returned nothing.
	assert.deepEqual(
		mergeSearchHits([a, b, c], [], parseSearchQuery('deploy'), getTitle, getTags),
		[{ entry: a, snippet: [] }]
	);

	// Deduplicates and preserves server snippet when both local metadata and server matched.
	const snippet = [{ text: 'incident', hit: true }];
	assert.deepEqual(
		mergeSearchHits(
			[a, b, c],
			[{ entry: c, snippet: [{ text: 'inc', hit: true }] }, { entry: b, snippet }],
			parseSearchQuery('incident'),
			getTitle,
			getTags
		),
		[
			{ entry: b, snippet },
			{ entry: c, snippet: [{ text: 'inc', hit: true }] }
		]
	);

	// Multi-term query combining a tag and derived title matches locally.
	assert.deepEqual(
		mergeSearchHits([a, b, c], [], parseSearchQuery('incident login'), getTitle, getTags),
		[{ entry: b, snippet: [] }]
	);
});

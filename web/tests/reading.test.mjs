import test from 'node:test';
import assert from 'node:assert/strict';
import { marker, markerIndex, firstUnread, migrateReading, readReading, saveReading } from '../src/lib/reading.ts';
import { searchTerms, searchTranscript } from '../src/lib/transcript-search.ts';

const block = (id, text, kind = 'text') => ({ id, text, kind, streaming: false });

test('read markers find unseen responses and partial streaming blocks', () => {
	const a = block('a', 'first');
	assert.equal(firstUnread([a, block('u', 'question', 'user'), block('b', 'answer')], marker(a)), 2);
	assert.equal(firstUnread([block('a', 'first plus more')], marker(a)), 0);
	assert.equal(firstUnread([a]), -1);
	assert.equal(firstUnread([a], marker(a)), -1);
	assert.equal(markerIndex([block('disk-id', 'first')], marker(a)), 0);
});

test('live markers recognize just the previously read prefix after disk IDs change', () => {
	const live = { ...block('r2:item', 'partial reply'), streaming: true };
	const disk = [
		block('wrong-kind', 'partial reply', 'user'),
		block('different', 'partial retry'),
		block('disk', 'partial reply continued'),
		block('next', 'another response')
	];
	const read = marker(live, [live]);
	assert.equal(markerIndex(disk, read), 2);
	assert.equal(firstUnread(disk, read), 2);
	assert.equal(firstUnread(disk, marker(live)), 2);
	assert.equal(markerIndex(disk.slice(0, 2), read), -1);
	const empty = block('empty', '');
	const placeholder = marker(empty, [live, empty]);
	assert.equal(markerIndex(disk, placeholder), -1);
	assert.equal(markerIndex([...disk, block('empty-disk', '')], placeholder), disk.length);
	assert.equal(JSON.stringify(read).includes(live.text), false);
});

test('duplicate replies retain their occurrence through ID replacement and index shifts', () => {
	const live = [block('a', 'OK'), block('b', 'next'), block('c', 'OK')];
	const disk = [
		block('prompt', 'question', 'user'), block('d1', 'OK'), block('d2', 'next'),
		block('d3', 'OK'), block('d4', 'unread'), block('d5', 'OK')
	];
	assert.equal(firstUnread(disk, marker(live[0], live)), 2);
	assert.equal(firstUnread(disk, marker(live[2], live)), 4);
	assert.equal(markerIndex(disk, marker(live[0])), 1);
	assert.equal(markerIndex(disk, marker(block('d5', 'OK'), live)), 5);
	disk[3].text = 'OK, continuing';
	assert.equal(firstUnread(disk, marker(live[2], live)), 3);
});

function readingStorage(t) {
	const store = new Map();
	const original = Object.getOwnPropertyDescriptor(globalThis, 'localStorage');
	t.after(() => {
		if (original) Object.defineProperty(globalThis, 'localStorage', original);
		else delete globalThis.localStorage;
	});
	Object.defineProperty(globalThis, 'localStorage', {
		configurable: true,
		value: {
			getItem: key => store.get(key) ?? null,
			setItem: (key, value) => store.set(key, value),
			removeItem: key => store.delete(key)
		}
	});
	return store;
}

test('reading state survives malformed or unavailable storage', t => {
	const store = readingStorage(t);
	const data = { anchor: 'a', atEnd: false, expanded: { tool: true }, read: marker(block('a', 'first')) };
	assert.equal(saveReading('codex:a', data), true);
	assert.equal(readReading('codex:a').read.id, 'a');
	assert.equal(readReading('claude:a').anchor, undefined);
	store.set('sb_reading:codex:a', '{bad');
	assert.deepEqual(readReading('codex:a'), { expanded: {} });
	Object.defineProperty(globalThis, 'localStorage', { get() { throw Error('blocked'); } });
	assert.deepEqual(readReading('codex:a'), { expanded: {} });
	assert.equal(saveReading('codex:a', data), false);
	assert.deepEqual(migrateReading('run:123:1', 'codex:a', data), data);
});

test('anchor and read markers round-trip independently, including older saved markers', t => {
	const store = readingStorage(t);
	const blocks = [block('a', 'reply'), block('b', 'reply')];
	const anchorMarker = marker(blocks[1], blocks);
	const { id, signature, length } = marker(blocks[0]);
	const read = { id, signature, length };
	saveReading('codex:a', { anchorMarker, read, expanded: {} });
	const restored = readReading('codex:a');
	assert.deepEqual(restored.anchorMarker, anchorMarker);
	assert.deepEqual(restored.read, read);
	assert.equal(markerIndex([block('x', 'reply'), block('y', 'reply')], restored.anchorMarker), 1);
	store.set('sb_reading:codex:a', JSON.stringify({
		anchorMarker: { ...anchorMarker, length: -1 }, read: { ...read, index: -1, occurrence: 0.5 }
	}));
	assert.equal(readReading('codex:a').anchorMarker, undefined);
	assert.deepEqual(readReading('codex:a').read, read);
});

test('unresolved and unscoped run keys never load or persist reading state', t => {
	const store = readingStorage(t);
	store.set('sb_reading:run:1', '{"anchor":"unrelated"}');
	for (const key of [undefined, 'run:1']) {
		assert.deepEqual(readReading(key), { expanded: {} });
		assert.equal(saveReading(key, { anchor: 'new', expanded: {} }), false);
	}
	assert.equal(store.size, 1);
	assert.equal(store.get('sb_reading:run:1'), '{"anchor":"unrelated"}');
});

test('empty source loads destination, and scoped run state migrates to an empty session', t => {
	const store = readingStorage(t);
	const run = 'run:123:1';
	const source = { anchor: 'live', offset: -24, read: marker(block('a', 'seen')), expanded: { a: true } };
	saveReading(run, source);
	const loaded = migrateReading(undefined, run, { expanded: {} });
	assert.deepEqual(loaded, readReading(run));
	assert.equal(loaded.anchor, 'live');
	const migrated = migrateReading(run, 'codex:a', loaded);
	assert.deepEqual(readReading('codex:a'), loaded);
	assert.deepEqual(migrated, loaded);
	assert.equal(store.has(`sb_reading:${run}`), false);
	assert.deepEqual(migrateReading('codex:a', 'codex:a', migrated), loaded);
	assert.equal(store.has('sb_reading:codex:a'), true);
});

test('source position wins when present; expansion-only changes do not erase session history', t => {
	readingStorage(t);
	const session = 'codex:a';
	saveReading(session, { anchor: 'saved', expanded: { old: true, shared: true } });
	const expanded = migrateReading('run:123:1', session, { atEnd: true, expanded: { shared: false } });
	assert.equal(expanded.anchor, 'saved');
	assert.deepEqual(expanded.expanded, { old: true, shared: false });
	const source = { anchor: 'live', offset: -9, expanded: {} };
	const merged = migrateReading('run:456:2', session, source);
	assert.equal(merged.anchor, 'live');
	assert.equal(readReading(session).offset, -9);
	assert.deepEqual(merged.expanded, expanded.expanded);
});

test('a failed migration keeps the old alias; failed cleanup leaves the destination usable', t => {
	const store = readingStorage(t);
	const run = 'run:123:1';
	const source = { anchor: 'live', expanded: {} };
	saveReading(run, source);
	const write = localStorage.setItem;
	localStorage.setItem = () => { throw Error('full'); };
	assert.deepEqual(migrateReading(run, 'codex:a', source), source);
	assert.equal(readReading(run).anchor, 'live');
	assert.equal(store.has('sb_reading:codex:a'), false);
	localStorage.setItem = write;
	localStorage.removeItem = () => { throw Error('blocked'); };
	assert.deepEqual(migrateReading(run, 'codex:a', source), source);
	assert.equal(readReading('codex:a').anchor, 'live');
});

test('transcript search locates phrase, prefix, typo, reasoning and tool input matches safely', () => {
	const blocks = [
		block('first', 'A rate limit occurred.'),
		block('thought', 'Kubernetes rollout', 'reasoning'),
		{ ...block('tool', '', 'tool'), tool: { name: 'shell', input: 'rg "<unsafe>"', output: 'unindexed output' } }
	];
	assert.equal(searchTranscript(blocks, '"rate limit"')[0].id, 'first');
	assert.equal(searchTranscript(blocks, 'kube')[0].id, 'thought');
	assert.equal(searchTranscript(blocks, 'kubernetas')[0].id, 'thought');
	assert.equal(searchTranscript(blocks, 'unsafe')[0].id, 'tool');
	assert.deepEqual(searchTranscript(blocks, 'unindexed'), []);
	assert.deepEqual(searchTranscript(blocks, ''), []);
	assert.equal(searchTranscript(blocks, 'different', ['Kubernetes'])[0].id, 'thought');
});

const highlights = match => match.parts.filter(part => part.hit).map(part => part.text);

test('quoted phrases match consecutive whole words, not isolated snippet hints', () => {
	assert.deepEqual(searchTerms('  foo " rate limit " "" std::fs'), ['foo', 'rate limit', 'std::fs']);
	const blocks = [
		block('partial', 'prorate limits'),
		block('separate', 'rate and limit'),
		block('both', 'Rate-\nLIMIT, then rate   limit.')
	];
	const matches = searchTranscript(blocks, '"rate  limit"', ['rate', 'limit']);
	assert.deepEqual(matches.map(({ id, index }) => [id, index]), [['both', 2]]);
	assert.deepEqual(highlights(matches[0]), ['Rate-\nLIMIT', 'rate   limit']);
});

test('punctuation splits words within a search unit without making them alternatives', () => {
	const blocks = [block('a', 'std alone or fs'), block('b', 'std::fs /src/lib.rs foo_bar-baz')];
	const matches = searchTranscript(blocks, 'std::fs src/lib.rs foo-bar');
	assert.deepEqual(matches.map(match => match.id), ['b']);
	assert.deepEqual(highlights(matches[0]), ['std::fs', 'src/lib.rs', 'foo_bar']);
	assert.deepEqual(searchTranscript(blocks, '.* [] ""'), []);
});

test('only the unfinished last word with at least two characters gets prefix matching', () => {
	const blocks = [block('a', 'Kubernetes'), block('b', 'rollout')];
	assert.deepEqual(searchTranscript(blocks, 'ku rol').map(match => match.id), ['b']);
	for (const query of ['k', 'ku ', '"ku"']) assert.deepEqual(searchTranscript(blocks, query), []);
	assert.deepEqual(highlights(searchTranscript(blocks, 'ku', ['rol'])[0]), ['Kubernetes']);
});

test('long words tolerate one insertion, deletion, replacement or adjacent swap', () => {
	const blocks = [block('a', 'Deploy')];
	for (const query of ['deplooy', 'deply', 'depjoy', 'depoly']) {
		assert.deepEqual(highlights(searchTranscript(blocks, `${query} `)[0]), ['Deploy'], query);
	}
	assert.deepEqual(searchTranscript(blocks, 'delpyo '), []);
	assert.deepEqual(searchTranscript([block('b', 'rate')], 'raet '), []);
});

test('overlapping matches use original text offsets and emit plain text parts only', () => {
	const text = '\u0130 <script>Rate limit reached</script>';
	const [match] = searchTranscript([block('a', text)], '"rate limit" "limit reached" rate');
	assert.deepEqual(match.parts, [
		{ text: '\u0130 <script>', hit: false },
		{ text: 'Rate limit reached', hit: true },
		{ text: '</script>', hit: false }
	]);
});

test('snippets bound long hits and never cut through a surrogate pair', () => {
	const pair = '\u{1f600}';
	const text = `before${pair}${' '.repeat(49)}needle${' '.repeat(143)}${pair}after`;
	const [match] = searchTranscript([block('a', text)], 'needle');
	assert.deepEqual(highlights(match), ['needle']);
	assert.equal(match.parts[0].text, '...');
	assert.equal(match.parts.at(-1).text, '...');
	assert.ok(match.parts.every(part => part.text.isWellFormed()));
	const [long] = searchTranscript([block('b', 'needle'.repeat(1000))], 'needle');
	assert.ok(long.parts.map(part => part.text).join('').length <= 203);
	assert.equal(long.parts.at(-1).text, '...');
});

import assert from 'node:assert/strict';
import test from 'node:test';
import { groupProjects, projectKey, readPreferences, savePreferences, searchHref } from '../src/lib/projects.ts';
import { sessionList } from '../src/lib/sessions.ts';

const main = {
	name: 'app', root: '/one/app', git_common_dir: '/one/app/.git',
	worktree: '/one/app', branch: 'main'
};
const linked = { ...main, worktree: '/tmp/feature', branch: 'feature/test' };
const entry = (key, updated, project, cwd = project?.worktree ?? '') => ({
	key, updated, project, cwd
});

test('common directory groups nested cwds and linked checkouts, not branches alone', () => {
	const groups = groupProjects([
		entry('main', 1, main),
		entry('nested', 2, main, '/one/app/src'),
		entry('feature', 3, linked, '/tmp/feature/lib'),
		entry('other', 4, { ...linked, worktree: '/tmp/other' }),
		entry('detached', 5, { ...linked, branch: undefined })
	]);
	assert.equal(groups.length, 1);
	const [group] = groups;
	assert.equal(group.name, main.name);
	assert.equal(group.count, 5);
	assert.equal(new Set(group.checkouts.map((c) => c.key)).size, 4);
	assert.deepEqual(group.checkouts.map((c) => [c.branch, c.worktree, c.entries.map((e) => e.key)]), [
		['Detached HEAD', '/tmp/feature', ['detached']],
		['feature/test', '/tmp/other', ['other']],
		['feature/test', '/tmp/feature', ['feature']],
		['main', '/one/app', ['nested', 'main']]
	]);
});

test('same names, different common dirs and non-git directories never collide', () => {
	const other = { ...main, root: '/two/app', worktree: '/two/app', git_common_dir: '/two/app/.git' };
	const groups = groupProjects([
		entry('a', 1, main),
		entry('b', 3, other),
		entry('c', 2, { name: 'app', root: '/three/app' }, '/alias'),
		entry('d', 4, undefined, '/three/app/'),
		entry('e', 5, undefined, main.git_common_dir)
	]);
	assert.deepEqual(groups.map((g) => [g.name, g.root, g.count]), [
		['.git', main.git_common_dir, 1],
		['app', '/three/app', 2],
		['app', '/two/app', 1],
		['app', '/one/app', 1]
	]);
	assert.equal(groups[1].checkouts[0].branch, undefined);
	assert.notEqual(groups[2].checkouts[0].key, groups[3].checkouts[0].key);
});

test('missing cwd stays separate from root, literal names and metadata-free child paths', () => {
	const groups = groupProjects([
		entry('none', 6),
		entry('blank', 5, undefined, '  '),
		entry('root', 4, undefined, '/'),
		entry('literal', 3, undefined, '/No directory'),
		entry('parent', 2, main),
		entry('child', 1, undefined, '/one/app/child')
	]);
	assert.deepEqual(groups.map((g) => [g.name, g.count]), [
		['No directory', 2], ['/', 1], ['No directory', 1], ['app', 1], ['child', 1]
	]);
});

test('projects, checkouts and rows sort by latest activity without changing input order', () => {
	const entries = [
		entry('z', 1, main), entry('a', 1, main), entry('b', 4, linked),
		entry('c', 5, undefined, '/plain'), entry('d', 6, main)
	];
	const groups = groupProjects(entries);
	assert.deepEqual(groups.map((g) => g.name), ['app', 'plain']);
	assert.deepEqual(groups[0].checkouts.map((c) => c.branch), ['main', 'feature/test']);
	assert.deepEqual(groups[0].checkouts[0].entries.map((e) => e.key), ['d', 'a', 'z']);
	assert.deepEqual(entries.map((e) => e.key), ['z', 'a', 'b', 'c', 'd']);
});

test('a run with no transcript joins its repository under its own checkout', () => {
	const entries = sessionList(
		[{ id: 'saved', agent: 'codex', cwd: main.root, project: main, updated: 1 }],
		[{ id: 9, session_id: null, agent: 'codex', cwd: '/tmp/feature/lib', project: linked,
			state: 'running', started: 2 }]
	);
	const groups = groupProjects(entries);
	assert.equal(groups.length, 1);
	assert.equal(groups[0].checkouts[0].branch, linked.branch);
	assert.equal(groups[0].checkouts[0].entries[0].href, '/chat?run=9');
});

test('view and independently collapsed sections survive a reload and reordering', () => {
	const values = new Map();
	const storage = {
		getItem: (key) => values.get(key) ?? null,
		setItem: (key, value) => values.set(key, value)
	};
	const [group] = groupProjects([entry('a', 1, main), entry('b', 2, linked)]);
	const collapsed = new Set([group.key, group.checkouts[0].key]);
	savePreferences({ view: 'recent', collapsed }, storage);
	const saved = readPreferences(storage);
	assert.deepEqual(saved, { view: 'recent', collapsed });
	const [next] = groupProjects([entry('c', 3, main), entry('b', 2, linked)]);
	assert.ok(saved.collapsed.has(next.key));
	assert.ok(!saved.collapsed.has(next.checkouts[0].key));
	assert.ok(saved.collapsed.has(next.checkouts[1].key));
});

test('invalid, blocked and full storage do not break the session list', () => {
	const defaults = { view: 'recent', collapsed: new Set() };
	for (const raw of [null, '{', '[]', '{"view":"other","collapsed":"no"}']) {
		assert.deepEqual(readPreferences({ getItem: () => raw }), defaults);
	}
	const mixed = readPreferences({ getItem: () => '{"collapsed":[1,"a",null,"","a",{}]}' });
	assert.deepEqual([...mixed.collapsed], ['a']);
	const fail = () => { throw new Error('unavailable'); };
	const blocked = { getItem: fail, setItem: fail };
	assert.deepEqual(readPreferences(blocked), defaults);
	assert.doesNotThrow(() => savePreferences(mixed, blocked));
	assert.deepEqual([...mixed.collapsed], ['a']);
});

test('legacy grouped preferences migrate to newest-first without losing collapsed sections', () => {
	const saved = readPreferences({
		getItem: () => '{"view":"projects","collapsed":["git:/app/.git"]}'
	});
	assert.equal(saved.view, 'recent');
	assert.deepEqual([...saved.collapsed], ['git:/app/.git']);
});

test('project grouping remains an explicit saved option after the default change', () => {
	let stored = null;
	const storage = { getItem: () => stored, setItem: (_, value) => { stored = value; } };
	savePreferences({ view: 'projects', collapsed: new Set() }, storage);
	assert.equal(readPreferences(storage).view, 'projects');
});

test('search links preserve the chat id, query and only ordered hit texts, even when empty', () => {
	const href = '/chat?agent=codex&id=a%2Fb';
	const query = '"a+b" & test #1';
	const snippet = [
		{ text: 'context', hit: false }, { text: 'a+b', hit: true },
		{ text: ' & ', hit: false }, { text: 'te"st', hit: true }, { text: 'a+b', hit: true }
	];
	const url = new URL(searchHref(href, ` ${query} `, snippet), 'https://example.test');
	assert.equal(url.searchParams.get('id'), 'a/b');
	assert.equal(url.searchParams.get('q'), query);
	assert.deepEqual(JSON.parse(url.searchParams.get('match')), ['a+b', 'te"st', 'a+b']);
	const run = new URL(searchHref('/chat?run=9', query, []), url);
	assert.equal(run.searchParams.get('match'), '[]');
	assert.equal(searchHref(href, '  ', snippet), href);
});

test('projectKey uses git_common_dir for git repos and root/cwd otherwise', () => {
	assert.equal(projectKey(main, '/one/app/src'), 'git:/one/app/.git');
	assert.equal(projectKey(linked, '/tmp/feature/lib'), 'git:/one/app/.git');
	assert.equal(projectKey({ name: 'plain', root: '/tmp/plain' }, '/tmp/plain/sub'), 'cwd:/tmp/plain');
	assert.equal(projectKey(undefined, '/tmp/plain/'), 'cwd:/tmp/plain');
	assert.equal(projectKey(undefined, '/'), 'cwd:/');
	assert.equal(projectKey(undefined, '   '), undefined);
});

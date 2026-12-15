import assert from 'node:assert/strict';
import test from 'node:test';
import {
	DEFAULT_EDITORS,
	copyPath,
	editorDeepLink,
	isLocalHost,
	isMobileBrowser,
	isTerminalPreference,
	normalizeEditors,
	resolveOpenCapabilities
} from '../src/lib/open-in.ts';

test('editorDeepLink builds scheme URLs with segment encoding for VS Code, Cursor, and Zed', () => {
	assert.equal(
		editorDeepLink('vscode', '/Users/dev/project'),
		'vscode://file/Users/dev/project'
	);
	assert.equal(
		editorDeepLink('cursor', '/Users/dev/my app/part #1?v=2%20'),
		'cursor://file/Users/dev/my%20app/part%20%231%3Fv%3D2%2520'
	);
	assert.equal(
		editorDeepLink('zed', "/work/O'Brien & Co"),
		"zed://file/work/O'Brien%20%26%20Co"
	);
	assert.equal(editorDeepLink('vscode', '/'), 'vscode://file/');
});

test('editorDeepLink rejects unknown editors and relative or unsafe paths', () => {
	assert.throws(() => editorDeepLink('vim', '/Users/dev/app'), /Unknown editor/);
	for (const cwd of ['', 'relative/path', '~/app', '/app\0', '/app\ncmd', '/app\x1b']) {
		assert.throws(() => editorDeepLink('vscode', cwd), /absolute working directory/);
	}
});

test('isLocalHost recognizes loopback hostnames and rejects remote addresses', () => {
	for (const host of [
		'localhost',
		'LOCALHOST',
		'localhost.',
		'app.localhost',
		'127.0.0.1',
		'::1',
		'[::1]'
	]) {
		assert.equal(isLocalHost(host), true, `expected ${host} to be local`);
	}

	for (const host of [
		'',
		'.localhost',
		'localhost.example.com',
		'notlocalhost',
		'0.0.0.0',
		'192.168.1.10',
		'100.64.0.1',
		'macbook.tailnet.ts.net'
	]) {
		assert.equal(isLocalHost(host), false, `expected ${host} to be remote`);
	}
});

test('isMobileBrowser detects mobile hints, mobile user agents, and coarse-only pointers', () => {
	assert.equal(
		isMobileBrowser({ userAgent: 'Mozilla/5.0 (Macintosh; Intel Mac OS X 10_15_7)' }),
		false
	);
	assert.equal(isMobileBrowser({ userAgent: 'Mozilla/5.0 (iPhone; CPU iPhone OS 18_0)' }), true);
	assert.equal(isMobileBrowser({ userAgent: 'Mozilla/5.0 (Linux; Android 15; Pixel 9)' }), true);
	assert.equal(isMobileBrowser({ userAgent: 'Desktop', mobileHint: true }), true);
	assert.equal(isMobileBrowser({ userAgent: 'Desktop', coarsePointer: true }), true);
});

test('resolveOpenCapabilities gates terminal and editor actions across local, remote, and mobile', () => {
	const desktopUa = 'Mozilla/5.0 (Macintosh; Intel Mac OS X 10_15_7)';
	const phoneUa = 'Mozilla/5.0 (iPhone; CPU iPhone OS 18_0)';

	// Local desktop: both terminal launch and configured editors are shown.
	const localDesktop = resolveOpenCapabilities(
		{ hostname: 'localhost', userAgent: desktopUa },
		{ editors: ['cursor', 'zed'], remoteEditorLinks: false, serverTerminalSupported: true }
	);
	assert.equal(localDesktop.showTerminal, true);
	assert.deepEqual(
		localDesktop.editors.map((e) => e.id),
		['cursor', 'zed']
	);

	// Local desktop against non-macOS server: hides native terminal, keeps editors.
	const localLinuxServer = resolveOpenCapabilities(
		{ hostname: '127.0.0.1', userAgent: desktopUa },
		{ editors: DEFAULT_EDITORS, remoteEditorLinks: false, serverTerminalSupported: false }
	);
	assert.equal(localLinuxServer.showTerminal, false);
	assert.deepEqual(
		localLinuxServer.editors.map((e) => e.id),
		['vscode', 'cursor', 'zed']
	);

	// Remote desktop by default: fallback to copy-only (no terminal, no editor links).
	const remoteDefault = resolveOpenCapabilities(
		{ hostname: 'mac.tailnet.ts.net', userAgent: desktopUa },
		{ editors: DEFAULT_EDITORS, remoteEditorLinks: false, serverTerminalSupported: true }
	);
	assert.equal(remoteDefault.showTerminal, false);
	assert.deepEqual(remoteDefault.editors, []);

	// Remote desktop with remote editor links enabled: shows configured editors, still no terminal.
	const remoteEnabled = resolveOpenCapabilities(
		{ hostname: 'mac.tailnet.ts.net', userAgent: desktopUa },
		{ editors: ['vscode', 'unknown', 'vscode'], remoteEditorLinks: true, serverTerminalSupported: true }
	);
	assert.equal(remoteEnabled.showTerminal, false);
	assert.deepEqual(
		remoteEnabled.editors.map((e) => e.id),
		['vscode']
	);

	// Mobile browser: always copy-only, even on localhost or with remoteEditorLinks enabled.
	const mobileLocal = resolveOpenCapabilities(
		{ hostname: 'localhost', userAgent: phoneUa },
		{ editors: DEFAULT_EDITORS, remoteEditorLinks: true, serverTerminalSupported: true }
	);
	assert.equal(mobileLocal.mobile, true);
	assert.equal(mobileLocal.showTerminal, false);
	assert.deepEqual(mobileLocal.editors, []);
});

test('copyPath validates directories and reports clipboard errors', async () => {
	const writes = [];
	const clipboard = { writeText: async (text) => writes.push(text) };
	await copyPath('/Users/dev/my app', clipboard);
	assert.deepEqual(writes, ['/Users/dev/my app']);

	await assert.rejects(copyPath('relative', clipboard), /absolute working directory/);
	await assert.rejects(copyPath('/Users/dev/app', undefined), /Clipboard unavailable/);
	await assert.rejects(
		copyPath('/Users/dev/app', {
			writeText: async () => {
				throw new Error('denied');
			}
		}),
		/Allow clipboard access/
	);
});

test('normalizeEditors and isTerminalPreference filter invalid values', () => {
	assert.deepEqual(normalizeEditors(['zed', 'bad', 'vscode', 'zed', 42]), ['zed', 'vscode']);
	for (const ok of ['auto', 'terminal', 'iterm', 'ghostty', 'wezterm']) {
		assert.equal(isTerminalPreference(ok), true);
	}
	for (const bad of ['', 'alacritty', null, 123]) {
		assert.equal(isTerminalPreference(bad), false);
	}
});

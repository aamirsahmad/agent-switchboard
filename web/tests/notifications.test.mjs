import assert from 'node:assert/strict';
import test from 'node:test';
import {
	DEFAULT_PREFS,
	decodeKey,
	detectSupport,
	isQuiet,
	newNotices,
	notifyStatus,
	parsePrefs,
	sameChat,
	toggleKey,
	wants
} from '../src/lib/notifications.ts';

const at = (h, m = 0) => new Date(2026, 0, 1, h, m);
const env = { secure: true, notification: true, serviceWorker: true, push: true };

test('support needs a secure origin, then notifications, then push', () => {
	assert.equal(detectSupport(env), 'push');
	assert.equal(detectSupport({ ...env, secure: false }), 'insecure');
	assert.equal(detectSupport({ ...env, notification: false }), 'unsupported');
	assert.equal(detectSupport({ ...env, push: false }), 'page');
	assert.equal(detectSupport({ ...env, serviceWorker: false }), 'page');
});

test('status shows blocked, enabled, and environment problems', () => {
	assert.equal(notifyStatus('insecure', 'default', true), 'Insecure origin');
	assert.equal(notifyStatus('unsupported', 'granted', true), 'Unsupported');
	assert.equal(notifyStatus('push', 'denied', true), 'Blocked by browser');
	assert.equal(notifyStatus('push', 'granted', true), 'Enabled');
	assert.equal(notifyStatus('page', 'granted', true), 'Enabled while open');
	assert.equal(notifyStatus('push', 'granted', false), 'Off');
	assert.equal(notifyStatus('push', 'default', true), 'Off');
});

test('saved preferences fall back to defaults part by part', () => {
	const fresh = parsePrefs(null);
	assert.deepEqual(fresh.categories, ['question', 'approval', 'failed']);
	assert.equal(fresh.enabled, false);
	assert.deepEqual(parsePrefs('not json').categories, DEFAULT_PREFS.categories);
	const saved = parsePrefs(JSON.stringify({
		enabled: true,
		categories: ['review', 'bogus'],
		muted: ['claude:a', 3],
		quiet: { start: '22:00', end: '7:00' }
	}));
	assert.equal(saved.enabled, true);
	assert.deepEqual(saved.categories, ['review']);
	assert.deepEqual(saved.muted, ['claude:a']);
	assert.equal(saved.quiet, null);
	assert.deepEqual(parsePrefs('{"quiet":{"start":"22:00","end":"07:00"}}').quiet, { start: '22:00', end: '07:00' });
});

test('mute wins, then quiet hours, then follow, then category', () => {
	const prefs = { ...DEFAULT_PREFS, muted: ['m'], followed: ['f', 'm'] };
	assert.equal(wants(prefs, 'question', 'x', at(12)), true);
	assert.equal(wants(prefs, 'review', 'x', at(12)), false);
	assert.equal(wants(prefs, 'review', 'f', at(12)), true);
	assert.equal(wants(prefs, 'failed', 'm', at(12)), false);
	const quiet = { ...prefs, quiet: { start: '22:00', end: '07:00' } };
	assert.equal(wants(quiet, 'review', 'f', at(23)), false);
	assert.equal(wants(quiet, 'question', 'x', at(7)), true);
});

test('quiet hours wrap midnight and exclude the end', () => {
	const night = { start: '22:00', end: '07:00' };
	assert.equal(isQuiet(night, at(22)), true);
	assert.equal(isQuiet(night, at(6, 59)), true);
	assert.equal(isQuiet(night, at(7)), false);
	const day = { start: '09:00', end: '17:30' };
	assert.equal(isQuiet(day, at(17, 29)), true);
	assert.equal(isQuiet(day, at(8, 59)), false);
	assert.equal(isQuiet({ start: '09:00', end: '09:00' }, at(9)), false);
	assert.equal(isQuiet(null, at(9)), false);
});

test('page fallback skips the first snapshot and repeats', () => {
	const item = (key, category, session = 'claude:a') => ({ key, category, entry: { key: session } });
	const first = newNotices([item('p1', 'question')], undefined, DEFAULT_PREFS, at(12));
	assert.deepEqual(first.notify, []);
	const items = [item('p1', 'question'), item('r1', 'review'), item('p2', 'approval', 'claude:b')];
	const second = newNotices(items, first.notified, DEFAULT_PREFS, at(12));
	assert.deepEqual(second.notify.map((i) => i.key), ['p2']);
	const third = newNotices(items, second.notified, DEFAULT_PREFS, at(12));
	assert.deepEqual(third.notify, []);
});

test('the same chat ignores other query parameters', () => {
	const link = '/chat?agent=claude&id=s%201';
	assert.equal(sameChat('https://h/chat?agent=claude&id=s%201&x=1', link), true);
	assert.equal(sameChat('https://h/chat?agent=claude&id=s2', link), false);
	assert.equal(sameChat('https://h/?agent=claude&id=s%201', link), false);
	assert.equal(sameChat('https://h/chat?run=4', '/chat?run=4'), true);
	assert.equal(sameChat('https://h/chat?run=4', 'https://h/chat?run=5'), false);
});

test('helpers toggle keys and decode VAPID keys', () => {
	assert.deepEqual(toggleKey(['a', 'b'], 'a', true), ['b', 'a']);
	assert.deepEqual(toggleKey(['a', 'b'], 'a', false), ['b']);
	assert.deepEqual([...decodeKey('-_8')], [0xfb, 0xff]);
	assert.deepEqual([...decodeKey('Zm9v')], [102, 111, 111]);
});

import test from 'node:test';
import assert from 'node:assert/strict';
import { savedScrollMargin } from '../src/lib/scroll-position.ts';
import { getElementScrollTop } from '../node_modules/@shadcn-svelte/primitives/dist/message-scroller/geometry.js';

test('saved anchors do not drift by content padding across repeated restores', () => {
	globalThis.window = {
		getComputedStyle: () => ({ paddingBlockStart: '16px', paddingBlockEnd: '16px' })
	};
	try {
		for (const offset of [-130, 0, 12, 80]) {
			const viewport = {
				scrollTop: 1000,
				clientHeight: 500,
				getBoundingClientRect: () => ({ top: 50 })
			};
			const content = {};
			const rowTop = 1000 + offset;
			const element = {
				getBoundingClientRect: () => ({ top: rowTop - viewport.scrollTop + 50, height: 200 })
			};
			for (let i = 0; i < 4; i++) {
				viewport.scrollTop = getElementScrollTop({
					align: 'start', element, viewport, spacer: { parentElement: content },
					scrollMargin: savedScrollMargin(offset, 16)
				});
				assert.equal(rowTop - viewport.scrollTop, offset);
			}
		}
	} finally {
		delete globalThis.window;
	}
});

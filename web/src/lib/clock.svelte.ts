import { createSubscriber } from 'svelte/reactivity';

// One timer for all readers. It runs only while a component or effect reads it.
const subscribe = createSubscriber((update) => {
	const timer = setInterval(() => {
		if (!document.hidden) update();
	}, 1000);
	return () => clearInterval(timer);
});

/** Seconds since the Unix epoch. Updates each second while it is read. */
export function now(): number {
	subscribe();
	return Date.now() / 1000;
}

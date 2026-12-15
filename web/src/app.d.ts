// See https://svelte.dev/docs/kit/types#app.d.ts
// for information about these interfaces
declare global {
	namespace App {
		// interface Error {}
		// interface Locals {}
		// interface PageData {}
		interface PageState {
			/** Key of the open chat. Keeps the chat when its address changes. */
			chat?: string;
			/** Keys of the compare panes. Keep each pane when its address changes. */
			compare?: { a?: string; b?: string };
		}
		// interface Platform {}
	}
}

export {};

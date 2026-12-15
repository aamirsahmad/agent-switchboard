import { getContext, setContext } from 'svelte';
import { migrateReading, readReading, saveReading, type ReadingState } from './reading.js';

const CONTEXT = Symbol('chat-memory');

export class ChatMemory {
	key?: string;
	state = $state<ReadingState>({ expanded: {} });
	constructor(key?: string) {
		this.key = key;
		if (key) this.state = readReading(key);
	}
	save() {
		if (this.key) saveReading(this.key, this.state);
	}
	rekey(key: string, _restore?: boolean) {
		if (key === this.key) return;
		this.state = migrateReading(this.key, key, this.state);
		this.key = key;
	}
	setOpen(id: string, open: boolean) {
		this.state.expanded = { ...this.state.expanded, [id]: open };
		this.save();
	}
}

export function provideChatMemory(key?: string) {
	return setContext(CONTEXT, new ChatMemory(key));
}

export function useChatMemory(): ChatMemory | undefined {
	return getContext(CONTEXT);
}

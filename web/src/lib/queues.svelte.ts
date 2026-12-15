import { api, type MessageQueue, type Mode } from '#lib/api.svelte.js';

export const queueState = $state<{ queues: MessageQueue[]; loaded: boolean; error: string }>({
	queues: [], loaded: false, error: ''
});
let revision = 0;
const pendingRequests = new Map<string, string>();

export async function loadQueues() {
	const before = revision;
	try {
		const queues = await api<MessageQueue[]>('/queues');
		if (before !== revision) return;
		queueState.queues = queues;
		queueState.loaded = true;
		queueState.error = '';
	} catch (error) {
		if (before === revision) queueState.error = (error as Error).message;
	}
}

async function mutate(path: string, body: unknown): Promise<MessageQueue> {
	revision++;
	try {
		const queue = await api<MessageQueue>(path, body);
		revision++;
		queueState.queues = [...queueState.queues.filter((q) => q.id !== queue.id), queue];
		queueState.error = '';
		return queue;
	} catch (error) {
		revision++;
		throw error;
	}
}

export async function enqueueMessage(
	run: number,
	prompt: string,
	mode: Mode,
	model?: string,
	effort?: string,
	scope = `run:${run}`
) {
	const key = JSON.stringify([scope, prompt, mode, model, effort]);
	let requestId = pendingRequests.get(key);
	if (!requestId) {
		requestId = crypto.randomUUID?.() ??
			Array.from(crypto.getRandomValues(new Uint8Array(16)), (byte) => byte.toString(16).padStart(2, '0')).join('');
		pendingRequests.set(key, requestId);
	}
	// Keep the request ID after a lost response, so retrying doesn't enqueue it twice.
	const queue = await mutate('/queues', { run_id: run, prompt, mode, model, effort, request_id: requestId });
	pendingRequests.delete(key);
	return queue;
}

export interface QueuePatch {
	paused?: boolean;
	remove?: number;
	move?: { id: number; before?: number };
	edit?: { id: number; prompt: string; mode: Mode; model?: string; effort?: string };
	clear?: boolean;
}

export function updateQueue(id: number, patch: QueuePatch) {
	return mutate(`/queues/${id}`, patch);
}

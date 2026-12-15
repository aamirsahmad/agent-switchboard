import type { Agent, MessageQueue } from './api.svelte.js';

export function queueForChat(
	queues: MessageQueue[],
	trackedId: number | undefined,
	agent: Agent | null,
	sessionId: string | null,
	runId?: number | null,
	originRunId?: number | null
) {
	return queues.find((queue) => queue.id === trackedId && (!agent || queue.agent === agent)) ??
		queues.find((queue) => {
			if (agent && queue.agent !== agent) return false;
			if (sessionId && queue.session_id) return queue.session_id === sessionId;
			return [runId, originRunId].some((id) => id != null &&
				(id === queue.run_id || id === queue.origin_run_id));
		});
}

/** A queue restored after a restart stays paused until the user resumes it. */
export function queueStatus(queue: Pick<MessageQueue, 'paused' | 'restored'>) {
	if (queue.restored) return 'Paused after server restart';
	return queue.paused ? 'Paused' : 'Send in order';
}

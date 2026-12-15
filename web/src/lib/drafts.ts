import type { Mode } from './api.svelte.js';

interface Draft {
	key?: string;
	text: string;
	mode: Mode;
	/** Empty means the agent's default model. */
	model: string;
	/** Empty means the agent's default reasoning effort. */
	effort: string;
	textVersion: number;
	stored: string | null;
	previousRun?: { key: string; stored: string };
	warning: boolean;
}

const KNOWN_EFFORTS = new Set(['none', 'minimal', 'low', 'medium', 'high', 'xhigh', 'max']);

function isMode(value: unknown): value is Mode {
	return value === 'read' || value === 'edit' || value === 'full';
}

/** Same rule as the server: one argv word, no options, no shell characters. */
export function isModelId(value: string): boolean {
	return value.length <= 128 && !value.startsWith('-') && /^[A-Za-z0-9._:/@[\]-]+$/.test(value);
}

function storageKey(key: string) {
	return `sb_draft:${key}`;
}

export function readDraft(key?: string): Draft {
	const draft: Draft = { key, text: '', mode: 'edit', model: '', effort: '', textVersion: 0, stored: null, warning: false };
	try {
		if (key) draft.stored = localStorage.getItem(storageKey(key));
		if (draft.stored != null) {
			const saved = JSON.parse(draft.stored);
			if (typeof saved?.text !== 'string') return { ...draft, warning: true };
			draft.text = saved.text;
			if (isMode(saved?.mode)) draft.mode = saved.mode;
			else draft.warning = true;
			if (typeof saved.model === 'string' && isModelId(saved.model)) draft.model = saved.model;
			if (typeof saved.effort === 'string' && KNOWN_EFFORTS.has(saved.effort)) draft.effort = saved.effort;
		} else {
			const mode = localStorage.getItem('mode');
			if (isMode(mode)) draft.mode = mode;
		}
	} catch {
		draft.warning = true;
	}
	return draft;
}

/** A run can acquire its session ID while this browser is on another screen. */
export function readResolvedDraft(key?: string, runAlias?: string): Draft {
	if (!runAlias || !/^run:\d+:\d+$/.test(runAlias) || runAlias === key) return readDraft(key);
	return switchDraft(readDraft(runAlias), key);
}

function removeUnchanged(key: string, stored: string) {
	if (localStorage.getItem(storageKey(key)) === stored) localStorage.removeItem(storageKey(key));
}

function saveDraft(draft: Draft) {
	if (!draft.key) return;
	try {
		const value = JSON.stringify({
			text: draft.text,
			mode: draft.mode,
			model: draft.model || undefined,
			effort: draft.effort || undefined
		});
		localStorage.setItem(storageKey(draft.key), value);
		draft.stored = value;
		draft.warning = false;
	} catch {
		draft.warning = true;
		if (draft.text) return;
	}

	try {
		// Even at quota, removal can still prevent a cleared prompt from returning.
		if (draft.warning && draft.stored !== null) {
			removeUnchanged(draft.key, draft.stored);
			draft.stored = null;
		}
		if (draft.previousRun) {
			removeUnchanged(draft.previousRun.key, draft.previousRun.stored);
			draft.previousRun = undefined;
		}
	} catch {
		draft.warning = true;
	}
}

export function editDraft(
	draft: Draft,
	changes: { text?: string; mode?: Mode; model?: string; effort?: string }
) {
	if (changes.text !== undefined && changes.text !== draft.text) {
		draft.text = changes.text;
		draft.textVersion++;
	}
	if (changes.mode !== undefined) draft.mode = changes.mode;
	if (changes.model !== undefined) draft.model = changes.model;
	if (changes.effort !== undefined) draft.effort = changes.effort;
	saveDraft(draft);
}

export function switchDraft(draft: Draft, key?: string): Draft {
	if (key === draft.key) return draft;
	if (!draft.key?.startsWith('run:') || !key || !/^(claude|codex|agy):.+/.test(key)) {
		return readDraft(key);
	}

	// An untouched run can resolve to a session that already has a draft.
	if (!draft.text) {
		const session = readDraft(key);
		if (session.text || (!draft.stored && !draft.warning)) return session;
	}

	// Keep the same object so an in-flight send follows the session ID.
	if (draft.stored !== null) draft.previousRun = { key: draft.key, stored: draft.stored };
	draft.key = key;
	draft.stored = null;
	saveDraft(draft);
	return draft;
}

export async function sendDraft(
	draft: Draft,
	onsend: (prompt: string, mode: Mode, model?: string, effort?: string) => Promise<boolean>
) {
	const { mode, textVersion } = draft;
	const model = draft.model.trim() || undefined;
	const effort = draft.effort.trim() || undefined;
	const prompt = draft.text.trim();
	if (!prompt) return;
	try {
		localStorage.setItem('mode', mode);
	} catch {
		draft.warning = true;
	}
	if (!(await onsend(prompt, mode, model, effort)) || draft.textVersion !== textVersion) return;

	draft.text = '';
	// Navigation can unmount this composer before onsend resolves. Don't
	// overwrite a newer edit saved by another instance in the meantime.
	try {
		if (draft.key && localStorage.getItem(storageKey(draft.key)) === draft.stored) {
			saveDraft(draft);
		}
	} catch {
		draft.warning = true;
	}
}

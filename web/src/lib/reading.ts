import type { Block } from './api.svelte.js';

export interface ReadMarker {
	id: string;
	signature: string;
	length: number;
	kind?: Block['kind'];
	index?: number;
	occurrence?: number;
}

export interface ReadingState {
	anchor?: string;
	anchorSignature?: string;
	anchorMarker?: ReadMarker;
	offset?: number;
	atEnd?: boolean;
	read?: ReadMarker;
	expanded: Record<string, boolean>;
}

export function blockText(block: Block): string {
	if (!block.tool) return block.text;
	const input = typeof block.tool.input === 'string'
		? block.tool.input : JSON.stringify(block.tool.input) ?? '';
	return `${block.tool.name} ${input}\n${block.tool.output ?? ''}`;
}

function fingerprint(kind: Block['kind'], content: string): string {
	const text = `${kind}:${content}`;
	let hash = 2166136261;
	for (let i = 0; i < text.length; i++) hash = Math.imul(hash ^ text.charCodeAt(i), 16777619);
	return `${text.length}:${hash >>> 0}`;
}

export function signature(block: Block): string {
	return fingerprint(block.kind, blockText(block));
}

export function marker(block: Block, blocks?: Block[]): ReadMarker {
	const text = blockText(block);
	const read: ReadMarker = {
		id: block.id, kind: block.kind, signature: fingerprint(block.kind, text), length: text.length
	};
	if (!blocks) return read;

	// Count the same prefix we will look for on disk, including earlier, longer replies.
	let occurrence = 0;
	for (const [index, candidate] of blocks.entries()) {
		if (candidate.id === block.id) return { ...read, index, occurrence };
		if (candidate.kind !== block.kind) continue;
		const previous = blockText(candidate);
		if (text ? previous.startsWith(text) : !previous) occurrence++;
	}
	return read;
}

export function markerIndex(blocks: Block[], read?: ReadMarker): number {
	if (!read) return -1;
	if (read.index !== undefined && blocks[read.index]?.id === read.id) return read.index;
	const id = blocks.findIndex((block) => block.id === read.id);
	if (id >= 0) return id;

	// Disk IDs can differ and the streamed block may have grown. Hash only what was read.
	let occurrence = 0;
	let partial = -1;
	for (const [index, block] of blocks.entries()) {
		if (read.kind && block.kind !== read.kind) continue;
		const text = blockText(block);
		if (text.length < read.length || (read.length === 0 && text.length > 0)) continue;
		if (fingerprint(block.kind, text.slice(0, read.length)) !== read.signature) continue;
		if (read.occurrence !== undefined) {
			if (occurrence++ === read.occurrence) return index;
		} else {
			// Older markers lack context. Prefer the first exact match over a longer prefix.
			if (text.length === read.length) return index;
			if (partial < 0) partial = index;
		}
	}
	return partial;
}

export function firstUnread(blocks: Block[], read?: ReadMarker): number {
	if (!read) return -1; // A first visit is not an unread history of every old message.
	const index = markerIndex(blocks, read);
	if (index < 0) return -1;
	const changed = blockText(blocks[index]).length > read.length;
	const next = blocks.findIndex((block, i) =>
		(i > index || (i === index && changed)) &&
		block.kind !== 'user' && (block.tool || block.text.trim())
	);
	return next;
}

function storedMarker(value: ReadMarker | undefined): ReadMarker | undefined {
	if (!value || typeof value.id !== 'string' || typeof value.signature !== 'string' ||
		!Number.isSafeInteger(value.length) || value.length < 0) return;
	const { id, signature, length, kind, index, occurrence } = value;
	const read: ReadMarker = { id, signature, length };
	if (kind && ['user', 'text', 'reasoning', 'tool', 'notice'].includes(kind)) read.kind = kind;
	if (index !== undefined && Number.isSafeInteger(index) && index >= 0) read.index = index;
	if (occurrence !== undefined && Number.isSafeInteger(occurrence) && occurrence >= 0) read.occurrence = occurrence;
	return read;
}

// A bare run number can refer to a different chat after a server restart.
function storageKey(key?: string): string | undefined {
	if (!key || (key.startsWith('run:') && !/^run:\d+:\d+$/.test(key))) return;
	return `sb_reading:${key}`;
}

export function readReading(key?: string): ReadingState {
	const name = storageKey(key);
	if (!name) return { expanded: {} };
	try {
		const value = JSON.parse(localStorage.getItem(name) ?? 'null');
		if (!value || typeof value !== 'object') return { expanded: {} };
		return {
			anchor: typeof value.anchor === 'string' ? value.anchor : undefined,
			anchorSignature: typeof value.anchorSignature === 'string' ? value.anchorSignature : undefined,
			anchorMarker: storedMarker(value.anchorMarker),
			offset: Number.isFinite(value.offset) ? value.offset : 0,
			atEnd: value.atEnd === true,
			read: storedMarker(value.read),
			expanded: Object.fromEntries(Object.entries(value.expanded ?? {})
				.filter((entry): entry is [string, boolean] => entry[0].length < 500 && typeof entry[1] === 'boolean'))
		};
	} catch {
		return { expanded: {} };
	}
}

export function saveReading(key: string | undefined, state: ReadingState): boolean {
	const name = storageKey(key);
	if (!name) return false;
	try {
		localStorage.setItem(name, JSON.stringify(state));
		return true;
	} catch {
		return false;
	}
}

export function migrateReading(from: string | undefined, to: string, source: ReadingState): ReadingState {
	if (from === to) return source;
	const destination = readReading(to);
	const merged = {
		...(source.anchor || source.anchorMarker || source.read ? source : destination),
		expanded: { ...destination.expanded, ...source.expanded }
	};
	const previous = storageKey(from);
	if (saveReading(to, merged) && previous) {
		try {
			localStorage.removeItem(previous);
		} catch {
			// The destination is already saved; a stale alias is safer than losing the position.
		}
	}
	return merged;
}

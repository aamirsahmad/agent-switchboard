import type { Block } from './api.svelte.js';

export interface TextPart { text: string; hit: boolean }
export interface TranscriptMatch { id: string; index: number; parts: TextPart[] }

const WORD = /[\p{L}\p{N}]+/gu;
const SNIPPET_LENGTH = 200;
interface Range { start: number; end: number }

function oneEdit(a: string[], b: string[]): boolean {
	if (Math.abs(a.length - b.length) > 1) return false;
	let i = 0;
	while (i < a.length && a[i] === b[i]) i++;
	let j = i;
	if (a.length === b.length && a[i] === b[i + 1] && b[i] === a[i + 1]) {
		i += 2;
		j += 2;
	} else {
		if (a.length >= b.length) i++;
		if (b.length >= a.length) j++;
	}
	while (i < a.length) if (a[i++] !== b[j++]) return false;
	return true;
}

export function searchTerms(query: string): string[] {
	return query.split('"').flatMap((part, index) =>
		index % 2 ? [part.trim()] : part.trim().split(/\s+/)
	).filter(Boolean).slice(0, 20);
}

function words(unit: string): string[] {
	return Array.from(unit.matchAll(WORD), word => word[0].toLowerCase());
}

// Look ahead only after a matching first word, leaving the main scan free to find overlaps.
function phraseEnd(text: string, offset: number, phrase: string[]): number {
	const next = new RegExp(WORD);
	next.lastIndex = offset;
	for (let i = 1; i < phrase.length; i++) {
		const word = next.exec(text);
		if (!word || word[0].toLowerCase() !== phrase[i]) return 0;
	}
	return next.lastIndex;
}

function snippet(text: string, ranges: Range[]): TextPart[] {
	let begin = Math.max(0, ranges[0].start - 50);
	let end = Math.min(text.length, begin + SNIPPET_LENGTH);
	// Keep both halves of a surrogate pair on the same side of each cut.
	if (/[\uDC00-\uDFFF]/.test(text[begin])) begin++;
	if (/[\uDC00-\uDFFF]/.test(text[end])) end--;
	const parts: TextPart[] = [];
	let cursor = begin;
	if (begin) parts.push({ text: '...', hit: false });
	for (const range of ranges) {
		if (range.start >= end) break;
		if (cursor < range.start) parts.push({ text: text.slice(cursor, range.start), hit: false });
		cursor = Math.min(end, range.end);
		parts.push({ text: text.slice(range.start, cursor), hit: true });
	}
	if (cursor < end) parts.push({ text: text.slice(cursor, end), hit: false });
	if (end < text.length) parts.push({ text: '...', hit: false });
	return parts;
}

export function searchTranscript(blocks: Block[], query: string, hints: string[] = []): TranscriptMatch[] {
	const units = searchTerms(query).map(words);
	const queryWords = new Set(units.flat());
	if (!queryWords.size) return [];
	const exact = new Set(units.filter(unit => unit.length === 1).map(unit => unit[0]));
	const phrases = units.filter(unit => unit.length > 1);
	const fuzzy = Array.from(exact, word => [...word]).filter(chars => chars.length >= 5);
	const last = units.at(-1)!;
	const prefix = !/[\s"]$/.test(query) && last.length === 1 && [...last[0]].length >= 2
		? last[0] : undefined;

	// Server snippets can highlight individual words of a phrase. Don't turn those into OR terms.
	for (const hint of hints.slice(0, 30).map(words)) {
		if (hint.length > 1) phrases.push(hint);
		else if (hint.length && !queryWords.has(hint[0])) exact.add(hint[0]);
	}

	const result: TranscriptMatch[] = [];
	for (const [index, block] of blocks.entries()) {
		const text = block.tool
			? `${block.tool.name} ${typeof block.tool.input === 'string' ? block.tool.input : JSON.stringify(block.tool.input)}`
			: block.text;
		const ranges: Range[] = [];
		for (const word of text.matchAll(WORD)) {
			const start = word.index;
			if (ranges.length && start >= ranges[0].start + SNIPPET_LENGTH) break;
			const value = word[0].toLowerCase();
			const stop = start + word[0].length;
			let end = exact.has(value) || (prefix && value.startsWith(prefix)) ? stop : 0;
			for (const phrase of phrases) {
				if (phrase[0] === value) end = Math.max(end, phraseEnd(text, stop, phrase));
			}
			if (!end && fuzzy.length && value.length >= 4) {
				const chars = [...value];
				if (fuzzy.some(term => oneEdit(chars, term))) end = stop;
			}
			if (!end) continue;
			const previous = ranges.at(-1);
			if (previous && previous.end > start) previous.end = Math.max(previous.end, end);
			else ranges.push({ start, end });
		}
		if (ranges.length) result.push({ id: block.id, index, parts: snippet(text, ranges) });
	}
	return result;
}

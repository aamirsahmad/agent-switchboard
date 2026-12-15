import {
	ARCHIVE_STORAGE_KEY,
	MAX_TAG_LENGTH,
	RENAME_STORAGE_KEY,
	TAGS_STORAGE_KEY,
	collectTags,
	isSessionKey,
	normalizeTag,
	parseArchived,
	parseTags,
	parseTitles,
	persistArchived,
	persistTag,
	persistTitle
} from './session-actions.js';

const EMPTY_TAGS: readonly string[] = [];
export const archiveState = $state({ error: '' });
export const metadataState = $state({ error: '' });
let archived = $state.raw(readArchived());
let titles = $state.raw(readTitles());
let tagsBySession = $state.raw(readTags());

function readArchived(): Set<string> {
	if (typeof window === 'undefined') return new Set();
	try {
		const keys = parseArchived(window.localStorage.getItem(ARCHIVE_STORAGE_KEY));
		archiveState.error = '';
		return new Set(keys);
	} catch {
		archiveState.error = 'Cannot read archived sessions: local storage is unavailable.';
		return new Set();
	}
}

function readTitles(): Record<string, string> {
	if (typeof window === 'undefined') return {};
	try {
		const saved = parseTitles(window.localStorage.getItem(RENAME_STORAGE_KEY));
		metadataState.error = '';
		return saved;
	} catch {
		metadataState.error = 'Cannot read session names: local storage is unavailable.';
		return {};
	}
}

function readTags(): Record<string, string[]> {
	if (typeof window === 'undefined') return {};
	try {
		const saved = parseTags(window.localStorage.getItem(TAGS_STORAGE_KEY));
		metadataState.error = '';
		return saved;
	} catch {
		metadataState.error = 'Cannot read session tags: local storage is unavailable.';
		return {};
	}
}

export function isArchived(key: string): boolean {
	return archived.has(key);
}

/** Archive metadata only. A failed save leaves the visible state unchanged. */
export function setArchived(key: string, value: boolean): void {
	if (!isSessionKey(key)) {
		archiveState.error = 'A valid session ID is required to change the archive.';
		return;
	}
	try {
		archived = new Set(persistArchived(window.localStorage, key, value));
		archiveState.error = '';
	} catch {
		archiveState.error = 'Could not save archived sessions. Allow local storage and try again.';
	}
}

export function customTitle(key: string): string | undefined {
	return titles[key];
}

export function sessionTitle(key: string, derived: string): string {
	return titles[key] || derived;
}

/** Local display name override. Empty input restores the derived title. */
export function setCustomTitle(key: string, title: string): boolean {
	if (!isSessionKey(key)) {
		metadataState.error = 'A valid session ID is required to rename this session.';
		return false;
	}
	try {
		titles = persistTitle(window.localStorage, key, title);
		metadataState.error = '';
		return true;
	} catch {
		metadataState.error = 'Could not save the session name. Allow local storage and try again.';
		return false;
	}
}

export function sessionTags(key: string): readonly string[] {
	return tagsBySession[key] ?? EMPTY_TAGS;
}

export function allSessionTags(): string[] {
	return collectTags(tagsBySession);
}

export function setSessionTag(key: string, tag: string, present: boolean): boolean {
	if (!isSessionKey(key)) {
		metadataState.error = 'A valid session ID is required to change tags.';
		return false;
	}
	const normalized = normalizeTag(tag);
	if (!normalized) {
		metadataState.error = `Enter a tag up to ${MAX_TAG_LENGTH} characters without #.`;
		return false;
	}
	try {
		tagsBySession = persistTag(window.localStorage, key, normalized, present);
		metadataState.error = '';
		return true;
	} catch {
		metadataState.error = 'Could not save session tags. Allow local storage and try again.';
		return false;
	}
}

if (typeof window !== 'undefined') {
	window.addEventListener('storage', (event) => {
		if (event.key === ARCHIVE_STORAGE_KEY || event.key === null) archived = readArchived();
		if (event.key === RENAME_STORAGE_KEY || event.key === null) titles = readTitles();
		if (event.key === TAGS_STORAGE_KEY || event.key === null) tagsBySession = readTags();
	});
}

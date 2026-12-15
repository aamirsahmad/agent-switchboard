// Deep links, local-host/mobile detection, and clipboard helpers for opening sessions.

export type EditorId = 'vscode' | 'cursor' | 'zed';
export type TerminalId = 'terminal' | 'iterm' | 'ghostty' | 'wezterm';
export type TerminalPreference = 'auto' | TerminalId;

export interface EditorSpec {
	id: EditorId;
	name: string;
	scheme: string;
}

export const EDITORS: readonly EditorSpec[] = [
	{ id: 'vscode', name: 'VS Code', scheme: 'vscode' },
	{ id: 'cursor', name: 'Cursor', scheme: 'cursor' },
	{ id: 'zed', name: 'Zed', scheme: 'zed' }
];

export const DEFAULT_EDITORS: readonly EditorId[] = ['vscode', 'cursor', 'zed'];

export interface TerminalSpec {
	id: TerminalId;
	name: string;
	supportsResume: boolean;
}

export const TERMINALS: readonly TerminalSpec[] = [
	{ id: 'iterm', name: 'iTerm', supportsResume: true },
	{ id: 'ghostty', name: 'Ghostty', supportsResume: false },
	{ id: 'wezterm', name: 'WezTerm', supportsResume: false },
	{ id: 'terminal', name: 'Terminal', supportsResume: true }
];

export interface TerminalAppStatus {
	id: TerminalId;
	name: string;
	installed: boolean;
	supports_resume: boolean;
}

export interface TerminalAppsResponse {
	supported: boolean;
	apps: TerminalAppStatus[];
}

export interface OpenTerminalResult {
	ok: boolean;
	app: TerminalId;
	name: string;
	resumed: boolean;
}

export function isEditorId(value: unknown): value is EditorId {
	return value === 'vscode' || value === 'cursor' || value === 'zed';
}

export function isTerminalPreference(value: unknown): value is TerminalPreference {
	return (
		value === 'auto' ||
		value === 'terminal' ||
		value === 'iterm' ||
		value === 'ghostty' ||
		value === 'wezterm'
	);
}

export function findEditor(id: EditorId): EditorSpec | undefined {
	return EDITORS.find((editor) => editor.id === id);
}

export function normalizeEditors(list: readonly unknown[]): EditorId[] {
	const out: EditorId[] = [];
	for (const item of list) {
		if (isEditorId(item) && !out.includes(item)) out.push(item);
	}
	return out;
}

export function isValidCwd(cwd: unknown): cwd is string {
	return typeof cwd === 'string' && cwd.startsWith('/') && !/[\x00-\x1f\x7f]/.test(cwd);
}

/**
 * Build an editor URL scheme deep link for an absolute POSIX directory path.
 * Uses `<scheme>://file/<abs-path>` (single slash before root because `cwd` starts with `/`),
 * encoding each path segment so spaces, `#`, `?`, and `%` are preserved safely.
 */
export function editorDeepLink(editor: EditorId, cwd: string): string {
	const spec = findEditor(editor);
	if (!spec) throw new Error('Unknown editor.');
	if (!isValidCwd(cwd)) {
		throw new Error('An absolute working directory is required to open in an editor.');
	}
	const encoded = cwd
		.split('/')
		.map((segment) => encodeURIComponent(segment))
		.join('/');
	return `${spec.scheme}://file${encoded}`;
}

/** True when `hostname` refers to the local machine (loopback). */
export function isLocalHost(hostname: string): boolean {
	let host = hostname.trim().toLowerCase();
	while (host.endsWith('.')) host = host.slice(0, -1);
	if (host.startsWith('[') && host.endsWith(']')) {
		host = host.slice(1, -1);
	}
	if (!host) return false;
	return (
		host === 'localhost' ||
		(host.length > '.localhost'.length && host.endsWith('.localhost')) ||
		host === '127.0.0.1' ||
		host === '::1'
	);
}

export interface ClientEnvironment {
	hostname: string;
	userAgent?: string;
	mobileHint?: boolean;
	coarsePointer?: boolean;
}

export function isMobileBrowser(
	env: Pick<ClientEnvironment, 'userAgent' | 'mobileHint' | 'coarsePointer'>
): boolean {
	if (env.mobileHint === true) return true;
	if (env.userAgent && /Android|iPhone|iPad|iPod|Mobile/i.test(env.userAgent)) return true;
	if (env.coarsePointer === true) return true;
	return false;
}

export function detectClientEnvironment(): ClientEnvironment {
	if (typeof window === 'undefined') return { hostname: '' };
	const nav = navigator as Navigator & { userAgentData?: { mobile?: boolean } };
	const coarsePointer =
		typeof window.matchMedia === 'function'
			? window.matchMedia('(pointer: coarse) and (hover: none)').matches
			: false;
	return {
		hostname: window.location.hostname,
		userAgent: nav.userAgent,
		mobileHint: nav.userAgentData?.mobile,
		coarsePointer
	};
}

export interface OpenCapabilities {
	mobile: boolean;
	local: boolean;
	showTerminal: boolean;
	editors: EditorSpec[];
}

/**
 * Determine which open actions are appropriate for the current browser.
 * Mobile browsers always fall back to copy-only actions. Remote desktop browsers
 * also fall back to copy-only unless the user explicitly enables remote editor links.
 */
export function resolveOpenCapabilities(
	env: ClientEnvironment,
	options: {
		editors: readonly unknown[];
		remoteEditorLinks: boolean;
		serverTerminalSupported?: boolean;
	}
): OpenCapabilities {
	const mobile = isMobileBrowser(env);
	const local = isLocalHost(env.hostname);
	if (mobile) {
		return { mobile: true, local, showTerminal: false, editors: [] };
	}
	const editors =
		local || options.remoteEditorLinks
			? normalizeEditors(options.editors)
					.map((id) => findEditor(id))
					.filter((spec): spec is EditorSpec => spec !== undefined)
			: [];
	const showTerminal = local && options.serverTerminalSupported !== false;
	return { mobile: false, local, showTerminal, editors };
}

export async function copyPath(cwd: string, clipboard?: Pick<Clipboard, 'writeText'>): Promise<void> {
	if (!isValidCwd(cwd)) {
		throw new Error('An absolute working directory is required.');
	}
	if (!clipboard?.writeText) {
		throw new Error('Clipboard unavailable. Open Switchboard over HTTPS or localhost.');
	}
	try {
		await clipboard.writeText(cwd);
	} catch {
		throw new Error('Could not copy the path. Allow clipboard access and try again.');
	}
}

export function openExternalUrl(url: string): void {
	if (typeof document === 'undefined') return;
	const link = document.createElement('a');
	link.href = url;
	link.rel = 'noreferrer';
	link.click();
}

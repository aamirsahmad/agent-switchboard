import { api, type Agent } from '#lib/api.svelte.js';
import type { Preset, PresetChange } from '#lib/presets.js';
import {
	DEFAULT_EDITORS,
	isTerminalPreference,
	normalizeEditors,
	type EditorId,
	type TerminalPreference
} from '#lib/open-in.js';
import { applyTheme, findTheme, type ThemeId } from '#lib/themes.js';

export interface UserConfig {
	theme: ThemeId;
	show_thoughts: boolean;
	show_tools: boolean;
	group_tools: boolean;
	pinned_sessions: string[];
	/** Suggested model IDs per agent, from the server config file. */
	models: Record<Agent, string[]>;
	/** Worktree paths that Switchboard created. */
	worktrees: string[];
	/** Saved composer presets per project identity. */
	presets: Record<string, Preset[]>;
	/** Preferred terminal app for native desktop launch (`auto` or app ID). */
	terminal: TerminalPreference;
	/** Enabled editor deep-link IDs shown in the command palette. */
	editors: EditorId[];
	/** Show editor deep links on non-localhost desktop browsers. */
	remote_editor_links: boolean;
}

export type ConfigPatch = Partial<Omit<UserConfig, 'pinned_sessions' | 'models' | 'worktrees' | 'presets'>> & {
	pin?: { key: string; pinned: boolean };
	preset?: PresetChange;
};

export const DEFAULT_CONFIG: UserConfig = {
	theme: 'system',
	show_thoughts: true,
	show_tools: true,
	group_tools: true,
	pinned_sessions: [],
	models: { claude: [], codex: [], agy: [] },
	worktrees: [],
	presets: {},
	terminal: 'auto',
	editors: [...DEFAULT_EDITORS],
	remote_editor_links: false
};

export const config = $state<UserConfig>({ ...DEFAULT_CONFIG });
export const configState = $state({
	loaded: false,
	saving: false,
	error: ''
});

function assignConfig(next: Partial<UserConfig>) {
	if (next.theme !== undefined) config.theme = findTheme(next.theme).id;
	if (next.show_thoughts !== undefined) config.show_thoughts = next.show_thoughts;
	if (next.show_tools !== undefined) config.show_tools = next.show_tools;
	if (next.group_tools !== undefined) config.group_tools = next.group_tools;
	if (next.pinned_sessions !== undefined) config.pinned_sessions = next.pinned_sessions;
	if (next.models !== undefined) config.models = next.models;
	if (next.worktrees !== undefined) config.worktrees = next.worktrees;
	if (next.presets !== undefined) config.presets = next.presets;
	if (next.terminal !== undefined && isTerminalPreference(next.terminal)) {
		config.terminal = next.terminal;
	}
	if (next.editors !== undefined) config.editors = normalizeEditors(next.editors);
	if (next.remote_editor_links !== undefined) {
		config.remote_editor_links = next.remote_editor_links;
	}
}

let inFlightLoad: Promise<void> | undefined;

export function loadConfig(force = false): Promise<void> {
	if (configState.loaded && !force) return Promise.resolve();
	if (inFlightLoad && !force) return inFlightLoad;
	inFlightLoad = (async () => {
		try {
			const remote = await api<UserConfig>('/config');
			assignConfig(remote);
			applyTheme(config.theme);
			configState.loaded = true;
			configState.error = '';
		} catch (e) {
			configState.error = (e as Error).message;
		} finally {
			inFlightLoad = undefined;
		}
	})();
	return inFlightLoad;
}

let saveSequence = 0;

export async function updateConfig(patch: ConfigPatch): Promise<boolean> {
	const previous: UserConfig = { ...config };
	const sequence = ++saveSequence;

	assignConfig(patch);
	if (patch.theme !== undefined) {
		applyTheme(config.theme);
	}
	configState.saving = true;
	configState.error = '';

	try {
		const saved = await api<UserConfig>('/config', patch);
		if (sequence === saveSequence) {
			assignConfig(saved);
			applyTheme(config.theme);
			configState.loaded = true;
		}
		return true;
	} catch (e) {
		if (sequence === saveSequence) {
			assignConfig(previous);
			applyTheme(config.theme);
			configState.error = (e as Error).message;
		}
		return false;
	} finally {
		if (sequence === saveSequence) {
			configState.saving = false;
		}
	}
}

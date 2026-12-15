import { api } from '#lib/api.svelte.js';
import { applyTheme, findTheme, type ThemeId } from '#lib/themes.js';

export interface UserConfig {
	theme: ThemeId;
	show_thoughts: boolean;
	show_tools: boolean;
	group_tools: boolean;
	pinned_sessions: string[];
}

export type ConfigPatch = Partial<Omit<UserConfig, 'pinned_sessions'>> & {
	pin?: { key: string; pinned: boolean };
};

export const DEFAULT_CONFIG: UserConfig = {
	theme: 'system',
	show_thoughts: true,
	show_tools: true,
	group_tools: true,
	pinned_sessions: []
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

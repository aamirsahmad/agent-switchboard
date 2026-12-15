import type { Agent, Mode, Project } from './api.svelte.js';
import type { Entry } from './sessions.js';

/** Reasoning effort values accepted by each local CLI. */
export const EFFORTS: Record<Agent, readonly string[]> = {
	claude: ['low', 'medium', 'high', 'xhigh', 'max'],
	codex: ['none', 'minimal', 'low', 'medium', 'high', 'xhigh', 'max'],
	agy: ['none', 'low', 'medium', 'high', 'xhigh', 'max']
};

export const ALL_EFFORTS = ['none', 'minimal', 'low', 'medium', 'high', 'xhigh', 'max'] as const;
export const MAX_PRESET_NAME = 64;

const EFFORT_LABELS: Record<string, string> = {
	none: 'No',
	minimal: 'Minimal',
	low: 'Low',
	medium: 'Medium',
	high: 'High',
	xhigh: 'Extra high',
	max: 'Max'
};

const MODE_NAMES: Record<Mode, string> = {
	read: 'Read only',
	edit: 'Edit files',
	full: 'Full access'
};

export interface Preset {
	name: string;
	model?: string;
	effort?: string;
	mode?: Mode;
}

export type PresetChange =
	| { action: 'save'; project: string; preset: Preset }
	| { action: 'delete'; project: string; name: string };

export interface PresetSelection {
	mode: Mode;
	model: string;
	effort: string;
}

export function allowedEfforts(agent?: Agent | null): readonly string[] {
	return agent ? EFFORTS[agent] : [];
}

export function isEffort(value: string, agent?: Agent | null): boolean {
	const list: readonly string[] = agent ? EFFORTS[agent] : ALL_EFFORTS;
	return list.includes(value);
}

export function effortLabel(effort?: string): string {
	if (!effort) return 'Default effort';
	const label = EFFORT_LABELS[effort];
	return label ? `${label} effort` : `${effort} effort`;
}

function isModelId(value: string): boolean {
	return value.length <= 128 && !value.startsWith('-') && /^[A-Za-z0-9._:/@[\]-]+$/.test(value);
}

export function buildPreset(name: string, selection: PresetSelection): Preset | null {
	const trimmed = name.trim();
	if (!trimmed || trimmed.length > MAX_PRESET_NAME || /[\x00-\x1f\x7f]/.test(trimmed)) return null;
	const model = selection.model.trim();
	if (model && !isModelId(model)) return null;
	const effort = selection.effort.trim();
	if (effort && !isEffort(effort)) return null;
	const preset: Preset = { name: trimmed, mode: selection.mode };
	if (model) preset.model = model;
	if (effort) preset.effort = effort;
	return preset;
}

export function applyPreset(
	preset: Preset,
	agent?: Agent | null
): { changes: { mode?: Mode; model: string; effort: string }; unsupportedEffort?: string } {
	const model = preset.model && isModelId(preset.model) ? preset.model : '';
	let effort = '';
	let unsupportedEffort: string | undefined;
	if (preset.effort) {
		if (agent ? isEffort(preset.effort, agent) : isEffort(preset.effort)) {
			effort = preset.effort;
		} else {
			unsupportedEffort = preset.effort;
		}
	}
	const changes: { mode?: Mode; model: string; effort: string } = { model, effort };
	if (preset.mode) changes.mode = preset.mode;
	return { changes, unsupportedEffort };
}

export function matchesPreset(preset: Preset, selection: PresetSelection): boolean {
	if (preset.mode !== undefined && preset.mode !== selection.mode) return false;
	return (preset.model ?? '') === selection.model.trim() && (preset.effort ?? '') === selection.effort;
}

export function presetSummary(preset: Preset): string {
	const parts: string[] = [];
	if (preset.mode) parts.push(MODE_NAMES[preset.mode]);
	if (preset.model) parts.push(preset.model);
	if (preset.effort) parts.push(effortLabel(preset.effort));
	return parts.join(' · ') || 'Default';
}

function trimSlashes(path: string): string {
	const trimmed = path.trim();
	return trimmed.length > 1 ? trimmed.replace(/\/+$/, '') || '/' : trimmed;
}

function shortHome(path: string): string {
	return path.replace(/^\/(Users|home)\/[^/]+/, '~');
}

/** Reuse known session project metadata when a typed cwd matches an existing session. */
export function findProjectForCwd(entries: readonly Entry[] | undefined, cwd: string): Project | undefined {
	const target = trimSlashes(cwd);
	if (!target || !entries?.length) return undefined;
	for (const entry of entries) {
		if (!entry.project || !entry.cwd) continue;
		const full = trimSlashes(entry.cwd);
		if (full === target || shortHome(full) === target) return entry.project;
		if (entry.project.worktree) {
			const wt = trimSlashes(entry.project.worktree);
			if (wt === target || shortHome(wt) === target) return entry.project;
		}
	}
	return undefined;
}

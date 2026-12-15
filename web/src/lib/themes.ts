// Theme definitions sourced from https://github.com/aamirsahmad/mnemoloom

export interface ThemePalette {
	light: boolean;
	bg: string;
	bgSel: string;
	border: string;
	fg: string;
	dim: string;
	accent: string;
	matched: string;
	claude: string;
	codex: string;
	agy: string;
	warn: string;
}

export interface ThemeDefinition {
	id: ThemeId;
	name: string;
	mode: 'system' | 'dark' | 'light';
	palette?: ThemePalette;
}

export const THEMES = [
	{ id: 'system', name: 'System', mode: 'system', palette: undefined },
	{
		id: 'github-dark',
		name: 'GitHub Dark',
		mode: 'dark',
		palette: {
			light: false,
			bg: '#0d1117',
			bgSel: '#161b22',
			border: '#30363d',
			fg: '#e6edf3',
			dim: '#8b949e',
			accent: '#58a6ff',
			matched: '#d29922',
			claude: '#f0883e',
			codex: '#39c5cf',
			agy: '#79c0ff',
			warn: '#f85149'
		}
	},
	{
		id: 'github-light',
		name: 'GitHub Light',
		mode: 'light',
		palette: {
			light: true,
			bg: '#ffffff',
			bgSel: '#eaeef2',
			border: '#d0d7de',
			fg: '#1f2328',
			dim: '#656d76',
			accent: '#0969da',
			matched: '#bf8700',
			claude: '#bc4c00',
			codex: '#1b7c83',
			agy: '#0550ae',
			warn: '#cf222e'
		}
	},
	{
		id: 'gruvbox-dark',
		name: 'Gruvbox Dark',
		mode: 'dark',
		palette: {
			light: false,
			bg: '#1d2021',
			bgSel: '#32302f',
			border: '#504945',
			fg: '#ebdbb2',
			dim: '#a89984',
			accent: '#fabd2f',
			matched: '#fe8019',
			claude: '#fe8019',
			codex: '#83a598',
			agy: '#7cb8ff',
			warn: '#fb4934'
		}
	},
	{
		id: 'gruvbox-light',
		name: 'Gruvbox Light',
		mode: 'light',
		palette: {
			light: true,
			bg: '#fbf1c7',
			bgSel: '#ebdbb2',
			border: '#bdae93',
			fg: '#3c3836',
			dim: '#7c6f64',
			accent: '#b57614',
			matched: '#af3a03',
			claude: '#af3a03',
			codex: '#427b58',
			agy: '#076678',
			warn: '#9d0006'
		}
	},
	{
		id: 'nord',
		name: 'Nord',
		mode: 'dark',
		palette: {
			light: false,
			bg: '#2e3440',
			bgSel: '#3b4252',
			border: '#4c566a',
			fg: '#eceff4',
			dim: '#7b88a1',
			accent: '#88c0d0',
			matched: '#ebcb8b',
			claude: '#d08770',
			codex: '#8fbcbb',
			agy: '#81a1c1',
			warn: '#bf616a'
		}
	},
	{
		id: 'one-dark',
		name: 'One Dark',
		mode: 'dark',
		palette: {
			light: false,
			bg: '#282c34',
			bgSel: '#3e4451',
			border: '#4b5263',
			fg: '#abb2bf',
			dim: '#7f848e',
			accent: '#61afef',
			matched: '#e5c07b',
			claude: '#d19a66',
			codex: '#56b6c2',
			agy: '#61afef',
			warn: '#e06c75'
		}
	},
	{
		id: 'catppuccin-mocha',
		name: 'Catppuccin Mocha',
		mode: 'dark',
		palette: {
			light: false,
			bg: '#1e1e2e',
			bgSel: '#313244',
			border: '#45475a',
			fg: '#cdd6f4',
			dim: '#7f849c',
			accent: '#cba6f7',
			matched: '#fab387',
			claude: '#fab387',
			codex: '#94e2d5',
			agy: '#89b4fa',
			warn: '#f38ba8'
		}
	},
	{
		id: 'catppuccin-macchiato',
		name: 'Catppuccin Macchiato',
		mode: 'dark',
		palette: {
			light: false,
			bg: '#24273a',
			bgSel: '#363a4f',
			border: '#494d64',
			fg: '#cad3f5',
			dim: '#8087a2',
			accent: '#c6a0f6',
			matched: '#f5a97f',
			claude: '#f5a97f',
			codex: '#8bd5ca',
			agy: '#8aadf4',
			warn: '#ed8796'
		}
	},
	{
		id: 'catppuccin-frappe',
		name: 'Catppuccin Frappé',
		mode: 'dark',
		palette: {
			light: false,
			bg: '#303446',
			bgSel: '#414559',
			border: '#51576d',
			fg: '#c6d0f5',
			dim: '#838ba7',
			accent: '#ca9ee6',
			matched: '#ef9f76',
			claude: '#ef9f76',
			codex: '#81c8be',
			agy: '#8caaee',
			warn: '#e78284'
		}
	},
	{
		id: 'catppuccin-latte',
		name: 'Catppuccin Latte',
		mode: 'light',
		palette: {
			light: true,
			bg: '#eff1f5',
			bgSel: '#ccd0da',
			border: '#bcc0cc',
			fg: '#4c4f69',
			dim: '#8c8fa1',
			accent: '#8839ef',
			matched: '#fe640b',
			claude: '#fe640b',
			codex: '#179299',
			agy: '#1e66f5',
			warn: '#d20f39'
		}
	},
	{
		id: 'dracula',
		name: 'Dracula',
		mode: 'dark',
		palette: {
			light: false,
			bg: '#282a36',
			bgSel: '#44475a',
			border: '#565970',
			fg: '#f8f8f2',
			dim: '#7b85b4',
			accent: '#bd93f9',
			matched: '#ffb86c',
			claude: '#ffb86c',
			codex: '#8be9fd',
			agy: '#bd93f9',
			warn: '#ff5555'
		}
	},
	{
		id: 'tokyo-night',
		name: 'Tokyo Night',
		mode: 'dark',
		palette: {
			light: false,
			bg: '#1a1b26',
			bgSel: '#292e42',
			border: '#3b4261',
			fg: '#c0caf5',
			dim: '#737aa2',
			accent: '#7aa2f7',
			matched: '#ff9e64',
			claude: '#ff9e64',
			codex: '#7dcfff',
			agy: '#2ac3de',
			warn: '#f7768e'
		}
	},
	{
		id: 'tokyo-night-storm',
		name: 'Tokyo Night Storm',
		mode: 'dark',
		palette: {
			light: false,
			bg: '#24283b',
			bgSel: '#2f354f',
			border: '#414868',
			fg: '#c0caf5',
			dim: '#737aa2',
			accent: '#7aa2f7',
			matched: '#ff9e64',
			claude: '#ff9e64',
			codex: '#7dcfff',
			agy: '#2ac3de',
			warn: '#f7768e'
		}
	},
	{
		id: 'tokyo-night-day',
		name: 'Tokyo Night Day',
		mode: 'light',
		palette: {
			light: true,
			bg: '#e1e2e7',
			bgSel: '#c4c8da',
			border: '#a8aecb',
			fg: '#3760bf',
			dim: '#848cb5',
			accent: '#2e7de9',
			matched: '#b15c00',
			claude: '#b15c00',
			codex: '#007197',
			agy: '#188092',
			warn: '#f52a65'
		}
	},
	{
		id: 'solarized-dark',
		name: 'Solarized Dark',
		mode: 'dark',
		palette: {
			light: false,
			bg: '#002b36',
			bgSel: '#073642',
			border: '#2c4f58',
			fg: '#93a1a1',
			dim: '#657b83',
			accent: '#b58900',
			matched: '#cb4b16',
			claude: '#cb4b16',
			codex: '#2aa198',
			agy: '#268bd2',
			warn: '#dc322f'
		}
	},
	{
		id: 'solarized-light',
		name: 'Solarized Light',
		mode: 'light',
		palette: {
			light: true,
			bg: '#fdf6e3',
			bgSel: '#eee8d5',
			border: '#93a1a1',
			fg: '#586e75',
			dim: '#93a1a1',
			accent: '#b58900',
			matched: '#cb4b16',
			claude: '#cb4b16',
			codex: '#2aa198',
			agy: '#268bd2',
			warn: '#dc322f'
		}
	},
	{
		id: 'everforest-dark',
		name: 'Everforest Dark',
		mode: 'dark',
		palette: {
			light: false,
			bg: '#2d353b',
			bgSel: '#3d484d',
			border: '#475258',
			fg: '#d3c6aa',
			dim: '#859289',
			accent: '#dbbc7f',
			matched: '#e69875',
			claude: '#e69875',
			codex: '#7fbbb3',
			agy: '#83c092',
			warn: '#e67e80'
		}
	},
	{
		id: 'everforest-light',
		name: 'Everforest Light',
		mode: 'light',
		palette: {
			light: true,
			bg: '#fdf6e3',
			bgSel: '#efebd4',
			border: '#e0dcc7',
			fg: '#5c6a72',
			dim: '#939f91',
			accent: '#dfa000',
			matched: '#f57d26',
			claude: '#f57d26',
			codex: '#3a94c5',
			agy: '#35a77c',
			warn: '#f85552'
		}
	},
	{
		id: 'rose-pine',
		name: 'Rosé Pine',
		mode: 'dark',
		palette: {
			light: false,
			bg: '#191724',
			bgSel: '#26233a',
			border: '#403d52',
			fg: '#e0def4',
			dim: '#908caa',
			accent: '#c4a7e7',
			matched: '#f6c177',
			claude: '#f6c177',
			codex: '#9ccfd8',
			agy: '#c4a7e7',
			warn: '#eb6f92'
		}
	},
	{
		id: 'rose-pine-moon',
		name: 'Rosé Pine Moon',
		mode: 'dark',
		palette: {
			light: false,
			bg: '#232136',
			bgSel: '#393552',
			border: '#44415a',
			fg: '#e0def4',
			dim: '#908caa',
			accent: '#c4a7e7',
			matched: '#f6c177',
			claude: '#f6c177',
			codex: '#9ccfd8',
			agy: '#c4a7e7',
			warn: '#eb6f92'
		}
	},
	{
		id: 'rose-pine-dawn',
		name: 'Rosé Pine Dawn',
		mode: 'light',
		palette: {
			light: true,
			bg: '#faf4ed',
			bgSel: '#f2e9e1',
			border: '#dfdad9',
			fg: '#575279',
			dim: '#9893a5',
			accent: '#907aa9',
			matched: '#ea9d34',
			claude: '#ea9d34',
			codex: '#56949f',
			agy: '#907aa9',
			warn: '#b4637a'
		}
	},
	{
		id: 'kanagawa',
		name: 'Kanagawa',
		mode: 'dark',
		palette: {
			light: false,
			bg: '#1f1f28',
			bgSel: '#2a2a37',
			border: '#54546d',
			fg: '#dcd7ba',
			dim: '#727169',
			accent: '#e6c384',
			matched: '#ffa066',
			claude: '#ffa066',
			codex: '#7fb4ca',
			agy: '#7e9cd8',
			warn: '#e46876'
		}
	},
	{
		id: 'monokai',
		name: 'Monokai',
		mode: 'dark',
		palette: {
			light: false,
			bg: '#272822',
			bgSel: '#3e3d32',
			border: '#49483e',
			fg: '#f8f8f2',
			dim: '#90908a',
			accent: '#e6db74',
			matched: '#fd971f',
			claude: '#fd971f',
			codex: '#66d9ef',
			agy: '#78dce8',
			warn: '#f92672'
		}
	},
	{
		id: 'ayu-dark',
		name: 'Ayu Dark',
		mode: 'dark',
		palette: {
			light: false,
			bg: '#0b0e14',
			bgSel: '#1b1f29',
			border: '#2d3240',
			fg: '#bfbdb6',
			dim: '#6c7380',
			accent: '#e6b450',
			matched: '#ff8f40',
			claude: '#ff8f40',
			codex: '#95e6cb',
			agy: '#59c2ff',
			warn: '#f07178'
		}
	}
] as const satisfies readonly {
	id: string;
	name: string;
	mode: 'system' | 'dark' | 'light';
	palette?: ThemePalette;
}[];

export type ThemeId = (typeof THEMES)[number]['id'];

export const THEME_CACHE_KEY = 'sb_theme_cache';

const THEME_CSS_KEYS = [
	'--background',
	'--foreground',
	'--card',
	'--card-foreground',
	'--popover',
	'--popover-foreground',
	'--primary',
	'--primary-foreground',
	'--secondary',
	'--secondary-foreground',
	'--muted',
	'--muted-foreground',
	'--accent',
	'--accent-foreground',
	'--destructive',
	'--destructive-foreground',
	'--border',
	'--input',
	'--ring',
	'--agent-claude',
	'--agent-codex',
	'--agent-agy',
	'--search-hit-bg',
	'--search-hit-fg'
] as const;

function relativeLuminance(hex: string): number {
	const clean = hex.replace('#', '');
	const channels = [0, 2, 4].map((offset) => {
		const value = parseInt(clean.slice(offset, offset + 2), 16) / 255;
		return value <= 0.03928 ? value / 12.92 : Math.pow((value + 0.055) / 1.055, 2.4);
	});
	return 0.2126 * channels[0] + 0.7152 * channels[1] + 0.0722 * channels[2];
}

function contrastRatio(hexA: string, hexB: string): number {
	const lumA = relativeLuminance(hexA);
	const lumB = relativeLuminance(hexB);
	const lighter = Math.max(lumA, lumB);
	const darker = Math.min(lumA, lumB);
	return (lighter + 0.05) / (darker + 0.05);
}

function pickForeground(bgHex: string, darkFallback: string): string {
	return contrastRatio(bgHex, '#ffffff') >= contrastRatio(bgHex, darkFallback)
		? '#ffffff'
		: darkFallback;
}

export function themeCssVars(palette: ThemePalette): Record<string, string> {
	const darkCandidate = palette.light ? '#111111' : palette.bg;
	const primaryFg = pickForeground(palette.accent, darkCandidate);
	const destructiveFg = pickForeground(palette.warn, darkCandidate);
	return {
		'--background': palette.bg,
		'--foreground': palette.fg,
		'--card': palette.bgSel,
		'--card-foreground': palette.fg,
		'--popover': palette.bgSel,
		'--popover-foreground': palette.fg,
		'--primary': palette.accent,
		'--primary-foreground': primaryFg,
		'--secondary': palette.bgSel,
		'--secondary-foreground': palette.fg,
		'--muted': palette.bgSel,
		'--muted-foreground': palette.dim,
		'--accent': palette.bgSel,
		'--accent-foreground': palette.fg,
		'--destructive': palette.warn,
		'--destructive-foreground': destructiveFg,
		'--border': palette.border,
		'--input': palette.border,
		'--ring': palette.accent,
		'--agent-claude': palette.claude,
		'--agent-codex': palette.codex,
		'--agent-agy': palette.agy,
		'--search-hit-bg': `color-mix(in srgb, ${palette.matched} ${palette.light ? '26%' : '32%'}, transparent)`,
		'--search-hit-fg': palette.fg
	};
}

export function findTheme(id: string): ThemeDefinition {
	return THEMES.find((theme) => theme.id === id) ?? THEMES[0];
}

function setThemeColorMeta(color: string) {
	const metas = document.querySelectorAll('meta[name="theme-color"]');
	for (const meta of metas) {
		meta.setAttribute('content', color);
	}
}

let activeThemeId: ThemeId = 'system';
let mediaListenerBound = false;

function syncSystemScheme() {
	if (activeThemeId !== 'system') return;
	const isDark = matchMedia('(prefers-color-scheme: dark)').matches;
	document.documentElement.classList.toggle('dark', isDark);
	setThemeColorMeta(isDark ? '#0a0a0a' : '#ffffff');
}

export function applyTheme(id: string) {
	if (typeof document === 'undefined') return;
	const theme = findTheme(id);
	activeThemeId = theme.id;

	if (!mediaListenerBound) {
		mediaListenerBound = true;
		matchMedia('(prefers-color-scheme: dark)').addEventListener('change', syncSystemScheme);
	}

	const root = document.documentElement;
	if (!theme.palette) {
		for (const key of THEME_CSS_KEYS) {
			root.style.removeProperty(key);
		}
		syncSystemScheme();
		try {
			localStorage.removeItem(THEME_CACHE_KEY);
		} catch {
			// Ignore storage failures in restricted browsing contexts.
		}
		return;
	}

	const vars = themeCssVars(theme.palette);
	for (const [key, value] of Object.entries(vars)) {
		root.style.setProperty(key, value);
	}
	root.classList.toggle('dark', !theme.palette.light);
	setThemeColorMeta(theme.palette.bg);

	try {
		localStorage.setItem(
			THEME_CACHE_KEY,
			JSON.stringify({
				id: theme.id,
				light: theme.palette.light,
				bg: theme.palette.bg,
				vars
			})
		);
	} catch {
		// Ignore storage failures in restricted browsing contexts.
	}
}

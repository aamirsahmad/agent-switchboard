import tailwindcss from '@tailwindcss/vite';
import adapter from '@sveltejs/adapter-static';
import { sveltekit } from '@sveltejs/kit/vite';
import { defineConfig } from 'vite';

export default defineConfig({
	plugins: [
		tailwindcss(),
		sveltekit({
			compilerOptions: {
				// Force runes mode for the project, except for libraries. Can be removed in svelte 6.
				runes: ({ filename }) =>
					filename.split(/[/\\]/).includes('node_modules') ? undefined : true
			},
			// The app is a single-page app. The Rust server sends 200.html for each unknown path.
			adapter: adapter({ fallback: '200.html' })
		})
	],
	server: {
		// In development, send API calls to the Rust server.
		proxy: { '/api': 'http://127.0.0.1:7433' }
	}
});

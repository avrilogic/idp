import adapter from '@sveltejs/adapter-static';
import { sveltekit } from '@sveltejs/kit/vite';
import { vitePreprocess } from '@sveltejs/vite-plugin-svelte';
import tailwindcss from '@tailwindcss/vite';
import { defineConfig } from 'vitest/config';

// The backend listens on 8860; the dev server forwards the API to it.
const backend = process.env.IDP_BACKEND ?? 'http://localhost:8860';

export default defineConfig({
	plugins: [
		tailwindcss(),
		sveltekit({
			preprocess: vitePreprocess(),
			// A pure SPA: the backend serves build/ and falls back to index.html.
			adapter: adapter({ pages: 'build', assets: 'build', fallback: 'index.html', strict: true })
		})
	],
	// A small file in the CSS itself would be refused: font-src is 'self'.
	build: { assetsInlineLimit: (file) => (file.endsWith('.woff2') ? false : undefined) },
	server: {
		proxy: {
			'/idp.v1.': { target: backend, changeOrigin: false },
			'/oauth/': { target: backend, changeOrigin: false },
			'/.well-known/': { target: backend, changeOrigin: false }
		}
	},
	test: {
		projects: [
			{ extends: true, test: { name: 'unit', include: ['src/**/*.test.ts'] } },
			{
				// The contract against a running backend (tests/api/setup.ts starts it).
				extends: true,
				test: {
					name: 'api',
					include: ['tests/api/**/*.test.ts'],
					globalSetup: ['tests/api/setup.ts'],
					testTimeout: 20_000
				}
			},
			{
				// The built app in the Chrome that is installed here; not in CI.
				extends: true,
				test: {
					name: 'browser',
					include: ['tests/browser/**/*.test.ts'],
					globalSetup: ['tests/browser/setup.ts'],
					testTimeout: 60_000,
					hookTimeout: 20_000
				}
			}
		]
	}
});

// @ts-check
import { defineConfig } from 'astro/config';
import cloudflare from '@astrojs/cloudflare';
import sitemap from '@astrojs/sitemap';

// https://astro.build/config
export default defineConfig({
	site: 'https://trazium.ai',

	/* Static by default — every marketing page prerenders. The lead-magnet
	   endpoint opts into the server with `export const prerender = false`,
	   which is why this runs on a Worker rather than plain static assets. */
	output: 'static',
	adapter: cloudflare({ imageService: 'compile' }),

	i18n: {
		locales: ['en', 'es'],
		defaultLocale: 'en',
		routing: {
			prefixDefaultLocale: false,
		},
	},

	integrations: [
		sitemap({
			// The blog indexes are server-rendered, so the integration cannot
			// crawl them. Individual posts live in /sitemap-blog.xml.
			customPages: [
				'https://trazium.ai/blog',
				'https://trazium.ai/es/blog',
			],
			i18n: {
				defaultLocale: 'en',
				locales: { en: 'en', es: 'es-ES' },
			},
			filter: (page) => !page.includes('/downloads/'),
		}),
	],
});

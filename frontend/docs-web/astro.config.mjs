// @ts-check
import { defineConfig } from 'astro/config';
import starlight from '@astrojs/starlight';

// https://astro.build/config
export default defineConfig({
	site: 'https://trazium.dev',

	integrations: [
		starlight({
			title: 'Trazium docs',
			description:
				'Reference for the Trazium API, CLI, application and MCP server: content-addressed definitions, an append-only hash chain, and human oversight recorded as evidence.',
			logo: {
				src: './src/assets/logo.png',
				alt: 'Trazium',
			},
			favicon: '/favicon-96x96.png',
			customCss: ['./src/styles/trazium.css'],

			// Persistent links back to the marketing site and the application.
			components: {
				SocialIcons: './src/components/HeaderLinks.astro',
			},

			defaultLocale: 'root',
			locales: {
				root: { label: 'English', lang: 'en' },
				es: { label: 'Español', lang: 'es' },
			},

			lastUpdated: false,
			pagination: true,

			head: [
				// Starlight does not emit alternates, so each page declares its
				// counterpart in the other locale.
				{
					tag: 'link',
					attrs: { rel: 'alternate', hreflang: 'en', href: 'https://trazium.dev/' },
				},
				{
					tag: 'link',
					attrs: { rel: 'alternate', hreflang: 'es', href: 'https://trazium.dev/es/' },
				},
				{
					tag: 'link',
					attrs: { rel: 'alternate', hreflang: 'x-default', href: 'https://trazium.dev/' },
				},
				{
					tag: 'script',
					attrs: { type: 'application/ld+json' },
					content: JSON.stringify({"@context": "https://schema.org", "@graph": [{"@type": "Organization", "@id": "https://trazium.ai/#organization", "name": "Trazium", "url": "https://trazium.ai/", "logo": "https://trazium.ai/web-app-manifest-512x512.png", "email": "hello@trazium.ai", "sameAs": ["https://trazium.dev", "https://trazium.app"]}, {"@type": "WebSite", "@id": "https://trazium.dev/#website", "url": "https://trazium.dev/", "name": "Trazium documentation", "publisher": {"@id": "https://trazium.ai/#organization"}}, {"@type": "TechArticle", "@id": "https://trazium.dev/#techarticle", "name": "Trazium API, CLI, application and MCP reference", "description": "Content-addressed definitions, an append-only hash chain, and human oversight recorded as evidence.", "publisher": {"@id": "https://trazium.ai/#organization"}, "isPartOf": {"@id": "https://trazium.dev/#website"}}]}),
				},
				{ tag: 'link', attrs: { rel: 'preconnect', href: 'https://fonts.googleapis.com' } },
				{
					tag: 'link',
					attrs: {
						rel: 'preconnect',
						href: 'https://fonts.gstatic.com',
						crossorigin: true,
					},
				},
				{
					tag: 'link',
					attrs: {
						rel: 'stylesheet',
						href: 'https://fonts.googleapis.com/css2?family=Archivo:wdth,wght@62..125,100..900&family=Spline+Sans+Mono:wght@300..700&display=swap',
					},
				},
			],

			sidebar: [
				{
					label: 'Start here',
					translations: { es: 'Empezar' },
					items: ['start/what-is-trazium', 'start/installation', 'start/quickstart'],
				},
				{
					label: 'Concepts',
					translations: { es: 'Conceptos' },
					items: [
						'concepts/chain',
						'concepts/definitions',
						'concepts/runs',
						'concepts/oversight',
						'concepts/secrets',
						'concepts/tenancy',
						'concepts/evidence',
					],
				},
				{
					label: 'Build workflows',
					translations: { es: 'Construir flujos' },
					items: [
						'build/workflow-file',
						'build/expressions',
						'build/nodes',
						'build/code-nodes',
						'build/environments',
					],
				},
				{
					label: 'Govern',
					translations: { es: 'Gobernar' },
					items: ['govern/eu-ai-act'],
				},
				{
					label: 'Operate',
					translations: { es: 'Operar' },
					items: ['operate/limits', 'operate/security', 'operate/log-export'],
				},
				{
					label: 'Guides',
					translations: { es: 'Guías' },
					items: ['guides/ci-cd', 'guides/migrating'],
				},
				{
					label: 'CLI',
					items: ['cli/reference'],
				},
				{
					label: 'API',
					items: ['api/overview', 'api/reference', 'api/events', 'api/webhooks'],
				},
				{
					label: 'Application',
					translations: { es: 'Aplicación' },
					items: ['ui/guide'],
				},
				{
					label: 'MCP',
					items: ['mcp/server'],
				},
				{
					label: 'Reference',
					translations: { es: 'Referencia' },
					items: ['reference/glossary'],
				},
			],
		}),
	],
});

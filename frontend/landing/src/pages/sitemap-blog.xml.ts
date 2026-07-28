import type { APIRoute } from 'astro';
import { listPosts } from '../lib/blog';

/* Blog posts are read from the database at request time, so the static
   sitemap integration cannot see them. This enumerates them instead, with
   hreflang alternates pairing each post to its translation. */
export const prerender = false;

const SITE = 'https://trazium.ai';

const escape = (value: string) =>
	value
		.replace(/&/g, '&amp;')
		.replace(/</g, '&lt;')
		.replace(/>/g, '&gt;')
		.replace(/"/g, '&quot;');

export const GET: APIRoute = async () => {
	const [en, es] = await Promise.all([listPosts('en'), listPosts('es')]);

	// Pair translations so each URL can declare its alternate.
	const esByKey = new Map(
		es.filter((p) => p.translationKey).map((p) => [p.translationKey as string, p.slug]),
	);
	const enByKey = new Map(
		en.filter((p) => p.translationKey).map((p) => [p.translationKey as string, p.slug]),
	);

	const entries = [
		...en.map((post) => ({
			loc: `${SITE}/blog/${post.slug}`,
			lastmod: post.publishedAt,
			alt: post.translationKey ? esByKey.get(post.translationKey) : undefined,
			altPrefix: '/es/blog/',
			altLang: 'es',
			selfLang: 'en',
		})),
		...es.map((post) => ({
			loc: `${SITE}/es/blog/${post.slug}`,
			lastmod: post.publishedAt,
			alt: post.translationKey ? enByKey.get(post.translationKey) : undefined,
			altPrefix: '/blog/',
			altLang: 'en',
			selfLang: 'es',
		})),
	];

	const body = `<?xml version="1.0" encoding="UTF-8"?>
<urlset xmlns="http://www.sitemaps.org/schemas/sitemap/0.9" xmlns:xhtml="http://www.w3.org/1999/xhtml">
${entries
	.map(
		(e) => `  <url>
    <loc>${escape(e.loc)}</loc>
    <lastmod>${new Date(e.lastmod).toISOString()}</lastmod>${
			e.alt
				? `
    <xhtml:link rel="alternate" hreflang="${e.altLang}" href="${escape(`${SITE}${e.altPrefix}${e.alt}`)}"/>
    <xhtml:link rel="alternate" hreflang="${e.selfLang}" href="${escape(e.loc)}"/>`
				: ''
		}
  </url>`,
	)
	.join('\n')}
</urlset>
`;

	return new Response(body, {
		headers: {
			'content-type': 'application/xml; charset=utf-8',
			// Posts change rarely; a short edge cache keeps the database quiet.
			'cache-control': 'public, max-age=3600',
		},
	});
};

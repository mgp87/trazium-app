import { sql } from './db';
import type { Locale } from '../i18n';

/* Queries against the shared blog schema (db/init_blog.sql). Language is a
   column, not a directory: `language` says what a post is written in, and
   `translation_key` links a post to its counterpart in the other language. */

export interface PostSummary {
	slug: string;
	title: string;
	description: string;
	publishedAt: string;
	readingMinutes: number;
	translationKey: string | null;
	authorName: string;
	tags: { slug: string; name: string }[];
}

export interface Post extends PostSummary {
	contentHtml: string;
	takeawayHtml: string | null;
	seoTitle: string | null;
	canonicalUrl: string | null;
	ogImageUrl: string | null;
	robots: string;
	modifiedAt: string;
	authorHeadline: string | null;
}

export interface Tag {
	slug: string;
	name: string;
	count: number;
}

export interface PostFilters {
	/** Free-text match on the title. */
	q?: string;
	tag?: string;
	/** Inclusive ISO dates. */
	from?: string;
	to?: string;
}

type Row = Record<string, any>;

const toSummary = (row: Row): PostSummary => ({
	slug: row.slug,
	title: row.title,
	description: row.description,
	publishedAt:
		row.published_at instanceof Date
			? row.published_at.toISOString()
			: String(row.published_at),
	readingMinutes: Number(row.reading_minutes ?? 1),
	translationKey: row.translation_key ?? null,
	authorName: row.author_name ?? '',
	tags: Array.isArray(row.tags) ? row.tags.filter((t: unknown) => t && (t as Tag).slug) : [],
});

/** Published posts in one language, newest first, with optional filters. */
export async function listPosts(
	lang: Locale,
	filters: PostFilters = {},
): Promise<PostSummary[]> {
	const db = await sql();
	if (!db) return [];

	const q = filters.q?.trim() ? `%${filters.q.trim()}%` : null;
	const tag = filters.tag?.trim() || null;
	const from = filters.from?.trim() || null;
	const to = filters.to?.trim() || null;

	try {
		const rows = (await db`
			select
				p.slug, p.title, p.description, p.published_at,
				p.reading_minutes, p.translation_key,
				a.name as author_name,
				coalesce(
					(
						select json_agg(json_build_object('slug', t.slug, 'name', t.name) order by t.name)
						from blog_post_tags pt
						join blog_tags t on t.id = pt.tag_id
						where pt.post_id = p.id
					),
					'[]'::json
				) as tags
			from blog_posts p
			join blog_authors a on a.id = p.author_id
			where p.status = 'published'
				and p.language = ${lang}
				and p.published_at <= now()
				and (${q}::text is null or p.title ilike ${q})
				and (${from}::date is null or p.published_at >= ${from}::date)
				and (${to}::date is null or p.published_at < (${to}::date + interval '1 day'))
				and (
					${tag}::text is null
					or exists (
						select 1
						from blog_post_tags pt
						join blog_tags t on t.id = pt.tag_id
						where pt.post_id = p.id and t.slug = ${tag}
					)
				)
			order by p.published_at desc
		`) as Row[];
		return rows.map(toSummary);
	} catch (error) {
		console.error('listPosts failed', error);
		return [];
	}
}

export async function getPost(lang: Locale, slug: string): Promise<Post | null> {
	const db = await sql();
	if (!db) return null;

	try {
		const rows = (await db`
			select
				p.slug, p.title, p.description, p.published_at, p.modified_at,
				p.reading_minutes, p.translation_key, p.content_html,
				p.takeaway_html, p.seo_title, p.canonical_url, p.og_image_url, p.robots,
				a.name as author_name, a.headline, a.headline_es,
				coalesce(
					(
						select json_agg(json_build_object('slug', t.slug, 'name', t.name) order by t.name)
						from blog_post_tags pt
						join blog_tags t on t.id = pt.tag_id
						where pt.post_id = p.id
					),
					'[]'::json
				) as tags
			from blog_posts p
			join blog_authors a on a.id = p.author_id
			where p.status = 'published'
				and p.language = ${lang}
				and p.slug = ${slug}
				and p.published_at <= now()
			limit 1
		`) as Row[];

		const row = rows[0];
		if (!row) return null;

		return {
			...toSummary(row),
			contentHtml: row.content_html,
			takeawayHtml: row.takeaway_html ?? null,
			seoTitle: row.seo_title ?? null,
			canonicalUrl: row.canonical_url ?? null,
			ogImageUrl: row.og_image_url ?? null,
			robots: row.robots ?? 'index, follow',
			modifiedAt:
				row.modified_at instanceof Date
					? row.modified_at.toISOString()
					: String(row.modified_at),
			authorHeadline: (lang === 'es' ? row.headline_es : row.headline) ?? row.headline ?? null,
		};
	} catch (error) {
		console.error('getPost failed', error);
		return null;
	}
}

/** The slug of this post's counterpart in the other language, if one exists. */
export async function translationSlug(
	translationKey: string | null,
	otherLang: Locale,
): Promise<string | null> {
	if (!translationKey) return null;
	const db = await sql();
	if (!db) return null;
	try {
		const rows = (await db`
			select slug from blog_posts
			where status = 'published'
				and language = ${otherLang}
				and translation_key = ${translationKey}
			limit 1
		`) as Row[];
		return rows[0]?.slug ?? null;
	} catch (error) {
		console.error('translationSlug failed', error);
		return null;
	}
}

/** Tags that actually have published posts in this language, with counts. */
export async function listTags(lang: Locale): Promise<Tag[]> {
	const db = await sql();
	if (!db) return [];
	try {
		const rows = (await db`
			select t.slug, t.name, count(*)::int as count
			from blog_tags t
			join blog_post_tags pt on pt.tag_id = t.id
			join blog_posts p on p.id = pt.post_id
			where p.status = 'published'
				and p.language = ${lang}
				and p.published_at <= now()
			group by t.slug, t.name
			order by count desc, t.name asc
		`) as Row[];
		return rows.map((r) => ({ slug: r.slug, name: r.name, count: Number(r.count) }));
	} catch (error) {
		console.error('listTags failed', error);
		return [];
	}
}

/** Distinct years with published posts, for the date filter. */
export async function listYears(lang: Locale): Promise<number[]> {
	const db = await sql();
	if (!db) return [];
	try {
		const rows = (await db`
			select distinct extract(year from published_at)::int as year
			from blog_posts
			where status = 'published'
				and language = ${lang}
				and published_at <= now()
			order by year desc
		`) as Row[];
		return rows.map((r) => Number(r.year));
	} catch (error) {
		console.error('listYears failed', error);
		return [];
	}
}

create extension if not exists pgcrypto;

create extension if not exists citext;

-- ============================================================
-- Blog authors
-- ============================================================

create table if not exists blog_authors (
    id uuid primary key default gen_random_uuid (),
    name varchar(160) not null,
    slug varchar(160) not null unique,
    headline varchar(240),
    -- Spanish articles show this instead; falls back to `headline`.
    headline_es varchar(240),
    bio text,
    email citext,
    linkedin_url text,
    avatar_url text,
    created_at timestamptz not null default now(),
    updated_at timestamptz not null default now(),
    constraint blog_authors_slug_format_check check (
        slug ~ '^[a-z0-9]+(?:-[a-z0-9]+)*$'
    )
);

-- `create table if not exists` skips existing tables, so new columns need
-- their own idempotent statement to reach databases created earlier.
alter table blog_authors add column if not exists headline_es varchar(240);

-- ============================================================
-- Blog posts
-- ============================================================


create table if not exists blog_posts (
	id uuid primary key default gen_random_uuid(),

	author_id uuid not null
		references blog_authors(id)
		on update cascade
		on delete restrict,

	slug varchar(180) not null unique,

	status varchar(24) not null default 'draft'
		check (
			status in (
				'draft',
				'in_review',
				'scheduled',
				'published',
				'archived'
			)
		),

	language varchar(10) not null default 'en',

	-- Shared key between the language versions of the same article. `language`
	-- says which language a post is in; it cannot say which post is its
	-- translation, because every language has its own slug.
	translation_key varchar(180),

	title varchar(240) not null,
	seo_title varchar(300),

	description varchar(320) not null,
	excerpt text not null,

-- Fuente editorial.
content_markdown text not null,

-- HTML generado y saneado antes de publicar.
content_html text not null,

-- Conclusión citable separada del contenido principal.
takeaway_markdown text,
	takeaway_html text,

	reading_minutes integer not null default 1
		check (reading_minutes > 0),

	canonical_url text,
	og_image_url text,

	robots varchar(120) not null
		default 'index, follow, max-image-preview:large',

	featured boolean not null default false,

	published_at timestamptz,
	modified_at timestamptz not null default now(),

	created_at timestamptz not null default now(),
	updated_at timestamptz not null default now(),

	constraint blog_posts_slug_format_check
		check (slug ~ '^[a-z0-9]+(?:-[a-z0-9]+)*$'),

	constraint blog_posts_language_check
		check (language in ('en', 'es')),

	constraint blog_posts_publication_date_check
		check (
			status not in ('published', 'scheduled')
			or published_at is not null
		),

	constraint blog_posts_description_length_check
		check (
			char_length(description) between 70 and 320
	)
);

-- ============================================================
-- Blog tags
-- ============================================================

create table if not exists blog_tags (
    id uuid primary key default gen_random_uuid (),
    name varchar(100) not null,
    slug varchar(100) not null unique,
    description text,
    created_at timestamptz not null default now(),
    updated_at timestamptz not null default now(),
    constraint blog_tags_slug_format_check check (
        slug ~ '^[a-z0-9]+(?:-[a-z0-9]+)*$'
    )
);

-- ============================================================
-- Post/tag relation
-- ============================================================

create table if not exists blog_post_tags (
    post_id uuid not null references blog_posts (id) on update cascade on delete cascade,
    tag_id uuid not null references blog_tags (id) on update cascade on delete cascade,
    created_at timestamptz not null default now(),
    primary key (post_id, tag_id)
);

-- ============================================================
-- Indexes
-- ============================================================

create index if not exists blog_posts_status_published_at_idx on blog_posts (status, published_at desc);

create index if not exists blog_posts_author_id_idx on blog_posts (author_id);

create index if not exists blog_posts_language_published_at_idx on blog_posts (language, published_at desc);

alter table blog_posts add column if not exists translation_key varchar(180);

create index if not exists blog_posts_translation_key_idx on blog_posts (translation_key);

create index if not exists blog_posts_featured_published_at_idx on blog_posts (featured, published_at desc)
where
    status = 'published';

create index if not exists blog_post_tags_tag_id_idx on blog_post_tags (tag_id);

-- ============================================================
-- updated_at trigger
-- ============================================================

create or replace function set_blog_updated_at()
returns trigger
language plpgsql
as $$
begin
	new.updated_at = now();

	if tg_table_name = 'blog_posts' then
		new.modified_at = now();
	end if;

	return new;
end;
$$;

drop trigger if exists blog_authors_set_updated_at on blog_authors;

create trigger blog_authors_set_updated_at
before update on blog_authors
for each row
execute function set_blog_updated_at();

drop trigger if exists blog_posts_set_updated_at on blog_posts;

create trigger blog_posts_set_updated_at
before update on blog_posts
for each row
execute function set_blog_updated_at();

drop trigger if exists blog_tags_set_updated_at on blog_tags;

create trigger blog_tags_set_updated_at
before update on blog_tags
for each row
execute function set_blog_updated_at();
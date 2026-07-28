import { en, type Copy } from './en';
import { es } from './es';

export const DEFAULT_LOCALE = 'en';
export const LOCALES = ['en', 'es'] as const;
export type Locale = (typeof LOCALES)[number];

const COPY: Record<Locale, Copy> = { en, es };

export const t = (lang: Locale): Copy => COPY[lang];

export const other = (lang: Locale): Locale => (lang === 'en' ? 'es' : 'en');

/** Prefix a root-relative path for the given locale. English is unprefixed. */
export const href = (lang: Locale, path = '/') =>
	lang === DEFAULT_LOCALE ? path : `/es${path === '/' ? '' : path}`;

/* Three domains: the app lives at trazium.app, this marketing site at
   trazium.ai, the docs at trazium.dev. */
export const LOGIN_URL = 'https://trazium.app/login';
export const DOCS_URL = 'https://trazium.dev';

/* TODO: placeholder address — on the replacement list handed to the user. */
export const CONTACT_URL = 'mailto:hello@trazium.ai';

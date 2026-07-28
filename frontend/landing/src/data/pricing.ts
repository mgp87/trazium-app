/* ─────────────────────────────────────────────────────────────────────────
   DRAFT PRICING — FOR REVIEW BEFORE PUBLISHING

   These amounts are a proposal, not a decision. They were positioned against
   what the neighbouring categories charge in 2026:

     · Workflow automation (n8n Cloud ~€24–€60/mo, Make, Zapier) — cheaper than
       Trazium, because they sell orchestration without evidence.
     · LLM observability (LangSmith ~$39/seat) — seat-priced, adjacent but
       narrower.
     · Durable execution (Temporal Cloud) — usage-priced, infrastructure sale.
     · Compliance tooling (Vanta, Drata, ~€10k–€30k/yr) — sells the audit
       outcome, and is what a buyer compares the Enterprise tier against.

   Trazium sits above generic automation and below a full GRC suite: the buyer
   is a platform team with a compliance obligation, not a hobbyist. Metering is
   on runs and retention rather than seats, because an auditor who reads the
   record must not cost extra to add.

   Everything else on the pricing page is derived from this file. Change the
   numbers here and the page follows.
   ───────────────────────────────────────────────────────────────────────── */

export const CURRENCY = 'EUR';

/** Annual billing is charged at this discount off twelve monthly payments. */
export const ANNUAL_DISCOUNT = 0.2;

export type TierId = 'starter' | 'team' | 'scale' | 'enterprise';

export interface Tier {
	id: TierId;
	/** Monthly price when billed monthly. Null means "talk to us". */
	monthly: number | null;
	/** Draws the eye to one card. Exactly one tier should set this. */
	featured?: boolean;
	/** Keys into the i18n `pricing.tiers[id]` copy block. */
	limits: {
		/** Null renders as an em dash: Enterprise negotiates every one of these. */
		runs: number | null;
		retentionDays: number | null;
		concurrency: number | null;
		/** Null means unlimited. */
		seats: number | null;
		environments: number | null;
	};
}

export const TIERS: Tier[] = [
	{
		id: 'starter',
		monthly: 99,
		limits: {
			runs: 2_000,
			retentionDays: 30,
			concurrency: 3,
			seats: 5,
			environments: 2,
		},
	},
	{
		id: 'team',
		monthly: 399,
		featured: true,
		limits: {
			runs: 20_000,
			retentionDays: 90,
			concurrency: 10,
			seats: 15,
			environments: 3,
		},
	},
	{
		id: 'scale',
		monthly: 1200,
		limits: {
			runs: 100_000,
			retentionDays: 365,
			concurrency: 30,
			seats: null,
			environments: null,
		},
	},
	{
		id: 'enterprise',
		monthly: null,
		limits: {
			runs: null,
			retentionDays: null,
			concurrency: null,
			seats: null,
			environments: null,
		},
	},
];

/** Price per month when billed annually, rounded to the euro. */
export function annualMonthly(monthly: number): number {
	return Math.round(monthly * (1 - ANNUAL_DISCOUNT));
}

/** Total charged once per year. */
export function annualTotal(monthly: number): number {
	return annualMonthly(monthly) * 12;
}

export function money(amount: number, locale: string): string {
	return new Intl.NumberFormat(locale === 'es' ? 'es-ES' : 'en-IE', {
		style: 'currency',
		currency: CURRENCY,
		maximumFractionDigits: 0,
	}).format(amount);
}

/** Locale-correct thousands separators; null renders as an em dash. */
export function num(value: number | null, locale: string): string {
	if (value === null) return '—';
	return new Intl.NumberFormat(locale === 'es' ? 'es-ES' : 'en-IE').format(value);
}

/** Seats and environments use null for "unlimited". */
export function unlimited(value: number | null, locale: string): string {
	return value === null ? '∞' : num(value, locale);
}

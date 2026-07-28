/* Synthetic demonstration run. Not customer data — no run like this exists.
   Every ledger on the site renders from this array; rows are never written
   into markup, so the divergent state below is a data value, not a class. */

export type LedgerRow = {
	seq: string;
	type: string;
	actor: string;
	prev: string;
	hash: string;
	state: 'ok' | 'diverged';
	/** Present only on a divergent row: what verify computed instead. */
	recomputed?: string;
};

export const RUN = {
	id: '01J8F4QW7XKD3NPZ',
	workflow: 'recruiting-screen',
	env: 'prod',
	def: 'b41f…9d2a',
	started: '2026-07-24T09:14:22Z',
	/** The seq at which verify reports divergence. */
	divergesAt: '0144',
} as const;

export const LEDGER: LedgerRow[] = [
	{
		seq: '0139',
		type: 'run.started',
		actor: 'trigger:cron',
		prev: '—',
		hash: '3c7e…41b9',
		state: 'ok',
	},
	{
		seq: '0140',
		type: 'http.request',
		actor: 'node:fetch_application',
		prev: '3c7e…41b9',
		hash: 'd082…6f10',
		state: 'ok',
	},
	{
		seq: '0141',
		type: 'llm.request',
		actor: 'node:screen',
		prev: 'd082…6f10',
		hash: '9f3a…c1e4',
		state: 'ok',
	},
	{
		seq: '0142',
		type: 'llm.response',
		actor: 'provider:anthropic',
		prev: '9f3a…c1e4',
		hash: '4b70…ee23',
		state: 'ok',
	},
	{
		seq: '0143',
		type: 'agent.decision',
		actor: 'node:screen',
		prev: '4b70…ee23',
		hash: 'a19c…0517',
		state: 'ok',
	},
	{
		seq: '0144',
		type: 'approval.granted',
		actor: 'user:d.okoye',
		prev: 'a19c…0517',
		hash: '7e21…b8cf',
		state: 'diverged',
		recomputed: 'c503…2a77',
	},
	{
		seq: '0145',
		type: 'run.completed',
		actor: 'runtime',
		prev: '7e21…b8cf',
		hash: 'f6d4…8801',
		state: 'ok',
	},
];

export type Check = {
	/** The check name, as verify prints it. */
	name: string;
	verdict: 'pass' | 'fail';
};

export const CHECKS: Check[] = [
	{ name: 'chain.walk', verdict: 'fail' },
	{ name: 'definition.resolve', verdict: 'pass' },
	{ name: 'oversight.attest', verdict: 'pass' },
	{ name: 'secrets.redact', verdict: 'pass' },
	{ name: 'export.manifest', verdict: 'pass' },
];

import { neon } from '@neondatabase/serverless';

/* One Neon HTTP client, shared with the waitlist app's database.
   Secrets come from the Worker binding in production and from the process
   environment locally; both are read lazily so a missing binding degrades to
   "no database" instead of throwing at import time. */

let cached: ReturnType<typeof neon> | undefined;
let resolved = false;

async function connectionString(): Promise<string | undefined> {
	try {
		const { env } = await import('cloudflare:workers');
		const fromWorker = (env as unknown as Record<string, string | undefined>)
			.DATABASE_URL;
		if (fromWorker) return fromWorker;
	} catch {
		// Not running on a Worker.
	}
	return process.env.DATABASE_URL;
}

/** Returns undefined when no database is configured, so callers can fall back. */
export async function sql() {
	if (resolved) return cached;
	resolved = true;
	const url = await connectionString();
	if (!url) {
		console.warn('DATABASE_URL is not set — blog will render its empty state.');
		return undefined;
	}
	cached = neon(url);
	return cached;
}

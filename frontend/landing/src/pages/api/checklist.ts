import type { APIRoute } from 'astro';

/* Runs on the Worker, not at build time. */
export const prerender = false;

interface Payload {
	email?: unknown;
	role?: unknown;
	consent?: unknown;
	locale?: unknown;
	turnstile?: unknown;
}

/* Deliberately permissive: the point is to reject obvious nonsense at the
   trust boundary, not to litigate RFC 5322. */
const EMAIL = /^[^\s@]+@[^\s@,]+\.[^\s@,]{2,}$/;

const json = (body: unknown, status: number) =>
	new Response(JSON.stringify(body), {
		status,
		headers: { 'content-type': 'application/json; charset=utf-8' },
	});

/* Astro v6 removed Astro.locals.runtime.env; secrets come from the Worker
   binding module now. Read lazily so a missing binding degrades instead of
   throwing at import time. */
async function secrets() {
	try {
		const { env } = await import('cloudflare:workers');
		return env as unknown as Record<string, string | undefined>;
	} catch {
		return process.env as Record<string, string | undefined>;
	}
}

export const POST: APIRoute = async ({ request, clientAddress }) => {
	const env = await secrets();
	const secret = env.TURNSTILE_SECRET_KEY;
	const resendKey = env.RESEND_API_KEY;

	let body: Payload;
	try {
		body = (await request.json()) as Payload;
	} catch {
		return json({ error: 'bad_request' }, 400);
	}

	const email = typeof body.email === 'string' ? body.email.trim().toLowerCase() : '';
	const role = typeof body.role === 'string' ? body.role.trim().slice(0, 200) : '';
	const locale = body.locale === 'es' ? 'es' : 'en';

	if (!EMAIL.test(email) || email.length > 254) return json({ error: 'email' }, 422);
	if (body.consent !== true) return json({ error: 'consent' }, 422);

	// Anti-bot. Only enforced where a secret is configured, so local development
	// works without one — but a configured secret is never skipped.
	if (secret) {
		const token = typeof body.turnstile === 'string' ? body.turnstile : '';
		if (!token) return json({ error: 'turnstile' }, 422);
		const form = new FormData();
		form.append('secret', secret);
		form.append('response', token);
		if (clientAddress) form.append('remoteip', clientAddress);
		const verify = await fetch(
			'https://challenges.cloudflare.com/turnstile/v0/siteverify',
			{ method: 'POST', body: form },
		);
		const result = (await verify.json()) as { success?: boolean };
		if (!result.success) return json({ error: 'turnstile' }, 422);
	}

	const downloadUrl = `/downloads/eu-ai-act-checklist?lang=${locale}`;

	/* Delivery is best-effort: the visitor already earned the document, so a
	   mail outage must not withhold it. The failure is reported, not swallowed. */
	let delivered = false;
	if (resendKey) {
		try {
			const res = await fetch('https://api.resend.com/emails', {
				method: 'POST',
				headers: {
					authorization: `Bearer ${resendKey}`,
					'content-type': 'application/json',
				},
				body: JSON.stringify({
					from: 'Trazium <hello@trazium.ai>',
					to: [email],
					subject:
						locale === 'es'
							? 'Tu checklist de evidencia del Reglamento Europeo de IA'
							: 'Your EU AI Act evidence checklist',
					text:
						locale === 'es'
							? `Aquí tienes la checklist: https://trazium.ai${downloadUrl}\n\nÁbrela y usa «Guardar como PDF» en tu navegador.\n\n— Trazium`
							: `Here is the checklist: https://trazium.ai${downloadUrl}\n\nOpen it and use your browser's Save as PDF.\n\n— Trazium`,
				}),
			});
			delivered = res.ok;
			if (!res.ok) console.error('resend failed', res.status, await res.text());
		} catch (error) {
			console.error('resend threw', error);
		}
	}

	// TODO: no store yet. Wire this to the waitlist table when it exists.
	console.log('checklist request', JSON.stringify({ email, role, locale, delivered }));

	return json({ ok: true, url: downloadUrl, delivered }, 200);
};

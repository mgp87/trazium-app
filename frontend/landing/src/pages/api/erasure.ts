import type { APIRoute } from 'astro';

/* Right to erasure. A named address in a policy is not a mechanism; this is.
   The request is delivered to the data protection contact and acknowledged to
   the requester, so both sides have a record of when the clock started. */
export const prerender = false;

const EMAIL = /^[^\s@]+@[^\s@,]+\.[^\s@,]{2,}$/;

const json = (body: unknown, status: number) =>
	new Response(JSON.stringify(body), {
		status,
		headers: { 'content-type': 'application/json; charset=utf-8' },
	});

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
	const resendKey = env.RESEND_API_KEY;
	const turnstileSecret = env.TURNSTILE_SECRET_KEY;

	let body: Record<string, unknown>;
	try {
		body = (await request.json()) as Record<string, unknown>;
	} catch {
		return json({ error: 'bad_request' }, 400);
	}

	const email = typeof body.email === 'string' ? body.email.trim().toLowerCase() : '';
	const scope = body.scope === 'account' ? 'account' : 'marketing';
	const detail = typeof body.detail === 'string' ? body.detail.trim().slice(0, 2000) : '';
	const locale = body.locale === 'es' ? 'es' : 'en';

	if (!EMAIL.test(email) || email.length > 254) return json({ error: 'email' }, 422);
	if (body.confirm !== true) return json({ error: 'confirm' }, 422);

	if (turnstileSecret) {
		const token = typeof body.turnstile === 'string' ? body.turnstile : '';
		if (!token) return json({ error: 'turnstile' }, 422);
		const form = new FormData();
		form.append('secret', turnstileSecret);
		form.append('response', token);
		if (clientAddress) form.append('remoteip', clientAddress);
		const verify = await fetch(
			'https://challenges.cloudflare.com/turnstile/v0/siteverify',
			{ method: 'POST', body: form },
		);
		const result = (await verify.json()) as { success?: boolean };
		if (!result.success) return json({ error: 'turnstile' }, 422);
	}

	let delivered = false;
	if (resendKey) {
		const send = (to: string[], subject: string, text: string) =>
			fetch('https://api.resend.com/emails', {
				method: 'POST',
				headers: {
					authorization: `Bearer ${resendKey}`,
					'content-type': 'application/json',
				},
				body: JSON.stringify({ from: 'Trazium <hello@trazium.ai>', to, subject, text }),
			});

		try {
			// To us, so the request is actionable and timestamped.
			const notify = await send(
				['hello@trazium.ai'],
				`Erasure request (${scope}): ${email}`,
				`Subject: ${email}\nScope: ${scope}\nLocale: ${locale}\n\n${detail || '(no detail given)'}`,
			);
			// To the requester, so they hold the acknowledgement.
			await send(
				[email],
				locale === 'es'
					? 'Hemos recibido tu solicitud de supresión'
					: 'We have received your erasure request',
				locale === 'es'
					? `Hemos recibido tu solicitud de supresión para ${email}.\n\nTe responderemos en el plazo de un mes, como exige el RGPD. Si no eras tú, escríbenos a hello@trazium.ai.\n\n— Trazium`
					: `We have received your erasure request for ${email}.\n\nWe will respond within one month, as the GDPR requires. If this was not you, reply to hello@trazium.ai.\n\n— Trazium`,
			);
			delivered = notify.ok;
			if (!notify.ok) console.error('erasure notify failed', notify.status);
		} catch (error) {
			console.error('erasure send threw', error);
		}
	}

	/* TODO: logged, not stored. When the waitlist table exists, write the
	   request there too so it survives a mail outage. */
	console.log('erasure request', JSON.stringify({ email, scope, locale, delivered }));

	return json({ ok: true, delivered }, 200);
};

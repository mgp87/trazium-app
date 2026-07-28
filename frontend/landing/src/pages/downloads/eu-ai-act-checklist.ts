import type { APIRoute } from 'astro';
import enHtml from '../../assets/downloads/Trazium-eu-ai-act-en.html?raw';
import esHtml from '../../assets/downloads/Trazium-eu-ai-act-es.html?raw';

/* The checklist is served as a print-ready HTML document that opens the print
   dialog on load, so the reader saves it as a PDF themselves. Bundled with
   ?raw at build time, so it works on a Worker with no filesystem and no
   headless browser. `?print=0` serves it without auto-printing, for reading. */
export const prerender = false;

const PRINT_SCRIPT =
	'<script>window.addEventListener("load",function(){setTimeout(function(){window.print();},400);});</script>';

export const GET: APIRoute = ({ url }) => {
	const lang = url.searchParams.get('lang') === 'es' ? 'es' : 'en';
	const autoPrint = url.searchParams.get('print') !== '0';

	const source = lang === 'es' ? esHtml : enHtml;
	const html = autoPrint ? source.replace('</body>', `${PRINT_SCRIPT}</body>`) : source;

	return new Response(html, {
		headers: {
			'content-type': 'text/html; charset=utf-8',
			'cache-control': 'public, max-age=3600',
			'x-content-type-options': 'nosniff',
			// The document is the lead magnet; keep it out of the index.
			'x-robots-tag': 'noindex',
		},
	});
};

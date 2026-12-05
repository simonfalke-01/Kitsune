import { randomBytes } from 'node:crypto';
import { z } from 'zod';

import { getBrowserChallengeAccess } from '@/lib/api/server';

const selection = z.object({ event: z.uuid(), challenge: z.uuid() });

function page(status: number, content: string, policy: string) {
  return new Response(
    '<!doctype html><html lang="en"><meta charset="utf-8">' +
      '<meta name="viewport" content="width=device-width, initial-scale=1">' +
      '<meta name="color-scheme" content="light dark"><title>Open challenge</title>' +
      `<main>${content}</main></html>`,
    {
      status,
      headers: {
        'Cache-Control': 'private, no-store',
        'Content-Security-Policy': `default-src 'none'; base-uri 'none'; frame-ancestors 'none'; ${policy}`,
        'Content-Type': 'text/html; charset=utf-8',
        'Cross-Origin-Opener-Policy': 'same-origin',
        'Referrer-Policy': 'origin',
        'X-Content-Type-Options': 'nosniff'
      }
    }
  );
}

function unavailable(status: number) {
  const message =
    status === 401
      ? 'Sign in again and reopen the challenge from its details.'
      : 'Browser access is unavailable. Check the instance in the challenge details and try again.';
  return page(
    status,
    `<h1>Could not open the challenge</h1><p>${message}</p>`,
    "form-action 'none'"
  );
}

export async function GET(request: Request) {
  const site = request.headers.get('sec-fetch-site');
  if (site && site !== 'same-origin' && site !== 'none') return unavailable(403);
  const target = new URL(request.url).searchParams;
  const params = selection.safeParse({
    event: target.get('event'),
    challenge: target.get('challenge')
  });
  if (!params.success) return unavailable(400);

  try {
    const { access, status } = await getBrowserChallengeAccess(
      params.data.event,
      params.data.challenge
    );
    if (!access) {
      return unavailable(status >= 400 ? status : 503);
    }
    const launch = new URL(access.launch_url);
    if (
      launch.protocol !== 'https:' ||
      launch.pathname !== '/_kitsune/launch' ||
      !/^[a-z0-9.-]+$/i.test(launch.hostname) ||
      launch.username ||
      launch.password ||
      launch.search ||
      launch.hash ||
      !/^[a-zA-Z0-9_-]{139}$/.test(access.ticket)
    ) {
      return unavailable(503);
    }

    const nonce = randomBytes(18).toString('base64');
    return page(
      200,
      `<p role="status">Opening challenge</p><form hidden action="${launch.href}" method="post"><input name="ticket" type="hidden" value="${access.ticket}"></form>` +
        '<noscript>Enable JavaScript to open this challenge.</noscript>' +
        `<script nonce="${nonce}">document.forms[0].submit()</script>`,
      `form-action ${launch.origin}; script-src 'nonce-${nonce}'`
    );
  } catch {
    return unavailable(503);
  }
}

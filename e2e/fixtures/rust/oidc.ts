import { APIRequestContext, APIResponse, expect } from '@playwright/test';
import { DEFAULT_PASSWORD } from '../shared/db';

/** The mock provider, see `mock-oidc/server.mjs`. */
export const MOCK_OIDC_URL = process.env.MOCK_OIDC_URL ?? 'http://mock-oidc';

/** What is wrong with the ID token that the mock provider issues. */
export type Fault = 'issuer' | 'audience' | 'nonce' | 'expired' | 'signature';

export interface Decision {
  subject?: string;
  fault?: Fault;
  deny?: boolean;
}

/** Where a response sends the browser, with its path and query only if it stays in the app. */
export function target(res: APIResponse): string {
  expect(res.status()).toBe(303);
  const location = res.headers()['location'];
  expect(location, 'stays in the app').toMatch(/^\/[^/]/);
  return location;
}

/** Starts a login and returns the page of the provider. */
export async function startLogin(request: APIRequestContext, staySignedIn = false): Promise<string> {
  const res = await request.get(`/api/auth/oidc/login?staySignedIn=${staySignedIn}`, {
    maxRedirects: 0,
  });
  expect(res.status()).toBe(303);
  const url = res.headers()['location'];
  expect(url.startsWith(`${MOCK_OIDC_URL}/authorize?`), url).toBe(true);
  return url;
}

/** Starts linking the signed-in user and returns the page of the provider. */
export async function startLink(request: APIRequestContext): Promise<string> {
  const res = await request.post('/api/me/oidc/link', {
    data: { currentPassword: DEFAULT_PASSWORD },
  });
  expect(res.status(), await res.text()).toBe(200);
  return (await res.json()).providerUrl;
}

/** Decides at the provider, and returns the address to which it sends the browser. */
export async function decide(
  request: APIRequestContext,
  providerUrl: string,
  { subject = 'subject-1', fault, deny }: Decision = {}
): Promise<string> {
  const url = new URL(providerUrl);
  url.pathname = '/decide';
  url.searchParams.set('subject', subject);
  url.searchParams.set('decision', deny ? 'deny' : 'allow');
  if (fault) url.searchParams.set('fault', fault);
  const res = await request.get(url.href, { maxRedirects: 0 });
  expect(res.status()).toBe(302);
  return res.headers()['location'];
}

export function open(request: APIRequestContext, url: string): Promise<APIResponse> {
  return request.get(url, { maxRedirects: 0 });
}

export async function loginThroughProvider(
  request: APIRequestContext,
  decision: Decision = {},
  staySignedIn = false
): Promise<APIResponse> {
  return open(request, await decide(request, await startLogin(request, staySignedIn), decision));
}

export async function linkThroughProvider(
  request: APIRequestContext,
  decision: Decision = {}
): Promise<APIResponse> {
  return open(request, await decide(request, await startLink(request), decision));
}

export async function loginWithPassword(request: APIRequestContext, login: string): Promise<void> {
  const res = await request.post('/api/auth/login', { data: { login, password: DEFAULT_PASSWORD } });
  expect(res.status(), await res.text()).toBe(200);
}

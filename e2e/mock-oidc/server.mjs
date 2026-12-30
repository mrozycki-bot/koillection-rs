// A small OpenID Connect provider for the E2E tests. Whoever opens its page decides who signs in,
// and can ask for a wrong ID token. It keeps nothing but its key: a code contains the whole login.
import crypto from 'node:crypto';
import http from 'node:http';

const ISSUER = process.env.ISSUER;
const CLIENT_ID = 'koillection';
const CLIENT_SECRET = 'mock-client-secret';

let key;
function newKey() {
  key = { kid: crypto.randomUUID(), ...crypto.generateKeyPairSync('rsa', { modulusLength: 2048 }) };
}
newKey();

const usedCodes = new Set();

const encode = (value) => Buffer.from(JSON.stringify(value)).toString('base64url');
const escape = (text) => text.replace(/[&<>"]/g, (char) => `&#${char.charCodeAt(0)};`);

function idToken({ subject, nonce, fault }) {
  const now = Math.floor(Date.now() / 1000);
  const claims = {
    iss: fault === 'issuer' ? 'http://another-provider' : ISSUER,
    aud: fault === 'audience' ? 'another-app' : CLIENT_ID,
    sub: subject,
    nonce: fault === 'nonce' ? 'another-nonce' : nonce,
    iat: now,
    exp: fault === 'expired' ? now - 60 : now + 300,
  };
  const content = `${encode({ alg: 'RS256', kid: key.kid })}.${encode(claims)}`;
  const signature = crypto.sign('sha256', Buffer.from(content), key.privateKey);
  if (fault === 'signature') signature[0] ^= 1;
  return `${content}.${signature.toString('base64url')}`;
}

/** Answers with tokens, or the reason why not. */
function exchange(authorization, form) {
  const client = Buffer.from(`${CLIENT_ID}:${CLIENT_SECRET}`).toString('base64');
  if (authorization !== `Basic ${client}`) return { error: 'invalid_client' };
  const code = form.get('code') ?? '';
  if (usedCodes.has(code)) return { error: 'invalid_grant' };
  usedCodes.add(code);
  const login = JSON.parse(Buffer.from(code, 'base64url').toString());
  const challenge = crypto
    .createHash('sha256')
    .update(form.get('code_verifier') ?? '')
    .digest('base64url');
  if (challenge !== login.challenge || form.get('redirect_uri') !== login.redirectUri) {
    return { error: 'invalid_grant' };
  }
  return { access_token: 'unused', token_type: 'Bearer', id_token: idToken(login) };
}

function answer(req, url, body) {
  const query = url.searchParams;
  switch (`${req.method} ${url.pathname}`) {
    case 'GET /.well-known/openid-configuration':
      return {
        json: {
          issuer: ISSUER,
          authorization_endpoint: `${ISSUER}/authorize`,
          token_endpoint: `${ISSUER}/token`,
          jwks_uri: `${ISSUER}/jwks`,
          response_types_supported: ['code'],
          subject_types_supported: ['public'],
          id_token_signing_alg_values_supported: ['RS256'],
        },
      };
    case 'GET /jwks': {
      const jwk = key.publicKey.export({ format: 'jwk' });
      return { json: { keys: [{ ...jwk, kid: key.kid, use: 'sig', alg: 'RS256' }] } };
    }
    // Replaces the key, as providers do from time to time
    case 'POST /rotate-key':
      newKey();
      return { json: {} };
    case 'GET /authorize': {
      if (
        query.get('client_id') !== CLIENT_ID ||
        query.get('response_type') !== 'code' ||
        query.get('code_challenge_method') !== 'S256' ||
        !query.get('scope')?.split(' ').includes('openid')
      ) {
        return { status: 400, json: { error: 'invalid_request' } };
      }
      const hidden = [...query]
        .map(([name, value]) => `<input type="hidden" name="${escape(name)}" value="${escape(value)}">`)
        .join('');
      return {
        html: `<!doctype html><title>Mock provider</title><form action="/decide">${hidden}
          <label>Account <input name="subject"></label>
          <button name="decision" value="allow">Continue</button>
          <button name="decision" value="deny">Cancel</button></form>`,
      };
    }
    case 'GET /decide': {
      const target = new URL(query.get('redirect_uri'));
      target.searchParams.set('state', query.get('state'));
      if (query.get('decision') === 'deny') {
        target.searchParams.set('error', 'access_denied');
      } else {
        const login = {
          id: crypto.randomUUID(),
          subject: query.get('subject'),
          nonce: query.get('nonce'),
          challenge: query.get('code_challenge'),
          redirectUri: query.get('redirect_uri'),
          fault: query.get('fault'),
        };
        target.searchParams.set('code', encode(login));
      }
      return { redirect: target.href };
    }
    case 'POST /token': {
      const json = exchange(req.headers.authorization, new URLSearchParams(body));
      return { status: json.error ? 400 : 200, json };
    }
    default:
      return { status: 404, json: { error: 'not_found' } };
  }
}

http
  .createServer(async (req, res) => {
    let body = '';
    for await (const chunk of req) body += chunk;
    let result;
    try {
      result = answer(req, new URL(req.url, ISSUER), body);
    } catch (err) {
      console.error(err);
      result = { status: 500, json: { error: 'server_error' } };
    }
    if (result.redirect) {
      res.writeHead(302, { Location: result.redirect }).end();
    } else if (result.html) {
      res.writeHead(200, { 'Content-Type': 'text/html; charset=utf-8' }).end(result.html);
    } else {
      res
        .writeHead(result.status ?? 200, { 'Content-Type': 'application/json' })
        .end(JSON.stringify(result.json));
    }
  })
  .listen(80, () => console.log(`Mock provider ${ISSUER}`));

import { execFileSync } from 'child_process';
import { createHash, generateKeyPairSync } from 'crypto';
import fs from 'fs';
import os from 'os';
import path from 'path';
import zlib from 'zlib';
import { APIResponse, Page, test, expect } from '@playwright/test';
import { resetDatabase, seedUser, setUserFeatures, getPool, closePool } from '../../../fixtures/shared/db';
import { ApiClient } from '../../../fixtures/shared/api-client';
import { createTestPng } from '../../../fixtures/shared/media';

const UPLOADS_DIR = process.env.UPLOADS_DIR ?? '';
const GIT_REPOS_DIR = process.env.GIT_REPOS_DIR ?? '';
const GIT_SERVER_URL = process.env.GIT_SERVER_URL ?? '';
const BRANCH = 'gh-pages';
const API = '/api/exports/github-pages';
const ADMIN_CONFIG = '/api/admin/configuration';
// Runs code if a page takes it as markup
const EVIL_NAME = `<img src=x onerror="document.title='broken'"> & 'Co'`;
const ONLY_PUBLIC = { public: 'all', publicList: [], local: 'none', localList: [] };

interface ExportResult {
  lastExportStatus: string | null;
  lastExportCommit: string | null;
  lastExportError: string | null;
  lastExportStats: {
    skippedFiles: { name: string; reason: string }[];
    siteSize: number | null;
  } | null;
}

interface TriggerResult {
  ok: boolean;
  requiresConfirmation: boolean;
  warnings: { kind: string; name: string }[];
  confirmationToken: string | null;
}

interface HostKey {
  server: string;
  algorithm: string;
  fingerprint: string;
  key: string;
}

interface ConnectionResult {
  ok: boolean;
  message: string;
  hostKey: HostKey | null;
  previousFingerprint: string | null;
}

/** The key of a server that does not exist, as a line of a known_hosts file. */
function otherHostKey(server: string): { key: string; fingerprint: string } {
  const { x } = generateKeyPairSync('ed25519').publicKey.export({ format: 'jwk' });
  const fields = [Buffer.from('ssh-ed25519'), Buffer.from(x!, 'base64url')];
  const blob = Buffer.concat(
    fields.flatMap((field) => {
      const length = Buffer.alloc(4);
      length.writeUInt32BE(field.length);
      return [length, field];
    })
  );
  const hash = createHash('sha256').update(blob).digest('base64').replace(/=+$/, '');
  return {
    key: `${server} ssh-ed25519 ${blob.toString('base64')}`,
    fingerprint: `SHA256:${hash}`,
  };
}

/** A PNG image with a comment. */
function pngWithComment(comment: string): Buffer {
  const png = createTestPng(100, 100);
  const chunk = Buffer.concat([
    Buffer.alloc(4),
    Buffer.from(`tEXtComment\0${comment}`),
    Buffer.alloc(4),
  ]);
  chunk.writeUInt32BE(chunk.length - 12);
  chunk.writeUInt32BE(zlib.crc32(chunk.subarray(4, -4)), chunk.length - 4);
  // After the signature and the header
  return Buffer.concat([png.subarray(0, 33), chunk, png.subarray(33)]);
}

/** A short WebM video, recorded by the browser. */
async function recordVideo(page: Page): Promise<Buffer> {
  const base64 = await page.evaluate(async () => {
    const canvas = document.createElement('canvas');
    canvas.width = canvas.height = 64;
    const context = canvas.getContext('2d')!;
    const recorder = new MediaRecorder(canvas.captureStream(25), { mimeType: 'video/webm' });
    const parts: Blob[] = [];
    recorder.ondataavailable = (event) => parts.push(event.data);
    const stopped = new Promise((resolve) => (recorder.onstop = resolve));
    recorder.start();
    for (let frame = 0; frame < 20; frame++) {
      context.fillStyle = `hsl(${frame * 18}, 80%, 50%)`;
      context.fillRect(0, 0, 64, 64);
      await new Promise((resolve) => setTimeout(resolve, 40));
    }
    recorder.stop();
    await stopped;
    const bytes = new Uint8Array(await new Blob(parts).arrayBuffer());
    return btoa(Array.from(bytes, (byte) => String.fromCharCode(byte)).join(''));
  });
  return Buffer.from(base64, 'base64');
}

/** Adds an empty element at the end of a WebM video, so that it has the given size. */
function padVideo(video: Buffer, size: number): Buffer {
  const header = Buffer.from([0xec, 0x01, 0, 0, 0, 0, 0, 0, 0]);
  const length = size - video.length - header.length;
  header.writeUInt32BE(length, 5);
  return Buffer.concat([video, header, Buffer.alloc(length)]);
}

/** Plays the only video of the open page until its end. */
async function playVideo(page: Page): Promise<{ width: number; time: number }> {
  const player = page.locator('video');
  await expect(player).toHaveCount(1);
  return player.evaluate(async (element: HTMLVideoElement) => {
    element.muted = true;
    const ended = new Promise((resolve) => (element.onended = resolve));
    await element.play();
    await ended;
    return { width: element.videoWidth, time: element.currentTime };
  });
}

/**
 * Serves the exported site at http://site.test. The returned list gets the addresses of other hosts
 * that a page asks for.
 */
async function serveSite(page: Page, repo: RemoteRepo): Promise<string[]> {
  const contentTypes = new Map([
    ['.html', 'text/html'],
    ['.css', 'text/css'],
    ['.js', 'text/javascript'],
    ['.json', 'application/json'],
    ['.png', 'image/png'],
    ['.woff2', 'font/woff2'],
    ['.webm', 'video/webm'],
    ['.mp4', 'video/mp4'],
  ]);
  const others: string[] = [];
  await page.route('**', (route) => {
    const url = new URL(route.request().url());
    if (url.host !== 'site.test') {
      others.push(url.href);
      return route.abort();
    }
    const file = url.pathname.slice(1);
    const contentType = contentTypes.get(path.extname(file));
    return repo.files().has(file)
      ? route.fulfill({ body: repo.file(file), contentType })
      : route.fulfill({ status: 404 });
  });
  return others;
}

test.afterAll(async () => {
  await closePool();
});

function git(cwd: string, ...args: string[]): string {
  return execFileSync(
    'git',
    ['-c', 'safe.directory=*', '-c', 'user.name=t', '-c', 'user.email=t@localhost', ...args],
    { cwd, encoding: 'utf8', stdio: ['ignore', 'pipe', 'pipe'] }
  );
}

/** A repository on the Git server whose export branch holds what `populate` creates. */
class RemoteRepo {
  readonly url: string;
  private readonly dir: string;

  constructor(name: string, populate: (dir: string) => void = () => {}) {
    this.url = `${GIT_SERVER_URL}/${name}.git`;
    this.dir = path.join(GIT_REPOS_DIR, `${name}.git`);
    // The app pushes as the server's git user, the tests run as another one
    git(GIT_REPOS_DIR, 'init', '--bare', '--shared=0777', this.dir);
    this.push((seed) => {
      git(seed, 'init', '-b', BRANCH);
      fs.writeFileSync(path.join(seed, 'old.html'), 'old');
      populate(seed);
    });
  }

  /** Pushes a commit with what `prepare` does in an empty folder. */
  private push(prepare: (dir: string) => void): void {
    const seed = fs.mkdtempSync(path.join(os.tmpdir(), 'export-seed-'));
    try {
      prepare(seed);
      git(seed, 'add', '-A');
      git(seed, 'commit', '-m', 'seed');
      git(seed, 'push', this.dir, BRANCH);
    } finally {
      fs.rmSync(seed, { recursive: true, force: true });
    }
  }

  /** Changes the time in all pages, as if the last export was made long ago. */
  backdate(): void {
    this.push((dir) => {
      git(dir, 'clone', '--branch', BRANCH, this.dir, '.');
      const pages = [...this.files().keys()].filter((file) => file.endsWith('index.html'));
      expect(pages).not.toEqual([]);
      for (const page of pages.map((file) => path.join(dir, file))) {
        const old = '<time datetime="2020-01-02T03:04Z">2020-01-02 03:04 UTC</time>';
        const html = fs.readFileSync(page, 'utf8').replace(/<time datetime=.*<\/time>/, old);
        expect(html).toContain(old);
        fs.writeFileSync(page, html);
      }
    });
  }

  /** Lets the next push wait until the returned function is called. */
  holdPush(): () => void {
    const hook = path.join(this.dir, 'hooks', 'pre-receive');
    const script = '#!/bin/sh\ntouch held\nwhile [ ! -e released ]; do sleep 0.1; done\n';
    fs.mkdirSync(path.dirname(hook), { recursive: true });
    fs.writeFileSync(hook, script);
    fs.chmodSync(hook, 0o755);
    return () => fs.writeFileSync(path.join(this.dir, 'released'), '');
  }

  isPushHeld(): boolean {
    return fs.existsSync(path.join(this.dir, 'held'));
  }

  /** The files that the last commit changed. */
  changedFiles(): string[] {
    return git(this.dir, 'diff', '--name-only', `${BRANCH}~`, BRANCH).trim().split('\n').sort();
  }

  head(): string {
    return git(this.dir, 'rev-parse', BRANCH).trim();
  }

  /** Paths on the export branch, with their Git file modes. */
  files(): Map<string, string> {
    const lines = git(this.dir, 'ls-tree', '-r', BRANCH).trim().split('\n');
    return new Map(lines.map((line) => [line.split('\t')[1], line.split(' ')[0]]));
  }

  file(name: string): Buffer {
    return execFileSync('git', ['-c', 'safe.directory=*', 'show', `${BRANCH}:${name}`], {
      cwd: this.dir,
      maxBuffer: 16 * 1024 * 1024,
    });
  }

  /** Everything published on the export branch, as one text. */
  content(): string {
    return [...this.files().keys()]
      .map((file) => git(this.dir, 'show', `${BRANCH}:${file}`))
      .join('\n');
  }
}

async function created(response: Promise<APIResponse>): Promise<{ id: string }> {
  const res = await response;
  expect(res.status(), await res.text()).toBe(201);
  return res.json();
}

// Legacy PHP has no GitHub Pages export, so these run against koillection-rs only.
test.describe('@api-github-export GitHub Pages export', () => {
  let client: ApiClient;
  let admin: ApiClient;
  let collectionId: string;
  let itemId: string;
  // Belongs to the image of the Git server, so it is the same in all tests
  let serverKey: HostKey | undefined;

  test.beforeEach(async ({ request }) => {
    // An automatic export waits for its delay, and some tests need several
    test.setTimeout(90_000);
    expect(UPLOADS_DIR, 'UPLOADS_DIR must point at the uploads of the tested app').not.toBe('');
    expect(GIT_REPOS_DIR, 'GIT_REPOS_DIR must point at the Git server repositories').not.toBe('');

    await resetDatabase();
    for (const entry of fs.readdirSync(GIT_REPOS_DIR)) {
      fs.rmSync(path.join(GIT_REPOS_DIR, entry), { recursive: true, force: true });
    }

    // The Git server has a private address, which only an admin can allow
    const root = await seedUser({ username: 'root', roles: ['ROLE_USER', 'ROLE_ADMIN'] });
    admin = new ApiClient(request);
    await admin.authenticate(root.username, root.password);
    await allowServers({ local: 'listed', localList: ['git-server'] });
    serverKey ??= await readServerKey();

    const alice = await seedUser({ username: 'alice', visibility: 'public' });
    client = new ApiClient(request);
    await client.authenticate(alice.username, alice.password);
    collectionId = (
      await created(client.post('/api/collections', { title: 'Shelf', visibility: 'public' }))
    ).id;
    itemId = (
      await created(
        client.post('/api/items', {
          name: 'Dune',
          collection: `/api/collections/${collectionId}`,
          visibility: 'public',
        })
      )
    ).id;
  });

  async function allowServers(servers: Record<string, unknown>): Promise<void> {
    const gitExportServers = { ...ONLY_PUBLIC, ...servers };
    const res = await admin.put(ADMIN_CONFIG, { gitExportServers });
    expect(res.status(), await res.text()).toBe(200);
    expect((await res.json()).gitExportServers).toEqual(gitExportServers);
  }

  /** The key of the Git server, asked for with the configuration of the admin. */
  async function readServerKey(): Promise<HostKey> {
    expect((await admin.post(`${API}/ssh-key`, {})).status()).toBe(200);
    const res = await admin.put(`${API}/config`, {
      enabled: false,
      repoUrl: `${GIT_SERVER_URL}/site.git`,
      branch: BRANCH,
      authMethod: 'ssh',
      imageMode: 'full',
      interactiveJs: true,
    });
    expect(res.status(), await res.text()).toBe(200);
    const result = await (await admin.post(`${API}/test-connection`, {})).json();
    expect(result.hostKey, result.message).not.toBeNull();
    return result.hostKey;
  }

  /** Stores a key as confirmed by alice, or none. */
  async function storeHostKey(key: string | null): Promise<void> {
    await getPool().query(
      `UPDATE koi_github_pages_config SET ssh_host_key = $1
       WHERE owner_id = (SELECT id FROM koi_user WHERE username = 'alice')`,
      [key]
    );
  }

  async function connectionResult(): Promise<ConnectionResult> {
    return (await client.post(`${API}/test-connection`, {})).json();
  }

  async function generateKey(): Promise<string> {
    const res = await client.post(`${API}/ssh-key`, {});
    expect(res.status()).toBe(200);
    return (await res.json()).sshPublicKey;
  }

  function allowKey(publicKey: string): void {
    const file = path.join(GIT_REPOS_DIR, 'authorized_keys');
    fs.writeFileSync(file, `${publicKey}\n`);
    fs.chmodSync(file, 0o644);
  }

  async function configure(
    repo: { url: string },
    options: {
      targetSubdir?: string;
      publicOnly?: boolean;
      automatic?: boolean;
      wishlists?: string[];
      albums?: string[];
      hostKey?: string | null;
      imageMode?: string;
      interactiveJs?: boolean;
      maxFileSizeMib?: number;
    } = {}
  ): Promise<void> {
    const res = await client.put(`${API}/config`, {
      enabled: options.automatic ?? false,
      repoUrl: repo.url,
      branch: BRANCH,
      targetSubdir: options.targetSubdir ?? '',
      authMethod: 'ssh',
      siteTitle: 'Export',
      selectedCollectionIds: [collectionId],
      selectedWishlistIds: options.wishlists ?? [],
      selectedAlbumIds: options.albums ?? [],
      respectPublicVisibilityOnly: options.publicOnly ?? true,
      imageMode: options.imageMode ?? 'full',
      interactiveJs: options.interactiveJs ?? true,
      debounceSeconds: 5,
      maxFileSizeMib: options.maxFileSizeMib,
    });
    expect(res.status(), await res.text()).toBe(200);
    await storeHostKey(options.hostKey === undefined ? serverKey!.key : options.hostKey);
  }

  /** Runs `start` and returns the result of the export that it causes. */
  async function exportAfter(start: () => Promise<unknown>): Promise<ExportResult> {
    await getPool().query(
      'UPDATE koi_github_pages_config SET last_export_status = NULL, last_export_error = NULL'
    );
    await start();
    let result: ExportResult | undefined;
    await expect
      .poll(
        async () => {
          result = await (await client.get(`${API}/config`)).json();
          return result?.lastExportStatus ?? 'waiting';
        },
        { message: 'the export must finish', timeout: 30_000 }
      )
      .not.toMatch(/^(waiting|running)$/);
    return result!;
  }

  async function trigger(data: Record<string, unknown> = {}): Promise<TriggerResult> {
    const res = await client.post(`${API}/trigger`, data);
    expect(res.ok(), await res.text()).toBe(true);
    return res.json();
  }

  /** A manual export that must start without questions. */
  function runExport(data: Record<string, unknown> = {}): Promise<ExportResult> {
    return exportAfter(async () => {
      expect(await trigger(data)).toMatchObject({ ok: true, requiresConfirmation: false });
    });
  }

  function renameItem(name: string): Promise<ExportResult> {
    return exportAfter(async () => {
      expect((await client.patch(`/api/items/${itemId}`, { name })).status()).toBe(200);
    });
  }

  /** What a restart of the server would export again. */
  async function pendingExports(): Promise<{ change: boolean; manual: boolean }> {
    const { rows } = await getPool().query(
      `SELECT pending_change IS NOT NULL AS change, pending_manual_export IS NOT NULL AS manual
       FROM koi_github_pages_config
       WHERE owner_id = (SELECT id FROM koi_user WHERE username = 'alice')`
    );
    return rows[0];
  }

  function addPrivateField(value: string): Promise<{ id: string }> {
    return created(
      client.post('/api/data', {
        item: `/api/items/${itemId}`,
        label: `Label of ${value}`,
        value,
        type: 'text',
        visibility: 'private',
      })
    );
  }

  async function addPrivateTag(label: string): Promise<void> {
    const tag = await created(client.post('/api/tags', { label, visibility: 'private' }));
    const res = await client.patch(`/api/items/${itemId}`, { tags: [`/api/tags/${tag.id}`] });
    expect(res.status()).toBe(200);
  }

  /** Files that an export following a link into the uploads could delete. */
  function seedUploads(): void {
    const dir = path.join(UPLOADS_DIR, 'other-user');
    fs.mkdirSync(dir);
    fs.writeFileSync(path.join(dir, 'photo.txt'), 'keep');
    fs.writeFileSync(path.join(UPLOADS_DIR, 'cover.txt'), 'keep');
    // Let the app delete them, so that only its own checks protect them
    fs.chmodSync(dir, 0o777);
  }

  function expectUploadsUntouched(): void {
    const names = fs.readdirSync(UPLOADS_DIR, { recursive: true }).map(String);
    expect(names.filter((name) => name !== '.gitkeep').sort()).toEqual([
      'cover.txt',
      'other-user',
      'other-user/photo.txt',
    ]);
    for (const file of ['cover.txt', 'other-user/photo.txt']) {
      expect(fs.readFileSync(path.join(UPLOADS_DIR, file), 'utf8')).toBe('keep');
    }
  }

  test('publishes over SSH once the generated key is allowed @api-github-export', async () => {
    const repo = new RemoteRepo('site');
    const key = await generateKey();
    await configure(repo);

    const testConnection = async () =>
      (await (await client.post(`${API}/test-connection`, {})).json()).ok;
    expect(await testConnection()).toBe(false);
    allowKey(key);
    expect(await testConnection()).toBe(true);

    expect(await runExport()).toMatchObject({ lastExportStatus: 'success' });
    expect([...repo.files().keys()]).toContain('index.html');
    expect([...repo.files().keys()]).toContain('old.html');
    expect(repo.content()).toContain('Dune');
  });

  test('uses a local server only after an admin allows it @api-github-export', async () => {
    const repo = new RemoteRepo('site');
    allowKey(await generateKey());
    const before = repo.head();

    // As after an update: the setting was never saved
    await getPool().query(`DELETE FROM koi_configuration WHERE label = 'git-export-servers'`);
    const config = await (await admin.get(ADMIN_CONFIG)).json();
    expect(config.gitExportServers).toEqual(ONLY_PUBLIC);

    await configure({ url: 'ssh://git@no-such-server/srv/git/site.git' });
    const missing = await connectionResult();
    expect(missing.ok).toBe(false);
    expect(missing.message).toContain('ask an admin');

    await configure(repo);
    expect(await connectionResult()).toEqual(missing);
    expect(await runExport()).toMatchObject({
      lastExportStatus: 'error',
      lastExportError: missing.message,
    });
    expect(repo.head()).toBe(before);

    // Another port of the same server is another entry
    await allowServers({ local: 'listed', localList: ['git-server:2222'] });
    expect((await connectionResult()).ok).toBe(false);

    await allowServers({ local: 'all' });
    expect((await connectionResult()).ok).toBe(true);
    await allowServers({ local: 'listed', localList: ['git-server:22'] });
    expect(await runExport()).toMatchObject({ lastExportStatus: 'success' });
    expect(repo.head()).not.toBe(before);
  });

  test('an unknown server gets nothing until its key is confirmed @api-github-export', async () => {
    const repo = new RemoteRepo('site');
    allowKey(await generateKey());
    await configure(repo, { automatic: true, hostKey: null });
    const before = repo.head();

    // As after an update: the export was set up before keys were checked
    expect(await (await client.get(`${API}/config`)).json()).toMatchObject({
      needsHostKey: true,
      sshHostKey: null,
    });
    for (const result of [await runExport(), await renameItem('Dune 2')]) {
      expect(result).toMatchObject({
        lastExportStatus: 'needs_host_key',
        lastExportError: expect.stringContaining('Test Saved Connection'),
      });
    }
    // It waits for the user, not for a restart
    expect(await pendingExports()).toEqual({ change: false, manual: false });
    expect(repo.head()).toBe(before);

    const { ok, hostKey, previousFingerprint } = await connectionResult();
    expect(ok).toBe(false);
    expect(hostKey).toEqual({
      server: 'git-server',
      algorithm: 'ssh-ed25519',
      fingerprint: expect.stringMatching(/^SHA256:[A-Za-z0-9+/]{43}$/),
      key: expect.stringMatching(/^git-server ssh-ed25519 [A-Za-z0-9+/=]+$/),
    });
    expect(previousFingerprint).toBeNull();
    // Looking at the key does not confirm it
    expect((await connectionResult()).hostKey).toEqual(hostKey);

    // The waiting automatic export goes on by itself
    const resumed = await exportAfterConfirming(hostKey!);
    expect(resumed).toMatchObject({ lastExportStatus: 'success' });
    expect(repo.content()).toContain('Dune 2');
    expect(await connectionResult()).toMatchObject({ ok: true, hostKey: null });
  });

  /** Confirms the key, and returns the result of the export that waited for it. */
  async function exportAfterConfirming(hostKey: HostKey): Promise<ExportResult> {
    const res = await client.put(`${API}/host-key`, { key: hostKey.key });
    expect(res.status(), await res.text()).toBe(200);
    const config = await res.json();
    expect(config).toMatchObject({
      needsHostKey: false,
      sshHostKey: hostKey,
      lastExportStatus: 'error',
      lastExportError: expect.stringContaining('confirmed now'),
    });
    return exportAfter(async () => {});
  }

  test('a changed key stops exports until it is confirmed again @api-github-export', async () => {
    const repo = new RemoteRepo('site');
    allowKey(await generateKey());
    const old = otherHostKey('git-server');
    await configure(repo, { automatic: true, hostKey: old.key });
    const before = repo.head();
    expect((await (await client.get(`${API}/config`)).json()).needsHostKey).toBe(false);

    for (const result of [await runExport(), await renameItem('Dune 2')]) {
      expect(result).toMatchObject({
        lastExportStatus: 'needs_host_key',
        lastExportError: expect.stringContaining('another key than the one you confirmed'),
      });
    }
    expect(repo.head()).toBe(before);
    expect((await (await client.get(`${API}/config`)).json()).needsHostKey).toBe(true);

    const result = await connectionResult();
    expect(result).toMatchObject({
      ok: false,
      hostKey: serverKey,
      previousFingerprint: old.fingerprint,
    });
    expect(await exportAfterConfirming(result.hostKey!)).toMatchObject({
      lastExportStatus: 'success',
    });
    expect(repo.content()).toContain('Dune 2');
  });

  test('a key counts only for the server it was confirmed for @api-github-export', async () => {
    const repo = new RemoteRepo('site');
    allowKey(await generateKey());
    const [, algorithm, key] = serverKey!.key.split(' ');
    const forOtherPort = `[git-server]:2222 ${algorithm} ${key}`;
    await configure(repo, { hostKey: forOtherPort });
    expect(await connectionResult()).toMatchObject({
      ok: false,
      hostKey: serverKey,
      previousFingerprint: null,
    });

    const confirm = async (line: string) =>
      (await client.put(`${API}/host-key`, { key: line })).status();
    expect(await confirm(forOtherPort)).toBe(409);
    expect(await confirm('git-server ssh-ed25519 AAAA')).toBe(400);
    expect(await confirm(`${serverKey!.key}\n${forOtherPort}`)).toBe(400);
    expect((await connectionResult()).ok).toBe(false);
    expect(await confirm(serverKey!.key)).toBe(200);
    expect((await connectionResult()).ok).toBe(true);

    // The key of a server that may not be used is not shown
    await storeHostKey(null);
    await allowServers({});
    expect(await connectionResult()).toMatchObject({ ok: false, hostKey: null });
  });

  test('a server that poses as GitHub gets nothing @api-github-export', async () => {
    const repo = new RemoteRepo('site');
    allowKey(await generateKey());
    await allowServers({ local: 'listed', localList: ['ssh.github.com'] });
    const [, algorithm, key] = serverKey!.key.split(' ');
    const line = `ssh.github.com ${algorithm} ${key}`;
    await configure({ url: 'ssh://git@ssh.github.com/srv/git/site.git' }, { hostKey: line });
    const before = repo.head();

    const message = expect.stringContaining("GitHub's published keys");
    expect(await connectionResult()).toMatchObject({ ok: false, message, hostKey: null });
    expect(await runExport()).toMatchObject({
      lastExportStatus: 'error',
      lastExportError: message,
    });
    expect(repo.head()).toBe(before);
    expect((await client.put(`${API}/host-key`, { key: line })).status()).toBe(409);
  });

  test('refuses public servers that are not listed @api-github-export', async () => {
    await generateKey();
    await configure({ url: 'git@github.com:user/site.git' });
    await allowServers({ public: 'listed', publicList: ['*.example.com'] });
    expect(await connectionResult()).toMatchObject({
      ok: false,
      message: expect.stringContaining('not one of those that an admin allows'),
    });
  });

  test('refuses unsafe repository addresses @api-github-export', async () => {
    for (const [repoUrl, message] of [
      ['https://user:secret@github.com/user/site.git', 'password'],
      ['https://github.com/user/site.git?x=1', "'?'"],
      ['ssh://-oProxyCommand=id/site.git', 'invalid host'],
      ['ext::sh', 'must start with'],
    ]) {
      const res = await client.put(`${API}/config`, {
        enabled: false,
        repoUrl,
        branch: BRANCH,
        authMethod: 'pat',
        imageMode: 'full',
        interactiveJs: true,
      });
      expect(res.status(), repoUrl).toBe(400);
      expect(await res.text()).toContain(message);
    }
  });

  test('checks the server lists of the admin setting @api-github-export', async () => {
    const saved = (await (await admin.get(ADMIN_CONFIG)).json()).gitExportServers;
    const res = await admin.put(ADMIN_CONFIG, {
      appName: 'Must not be saved',
      gitExportServers: {
        public: 'listed',
        publicList: ['github.com', 'https://gitlab.com', 'git.example.com:8443'],
        local: 'listed',
        localList: ['169.254.169.254'],
      },
    });
    expect(res.status()).toBe(422);
    const { violations } = await res.json();
    expect(violations.map((v: { propertyPath: string }) => v.propertyPath)).toEqual([
      'gitExportServers.publicList',
      'gitExportServers.publicList',
      'gitExportServers.localList',
    ]);
    const config = await (await admin.get(ADMIN_CONFIG)).json();
    expect(config.gitExportServers).toEqual(saved);
    expect(config.appName).toBeNull();

    // Entries are stored in one form, and other settings stay
    const accepted = await admin.put(ADMIN_CONFIG, {
      gitExportServers: { ...ONLY_PUBLIC, local: 'all', localList: [' LOCALHOST:3000 ', ''] },
    });
    expect((await accepted.json()).gitExportServers.localList).toEqual(['localhost:3000']);
    const renamed = await (await admin.put(ADMIN_CONFIG, { appName: 'Shelf' })).json();
    expect(renamed.gitExportServers.localList).toEqual(['localhost:3000']);

    const forbidden = await client.put(ADMIN_CONFIG, { gitExportServers: ONLY_PUBLIC });
    expect(forbidden.status()).toBe(403);
  });

  for (const { name, link, target, targetSubdir } of [
    { name: 'the target folder', link: 'docs', target: UPLOADS_DIR, targetSubdir: 'docs' },
    { name: 'a folder above it', link: 'site', target: UPLOADS_DIR, targetSubdir: 'site/docs' },
    {
      name: 'the target folder and dangles',
      link: 'docs',
      target: `${UPLOADS_DIR}/missing`,
      targetSubdir: 'docs',
    },
  ]) {
    test(`refuses to export when a link replaces ${name} @api-github-export`, async () => {
      seedUploads();
      const repo = new RemoteRepo('site', (dir) => fs.symlinkSync(target, path.join(dir, link)));
      allowKey(await generateKey());
      await configure(repo, { targetSubdir });
      const before = repo.head();

      const result = await runExport();
      expectUploadsUntouched();
      expect(result.lastExportStatus).toBe('error');
      expect(result.lastExportError).toContain('symbolic link');
      expect(repo.head()).toBe(before);
    });
  }

  test('replaces links inside the target folder without following them @api-github-export', async () => {
    seedUploads();
    const repo = new RemoteRepo('site', (dir) => {
      fs.mkdirSync(path.join(dir, 'docs/deep'), { recursive: true });
      fs.symlinkSync(UPLOADS_DIR, path.join(dir, 'docs/assets'));
      fs.symlinkSync(UPLOADS_DIR, path.join(dir, 'docs/deep/link'));
      fs.symlinkSync(`${UPLOADS_DIR}/cover.txt`, path.join(dir, 'docs/index.html'));
    });
    allowKey(await generateKey());
    await configure(repo, { targetSubdir: 'docs' });

    expect(await runExport()).toMatchObject({ lastExportStatus: 'success' });
    expectUploadsUntouched();
    expect(repo.files().get('docs/index.html')).toBe('100644');
    expect(repo.files().get('docs/assets')).toBeUndefined();
    expect(repo.files().get('docs/assets/style.css')).toBe('100644');
    // A link that the site does not need stays a link
    expect(repo.files().get('docs/deep/link')).toBe('120000');
    // Files outside the target folder stay
    expect([...repo.files().keys()]).toContain('old.html');
  });

  test('an automatic export deletes only files of earlier exports @api-github-export', async () => {
    const foreign = ['.github/workflows/ci.yml', 'CNAME', 'README.md', 'src/main.rs'];
    const repo = new RemoteRepo('site', (dir) => {
      for (const file of foreign) {
        fs.mkdirSync(path.dirname(path.join(dir, file)), { recursive: true });
        fs.writeFileSync(path.join(dir, file), 'keep');
      }
    });
    allowKey(await generateKey());
    await configure(repo, { automatic: true });
    const page = `items/${itemId}/index.html`;

    expect(await renameItem('Dune 2')).toMatchObject({ lastExportStatus: 'success' });
    expect([...repo.files().keys()]).toEqual(expect.arrayContaining([...foreign, page]));

    const removeItem = async () => {
      expect((await client.delete(`/api/items/${itemId}`)).status()).toBe(204);
    };
    expect(await exportAfter(removeItem)).toMatchObject({ lastExportStatus: 'success' });
    expect([...repo.files().keys()]).toEqual(expect.arrayContaining(foreign));
    expect([...repo.files().keys()]).not.toContain(page);
  });

  test('edits do not postpone a manual export @api-github-export', async () => {
    const repo = new RemoteRepo('site');
    allowKey(await generateKey());
    await configure(repo, { automatic: true });

    const edit = async () => {
      expect((await client.patch(`/api/items/${itemId}`, { name: 'Dune 2' })).status()).toBe(200);
    };

    let done = false;
    const result = runExport().finally(() => {
      done = true;
    });
    // More often than the delay of 5 seconds
    while (!done) {
      await edit();
      await new Promise((resolve) => setTimeout(resolve, 500));
    }
    expect(await result).toMatchObject({ lastExportStatus: 'success' });
    // The export can be too short for an edit during it, so this needs one of its own
    expect(await exportAfter(edit)).toMatchObject({ lastExportStatus: 'success' });
    expect(repo.content()).toContain('Dune 2');
  });

  test('an edit during an export stays pending until it is exported @api-github-export', async () => {
    const repo = new RemoteRepo('site');
    allowKey(await generateKey());
    await configure(repo);
    const rename = async (name: string) => {
      expect((await client.patch(`/api/items/${itemId}`, { name })).status()).toBe(200);
    };
    // Edits count only while automatic exports are switched on
    await rename('Dune 1');
    expect(await pendingExports()).toEqual({ change: false, manual: false });
    await configure(repo, { automatic: true });

    const release = repo.holdPush();
    const first = runExport();
    await expect.poll(() => repo.isPushHeld(), { timeout: 20_000 }).toBe(true);
    expect(await pendingExports()).toEqual({ change: false, manual: true });
    await rename('Dune 2');
    expect(await pendingExports()).toEqual({ change: true, manual: true });
    release();

    expect(await first).toMatchObject({ lastExportStatus: 'success' });
    expect(await pendingExports()).toEqual({ change: true, manual: false });
    expect(repo.content()).not.toContain('Dune 2');

    expect(await exportAfter(async () => {})).toMatchObject({ lastExportStatus: 'success' });
    expect(await pendingExports()).toEqual({ change: false, manual: false });
    expect(repo.content()).toContain('Dune 2');
  });

  test('commits only pages that changed apart from their time @api-github-export', async () => {
    const shelf = `/api/collections/${collectionId}`;
    const twins: string[] = [];
    for (let i = 0; i < 2; i++) {
      const item = { name: 'Twin', collection: shelf, visibility: 'public' };
      twins.push((await created(client.post('/api/items', item))).id);
    }
    const relatedItems = twins.map((id) => `/api/items/${id}`);
    expect((await client.patch(`/api/items/${itemId}`, { relatedItems })).status()).toBe(200);
    const unselected = await created(
      client.post('/api/collections', { title: 'Diary', visibility: 'private' })
    );
    const repo = new RemoteRepo('site');
    allowKey(await generateKey());
    await configure(repo, { automatic: true });
    expect(await runExport()).toMatchObject({ lastExportStatus: 'success' });
    repo.backdate();
    const head = repo.head();
    const unchanged = { lastExportStatus: 'success', lastExportCommit: head };

    expect(await runExport()).toMatchObject(unchanged);
    expect(repo.head()).toBe(head);

    const editDiary = async () => {
      const res = await client.patch(`/api/collections/${unselected.id}`, { title: 'Diary 2' });
      expect(res.status()).toBe(200);
    };
    expect(await exportAfter(editDiary)).toMatchObject(unchanged);
    expect(repo.head()).toBe(head);

    // Rows that are written again move behind the others. For the item, PostgreSQL does that only
    // when an indexed column changes.
    const pool = getPool();
    for (const visibility of ['private', 'public']) {
      await pool.query('UPDATE koi_item SET final_visibility = $1 WHERE id = $2', [
        visibility,
        twins[0],
      ]);
    }
    const relation = [itemId, twins[0]];
    await pool.query(
      'DELETE FROM koi_item_related_item WHERE item_id = $1 AND related_item_id = $2',
      relation
    );
    await pool.query(
      'INSERT INTO koi_item_related_item (item_id, related_item_id) VALUES ($1, $2)',
      relation
    );
    expect(await runExport()).toMatchObject(unchanged);
    expect(repo.head()).toBe(head);

    const editItem = async () => {
      const res = await client.patch(`/api/items/${itemId}`, { description: 'Signed' });
      expect(res.status()).toBe(200);
    };
    const { lastExportCommit } = await exportAfter(editItem);
    expect(repo.head()).not.toBe(head);
    expect(lastExportCommit).toBe(repo.head());
    expect(repo.changedFiles()).toEqual([`items/${itemId}/index.html`]);
  });

  test('a manual export publishes only the private content that was confirmed @api-github-export', async () => {
    await addPrivateField('SECRET-FIELD');
    await addPrivateTag('SECRET-TAG');
    const repo = new RemoteRepo('site');
    allowKey(await generateKey());
    await configure(repo, { publicOnly: false });
    const before = repo.head();

    const first = await trigger();
    expect(first).toMatchObject({ ok: false, requiresConfirmation: true });
    expect(first.warnings.map((warning) => warning.kind).sort()).toEqual(['datum', 'tag']);

    // Content added after the list was shown is not covered by its confirmation
    await created(
      client.post('/api/items', {
        name: 'SECRET-ITEM',
        collection: `/api/collections/${collectionId}`,
        visibility: 'private',
      })
    );
    const second = await trigger({
      allowNonPublic: true,
      confirmationToken: first.confirmationToken,
    });
    expect(second).toMatchObject({ ok: false, requiresConfirmation: true });
    expect(second.warnings.map((warning) => warning.name)).toContain('SECRET-ITEM');
    expect(repo.head()).toBe(before);

    const confirmed = await runExport({
      allowNonPublic: true,
      confirmationToken: second.confirmationToken,
    });
    expect(confirmed.lastExportStatus).toBe('success');
    for (const secret of ['SECRET-FIELD', 'SECRET-TAG', 'SECRET-ITEM']) {
      expect(repo.content()).toContain(secret);
    }
  });

  test('an automatic export waits until private content is confirmed @api-github-export', async () => {
    await addPrivateField('SECRET-FIELD');
    await addPrivateTag('SECRET-TAG');
    const repo = new RemoteRepo('site');
    allowKey(await generateKey());
    await configure(repo, { publicOnly: false, automatic: true });
    const before = repo.head();

    expect(await renameItem('Dune 2')).toMatchObject({ lastExportStatus: 'needs_confirmation' });
    // It waits for the user, not for a restart
    expect(await pendingExports()).toEqual({ change: false, manual: false });
    expect(repo.head()).toBe(before);

    const { confirmationToken } = await trigger();
    expect(await runExport({ allowNonPublic: true, confirmationToken })).toMatchObject({
      lastExportStatus: 'success',
    });
    expect(repo.content()).toContain('SECRET-FIELD');

    // The confirmation is remembered, but only for what it covered
    expect(await renameItem('Dune 3')).toMatchObject({ lastExportStatus: 'success' });
    expect(repo.content()).toContain('Dune 3');
    const published = repo.head();
    expect(await exportAfter(() => addPrivateField('SECRET-NEW'))).toMatchObject({
      lastExportStatus: 'needs_confirmation',
    });
    expect(repo.head()).toBe(published);
  });

  test('a public-only export leaves private content out @api-github-export', async () => {
    expect((await (await client.get(`${API}/config`)).json()).respectPublicVisibilityOnly).toBe(
      true
    );
    await addPrivateField('SECRET-FIELD');
    await addPrivateTag('SECRET-TAG');
    const repo = new RemoteRepo('site');
    allowKey(await generateKey());
    await configure(repo, { publicOnly: true });

    expect(await runExport()).toMatchObject({ lastExportStatus: 'success' });
    expect(repo.content()).toContain('Dune');
    expect(repo.content()).not.toContain('SECRET');
  });

  test('lists follow the chosen order, but private values do not show in it @api-github-export', async () => {
    const settings = (itemsProperty: string, childrenProperty: string | null = null) => ({
      itemsDisplayConfiguration: { sortingProperty: itemsProperty, sortingDirection: 'DESC' },
      childrenDisplayConfiguration: { sortingProperty: childrenProperty, sortingDirection: 'DESC' },
    });
    const collection = `/api/collections/${collectionId}`;
    const res = await client.patch(collection, settings('Rank', 'koi-number-of-items'));
    expect(res.status(), await res.text()).toBe(200);
    const item = async (name: string, parent: string, rank?: string, visibility = 'public') => {
      const { id } = await created(
        client.post('/api/items', { name, collection: parent, visibility: rank ? 'public' : visibility })
      );
      if (rank) {
        const field = { type: 'number', label: 'Rank', value: rank, visibility };
        await created(client.post('/api/data', { item: `/api/items/${id}`, ...field }));
      }
    };
    await item('Volume 10', collection, '-1.5');
    await item('Volume 2', collection, '-1.5');
    await item('Best', collection, '10');
    await item('Good', collection, '9');
    await item('Secretly best', collection, '98765', 'private');
    for (const [title, count, hidden] of [['Few', 1, 3], ['Many', 2, 0]] as const) {
      const { id } = await created(
        client.post('/api/collections', { title, parent: collection, visibility: 'public' })
      );
      for (let i = 0; i < count + hidden; i++) {
        const visibility = i < count ? 'public' : 'private';
        await item(`${title} ${i}`, `/api/collections/${id}`, undefined, visibility);
      }
    }

    const repo = new RemoteRepo('site');
    allowKey(await generateKey());
    await configure(repo);
    expect(await runExport()).toMatchObject({ lastExportStatus: 'success' });
    const page = repo.file(`collections/${collectionId}/index.html`).toString();
    const names = ['Many', 'Few', 'Best', 'Good', 'Volume 2', 'Volume 10', 'Dune', 'Secretly best'];
    const places = names.map((name) => page.indexOf(`>${name}<`));
    expect(places).not.toContain(-1);
    expect(places).toEqual([...places].sort((a, b) => a - b));
    expect(repo.content()).not.toContain('98765');
  });

  test('wishlists and albums on the first page follow the chosen order @api-github-export', async () => {
    const configs = await (await client.get('/api/me/display-configurations')).json();
    const selected: Record<string, string[]> = { wishlists: [], albums: [] };
    for (const [lists, name, entries, parent] of [
      ['wishlists', 'name', 'wishes', 'wishlist'],
      ['albums', 'title', 'photos', 'album'],
    ]) {
      for (const [label, count, hidden] of [['Few', 1, 3], ['Many', 2, 0]] as const) {
        const { id } = await created(
          client.post(`/api/${lists}`, { [name]: `${label} ${lists}`, visibility: 'public' })
        );
        selected[lists].push(id);
        for (let i = 0; i < count + hidden; i++) {
          const visibility = i < count ? 'public' : 'private';
          const data = { [name]: `Entry ${i}`, [parent]: `/api/${lists}/${id}`, visibility };
          await created(client.post(`/api/${entries}`, data));
        }
      }
      const order = { sortingProperty: 'koi-number-of-items', sortingDirection: 'DESC' };
      const res = await client.patch(`/api/display-configurations/${configs[lists].id}`, order);
      expect(res.status(), await res.text()).toBe(200);
    }

    const repo = new RemoteRepo('site');
    allowKey(await generateKey());
    await configure(repo, selected);
    expect(await runExport()).toMatchObject({ lastExportStatus: 'success' });
    const page = repo.file('index.html').toString();
    for (const lists of ['wishlists', 'albums']) {
      const places = [`Many ${lists}`, `Few ${lists}`].map((name) => page.indexOf(`>${name}<`));
      expect(places[0]).toBeGreaterThan(-1);
      expect(places[1]).toBeGreaterThan(places[0]);
    }
  });

  /** Adds public content of every kind that can be switched off, named after its kind. */
  async function addOptionalContent(visibility = 'public') {
    const tag = await created(client.post('/api/tags', { label: 'KIND-TAG', visibility }));
    const tags = { tags: [`/api/tags/${tag.id}`] };
    expect((await client.patch(`/api/items/${itemId}`, tags)).status()).toBe(200);
    const wishlist = await created(
      client.post('/api/wishlists', { name: 'KIND-WISHLIST', visibility })
    );
    const album = await created(client.post('/api/albums', { title: 'KIND-ALBUM', visibility }));
    return { wishlists: [wishlist.id], albums: [album.id] };
  }

  test('leaves out tags, wishlists and albums while they are switched off @api-github-export', async () => {
    const selected = await addOptionalContent();
    const repo = new RemoteRepo('site');
    allowKey(await generateKey());
    await configure(repo, selected);

    const kinds = ['KIND-TAG', 'KIND-WISHLIST', 'KIND-ALBUM'];
    expect(await runExport()).toMatchObject({ lastExportStatus: 'success' });
    for (const kind of kinds) {
      expect(repo.content()).toContain(kind);
    }

    for (const [i, feature] of (['tags', 'wishlists', 'albums'] as const).entries()) {
      await setUserFeatures('alice', [feature], false);
      expect(await runExport()).toMatchObject({ lastExportStatus: 'success' });
      const content = repo.content();
      expect(content).toContain('Dune');
      for (const [k, kind] of kinds.entries()) {
        expect(content.includes(kind), `${kind} without ${feature}`).toBe(k !== i);
      }
      await setUserFeatures('alice', [feature], true);
    }
    // The selection is kept for when they are switched on again
    expect(await (await client.get(`${API}/config`)).json()).toMatchObject({
      selectedWishlistIds: selected.wishlists,
      selectedAlbumIds: selected.albums,
    });
  });

  test('switched-off private content needs no confirmation @api-github-export', async () => {
    const { wishlists, albums } = await addOptionalContent('private');
    await setUserFeatures('alice', ['tags', 'wishlists', 'albums'], false);
    const repo = new RemoteRepo('site');
    allowKey(await generateKey());
    await configure(repo, { publicOnly: false, wishlists, albums });

    const check = await client.post(`${API}/check-visibility`, {
      selectedCollectionIds: [collectionId],
      selectedWishlistIds: wishlists,
      selectedAlbumIds: albums,
      respectPublicVisibilityOnly: false,
    });
    expect(await check.json()).toMatchObject({ hasWarnings: false });
    expect(await runExport()).toMatchObject({ lastExportStatus: 'success' });
    expect(repo.content()).not.toContain('KIND-');

    await setUserFeatures('alice', ['tags', 'wishlists', 'albums'], true);
    const { requiresConfirmation, warnings } = await trigger();
    expect(requiresConfirmation).toBe(true);
    expect(warnings.map((warning) => warning.kind).sort()).toEqual(['album', 'tag', 'wishlist']);
  });

  test('switching a feature off updates an automatic export @api-github-export', async () => {
    const selected = await addOptionalContent();
    const repo = new RemoteRepo('site');
    allowKey(await generateKey());
    await configure(repo, { ...selected, automatic: true });
    expect(await renameItem('Dune 2')).toMatchObject({ lastExportStatus: 'success' });
    expect(repo.content()).toContain('KIND-TAG');

    const switchOff = async () => {
      const res = await client.patch('/api/me', { tagsFeatureEnabled: false });
      expect(res.status()).toBe(200);
    };
    expect(await exportAfter(switchOff)).toMatchObject({ lastExportStatus: 'success' });
    expect(repo.content()).not.toContain('KIND-TAG');
  });

  test('shows the entries of a list field @api-github-export', async () => {
    await created(
      client.post('/api/data', {
        item: `/api/items/${itemId}`,
        label: 'Languages',
        value: JSON.stringify(['English, UK', 'Polish']),
        type: 'list',
        visibility: 'public',
      })
    );
    const repo = new RemoteRepo('site');
    allowKey(await generateKey());
    await configure(repo);

    expect(await runExport()).toMatchObject({ lastExportStatus: 'success' });
    expect(repo.content()).toContain('<li>English, UK</li><li>Polish</li>');
  });

  test('publishes images without metadata and reports the skipped ones @api-github-export', async () => {
    const album = await created(
      client.post('/api/albums', { title: 'Trips', visibility: 'public' })
    );
    const photo = await created(
      client.post('/api/photos', {
        title: 'Beach',
        album: `/api/albums/${album.id}`,
        visibility: 'public',
      })
    );
    const image = pngWithComment('SECRET-PLACE');
    await created(
      client.uploadMultipart(`/api/photos/${photo.id}/image`, 'file', 'a.png', 'image/png', image)
    );
    const files: [string, Buffer][] = [
      ['map.png', image],
      ['damaged.png', image.subarray(0, 200)],
      ['notes.txt', Buffer.from('KEPT-NOTES')],
    ];
    for (const [name, content] of files) {
      const datum = await created(
        client.post('/api/data', {
          item: `/api/items/${itemId}`,
          label: name,
          type: 'file',
          visibility: 'public',
        })
      );
      await created(
        client.uploadMultipart(
          `/api/data/${datum.id}/file`,
          'fileFile',
          name,
          name.endsWith('.png') ? 'image/png' : 'text/plain',
          content
        )
      );
    }
    const repo = new RemoteRepo('site');
    allowKey(await generateKey());
    await configure(repo, { albums: [album.id] });

    const result = await runExport();
    expect(result).toMatchObject({ lastExportStatus: 'success' });
    expect(result.lastExportStats?.skippedFiles).toEqual([
      {
        name: expect.stringMatching(/^damaged\.png \(\w+\.png\)$/),
        reason: expect.stringContaining('damaged'),
      },
    ]);
    const images = [...repo.files().keys()].filter((file) => file.endsWith('.png'));
    expect(images).toHaveLength(2);
    expect(repo.content()).toContain('KEPT-NOTES');
    expect(repo.content()).not.toContain('SECRET-PLACE');
  });

  test('checks the maximum file size and keeps it if it is not sent @api-github-export', async () => {
    const save = (size: Record<string, unknown>) =>
      client.put(`${API}/config`, {
        enabled: false,
        repoUrl: '',
        branch: BRANCH,
        authMethod: 'pat',
        imageMode: 'full',
        interactiveJs: true,
        ...size,
      });
    const stored = async () => (await (await client.get(`${API}/config`)).json()).maxFileSizeMib;

    expect(await stored()).toBe(100);
    expect((await save({})).status()).toBe(200);
    expect(await stored()).toBe(100);
    expect((await save({ maxFileSizeMib: 10240 })).status()).toBe(200);
    for (const maxFileSizeMib of [0, -1, 10241, 2 ** 31, 1.5, '5']) {
      const status = (await save({ maxFileSizeMib })).status();
      expect([400, 422], `${maxFileSizeMib}`).toContain(status);
    }
    expect((await save({})).status()).toBe(200);
    expect(await stored()).toBe(10240);
  });

  test('publishes videos that play and leaves out large files @api-github-export', async ({
    page,
  }) => {
    const video = await recordVideo(page);
    const large = Buffer.alloc(1024 * 1024 + 1, 'x');
    const addFile = async (owner: object, label: string, type: 'video' | 'file', data: Buffer) => {
      const datum = await created(
        client.post('/api/data', { ...owner, label, type, visibility: 'public' })
      );
      const [field, name, mime] =
        type === 'video'
          ? ['fileVideo', 'clip.webm', 'video/webm']
          : ['fileFile', 'large.pdf', 'application/pdf'];
      await created(
        client.uploadMultipart(`/api/data/${datum.id}/${type}`, field, name, mime, data)
      );
      return datum.id;
    };
    const item = { item: `/api/items/${itemId}` };
    await addFile(item, 'Clip', 'video', video);
    await addFile({ collection: `/api/collections/${collectionId}` }, 'Tour', 'video', video);
    await addFile(item, 'Large clip', 'video', padVideo(video, large.length));
    await addFile(item, 'Large file', 'file', large);
    const missing = await addFile(item, 'Missing clip', 'video', video);
    await getPool().query("UPDATE koi_datum SET video = 'uploads/gone.webm' WHERE id = $1", [
      missing,
    ]);

    const repo = new RemoteRepo('site');
    allowKey(await generateKey());
    const options = { imageMode: 'thumbnails_only', interactiveJs: false };
    await configure(repo, { ...options, maxFileSizeMib: 1 });
    const result = await runExport();
    expect(result).toMatchObject({ lastExportStatus: 'success' });
    const tooLarge = expect.stringContaining('larger than the maximum');
    expect(result.lastExportStats?.skippedFiles).toEqual([
      { name: expect.stringMatching(/^Large clip /), reason: tooLarge },
      { name: expect.stringMatching(/^large\.pdf /), reason: tooLarge },
      { name: 'Missing clip (gone.webm)', reason: 'The file is missing' },
    ]);

    await serveSite(page, repo);
    for (const folder of [`items/${itemId}`, `collections/${collectionId}`]) {
      await page.goto(`http://site.test/${folder}/index.html`);
      const played = await playVideo(page);
      expect(played.width).toBe(64);
      expect(played.time).toBeGreaterThan(0);
    }
    await page.goto(`http://site.test/items/${itemId}/index.html`);
    await expect(page.getByText('Not published: ')).toHaveCount(3);

    await configure(repo, { ...options, maxFileSizeMib: 2 });
    const second = await runExport();
    expect(second.lastExportStats?.skippedFiles).toHaveLength(1);
    const sizes = [...repo.files().keys()]
      .filter((file) => file.startsWith('assets/media/'))
      .map((file) => repo.file(file).length);
    expect(sizes.filter((size) => size === large.length)).toHaveLength(2);
  });

  test('publishes videos without metadata and reports the skipped ones @api-github-export', async ({
    page,
  }) => {
    // Made with ffmpeg from its test picture and a tone, with an invented place, a device and a
    // date. It has VP9 and Opus, because the browser of the tests may not play H.264.
    const video = fs.readFileSync(path.join(__dirname, '../../../fixtures/rust/phone.mp4'));
    expect(video.includes('SECRET-PLACE')).toBe(true);
    const item = `/api/items/${itemId}`;
    const add = async (label: string, type: 'video' | 'file', name: string, content: Buffer) => {
      const datum = await created(
        client.post('/api/data', { item, label, type, visibility: 'public' })
      );
      const field = type === 'video' ? 'fileVideo' : 'fileFile';
      const mime = type === 'video' ? 'video/mp4' : 'application/octet-stream';
      const upload = client.uploadMultipart(
        `/api/data/${datum.id}/${type}`,
        field,
        name,
        mime,
        content
      );
      return (await created(upload)) as { id: string; video: string | null };
    };
    const clip = await add('Clip', 'video', 'clip.mp4', video);
    await add('Damaged clip', 'video', 'damaged.mp4', video.subarray(0, -100));
    await add('Movie', 'file', 'movie.mov', video);
    const avi = Buffer.from('RIFF\0\0\0\0AVI LIST SECRET-PLACE');
    await add('Old movie', 'file', 'old.avi', avi);

    const repo = new RemoteRepo('site');
    allowKey(await generateKey());
    await configure(repo, {});
    const result = await runExport();
    expect(result).toMatchObject({ lastExportStatus: 'success' });
    expect(result.lastExportStats?.skippedFiles).toEqual([
      { name: expect.stringMatching(/^Damaged clip /), reason: expect.stringContaining('damaged') },
      { name: expect.stringMatching(/^old\.avi /), reason: expect.stringContaining('format') },
    ]);
    const media = [...repo.files().keys()].filter((file) => file.startsWith('assets/media/'));
    expect(media).toHaveLength(2);
    for (const file of media) {
      expect(repo.file(file).length).toBe(video.length);
    }
    // Everything but the file of the seed and the list that the export writes for itself
    const others = ['old.html', '.koillection-exported-files.json'];
    const site = [...repo.files().keys()].filter((file) => !others.includes(file));
    const size = site.reduce((sum, file) => sum + repo.file(file).length, 0);
    expect(result.lastExportStats?.siteSize).toBe(size);
    expect(repo.content()).not.toMatch(/SECRET|12\.3456/);

    await serveSite(page, repo);
    await page.goto(`http://site.test/items/${itemId}/index.html`);
    const played = await playVideo(page);
    expect(played.width).toBe(64);
    expect(played.time).toBeGreaterThan(0.9);

    const upload = path.join(UPLOADS_DIR, clip.video!.replace(/^uploads\//, ''));
    expect(fs.readFileSync(upload).equals(video)).toBe(true);
    // The same video always gives the same file
    const again = await runExport();
    expect(again.lastExportCommit).toBe(result.lastExportCommit);
  });

  /** Fills the collection and adds an album and a wishlist. Texts try to break out of the markup. */
  async function addSiteContent(): Promise<{ albums: string[]; wishlists: string[] }> {
    const visibility = 'public';
    const add = async (path: string, data: Record<string, unknown>) =>
      (await created(client.post(path, { visibility, ...data }))).id;
    const upload = async (path: string, field: string, width: number, height: number) => {
      const png = createTestPng(width, height);
      await created(client.uploadMultipart(path, field, 'picture.png', 'image/png', png));
    };
    const collection = `/api/collections/${collectionId}`;
    const tags = [`/api/tags/${await add('/api/tags', { label: `"><b>'x'|y` })}`];
    const child = await add('/api/collections', { title: 'Novels', parent: collection });
    const second = await add('/api/items', { name: EVIL_NAME, collection, tags, quantity: 2 });
    await add('/api/items', { name: 'Deep', collection: `/api/collections/${child}` });
    await upload(`/api/items/${second}/image`, 'file', 60, 60);
    const wishlist = await add('/api/wishlists', { name: 'To find' });
    await add('/api/wishes', {
      name: 'Lamp',
      wishlist: `/api/wishlists/${wishlist}`,
      url: 'https://shop.example.test/lamp?a=1&b=2',
      comment: '<i>Green</i>',
    });
    const album = await add('/api/albums', { title: 'Autumn' });
    for (const [title, width, comment] of [
      ['Fog', 300, 'At <noon>'],
      ['Boats', 100, null],
      ['Hills', 200, null],
    ] as const) {
      const data = { title, comment, place: 'Coast', album: `/api/albums/${album}` };
      await upload(`/api/photos/${await add('/api/photos', data)}/image`, 'file', width, 100);
    }
    return { albums: [album], wishlists: [wishlist] };
  }

  for (const folder of ['', 'docs']) {
    test(`the site works ${folder ? 'in a folder' : 'at the root'} with JavaScript @api-github-export`, async ({
      page,
    }) => {
      const { albums, wishlists } = await addSiteContent();
      const repo = new RemoteRepo('site');
      allowKey(await generateKey());
      await configure(repo, { albums, wishlists, targetSubdir: folder });
      expect(await runExport()).toMatchObject({ lastExportStatus: 'success' });
      const others = await serveSite(page, repo);
      const base = `http://site.test/${folder && `${folder}/`}`;
      const errors: string[] = [];
      page.on('pageerror', (error) => errors.push(error.message));

      await page.goto(`${base}index.html`);
      await expect(page.getByRole('heading', { level: 1 })).toHaveText('Export');
      await expect(page.locator('.facts span')).toHaveText([
        '2 collections',
        '3 items',
        '1 wishlist',
        '1 album',
      ]);
      const fonts = () =>
        page.evaluate(async () => {
          await document.fonts.ready;
          return [...document.fonts].filter((f) => f.status === 'loaded').map((f) => f.family);
        });
      expect((await fonts()).sort()).toEqual(['Cooper Hewitt', 'Figtree']);

      // Search with the keyboard
      const search = page.getByRole('combobox', { name: 'Search' });
      const options = page.getByRole('option');
      await search.fill('autumn');
      await expect(options).toHaveCount(4);
      await expect(options.filter({ hasText: 'Fog' })).toContainText('Photo · Autumn');
      await search.fill('onerror');
      await expect(options.locator('b')).toHaveText([EVIL_NAME]);
      await search.press('Escape');
      await expect(options).toHaveCount(0);
      await search.fill('nowhere');
      await expect(page.getByText('Nothing found for “nowhere”.')).toBeVisible();
      await search.fill('o');
      await search.press('ArrowUp');
      const last = options.last();
      await expect(last).toHaveAttribute('aria-selected', 'true');
      await expect(search).toHaveAttribute('aria-activedescendant', (await last.getAttribute('id'))!);
      await search.fill('deep');
      await expect(options).toHaveCount(1);
      await search.press('ArrowDown');
      await search.press('Enter');
      await expect(page.getByRole('heading', { level: 1 })).toHaveText('Deep');
      const crumbs = page.getByRole('navigation', { name: 'Breadcrumb' });
      await expect(crumbs.getByRole('listitem')).toHaveText([
        'Home',
        'Collections',
        'Shelf',
        'Novels',
        'Deep',
      ]);

      // Filter by tag
      await crumbs.getByRole('link', { name: 'Shelf' }).click();
      const items = page.locator('.items b');
      await expect(items).toHaveCount(2);
      const filter = page.getByRole('group', { name: 'Show items with the tag' });
      await filter.getByRole('button', { name: `"><b>'x'|y` }).click();
      await expect(items.filter({ visible: true })).toHaveText([EVIL_NAME]);
      await filter.getByRole('button', { name: 'All' }).click();
      await expect(items.filter({ visible: true })).toHaveCount(2);
      await page.getByRole('link', { name: EVIL_NAME }).click();
      await expect(page.getByRole('heading', { level: 1 })).toHaveText(EVIL_NAME);
      await expect(page.getByText('2 copies')).toBeVisible();
      expect(await page.title()).toBe(`${EVIL_NAME} — Export`);

      // Enlarge photos
      await page.goto(`${base}albums/${albums[0]}/index.html`);
      await expect(page.getByText('At <noon>')).toBeHidden();
      await page.locator('.photos').getByRole('link', { name: 'Fog' }).click();
      const viewer = page.getByRole('dialog');
      const position = viewer.locator('[aria-live]');
      await expect(viewer.getByRole('heading')).toHaveText('Fog');
      await expect(viewer).toContainText('At <noon>');
      const first = (await position.textContent())!;
      await page.keyboard.press('ArrowRight');
      await expect(viewer.getByRole('heading')).not.toHaveText('Fog');
      await viewer.getByRole('button', { name: 'Previous' }).click();
      await expect(position).toHaveText(first);
      await page.keyboard.press('Escape');
      await expect(viewer).toBeHidden();

      await page.goto(`${base}wishlists/${wishlists[0]}/index.html`);
      await expect(page.getByRole('link', { name: 'shop.example.test' })).toHaveAttribute(
        'href',
        'https://shop.example.test/lamp?a=1&b=2'
      );
      expect(errors).toEqual([]);
      expect(others, 'nothing may come from another host').toEqual([]);
      expect((await runExport()).lastExportCommit).toBe(repo.head());
      expect(repo.changedFiles()).toContain(`${folder && `${folder}/`}assets/style.css`);
    });
  }

  test('the site works without JavaScript @api-github-export', async ({ browser }) => {
    const { albums, wishlists } = await addSiteContent();
    const repo = new RemoteRepo('site');
    allowKey(await generateKey());
    for (const interactiveJs of [true, false]) {
      await configure(repo, { albums, wishlists, interactiveJs });
      expect(await runExport()).toMatchObject({ lastExportStatus: 'success' });
      expect(repo.files().has('assets/app.js')).toBe(interactiveJs);
      expect(repo.files().has('assets/search-index.json')).toBe(interactiveJs);
      const viewport = { width: 360, height: 740 };
      const context = await browser.newContext({ javaScriptEnabled: false, viewport });
      const page = await context.newPage();
      const others = await serveSite(page, repo);
      const pages = [...repo.files().keys()].filter((file) => file.endsWith('index.html'));
      expect(pages).toHaveLength(11);
      for (const file of pages) {
        await page.goto(`http://site.test/${file}`);
        await expect(page.getByRole('heading', { level: 1 }), file).toBeVisible();
        await expect(page.locator('input, button').filter({ visible: true }), file).toHaveCount(0);
        const wide = page.locator('body *').filter({ visible: true });
        const right = await wide.evaluateAll((all) =>
          Math.max(...all.map((element) => element.getBoundingClientRect().right))
        );
        expect(Math.round(right), file).toBeLessThanOrEqual(360);
      }
      await page.goto(`http://site.test/albums/${albums[0]}/index.html`);
      await expect(page.getByText('At <noon>')).toBeVisible();
      await page.locator('.photos').getByRole('link', { name: 'Fog' }).click();
      await expect(page).toHaveURL(/\/assets\/media\/.*\.png$/);
      expect(others, 'nothing may come from another host').toEqual([]);
      await context.close();
    }
  });
});

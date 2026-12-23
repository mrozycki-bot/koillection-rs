import { execFileSync } from 'child_process';
import fs from 'fs';
import os from 'os';
import path from 'path';
import { APIResponse, test, expect } from '@playwright/test';
import { resetDatabase, seedUser, setUserFeatures, getPool, closePool } from '../../fixtures/db';
import { ApiClient } from '../../fixtures/api-client';

const UPLOADS_DIR = process.env.UPLOADS_DIR ?? '';
const GIT_REPOS_DIR = process.env.GIT_REPOS_DIR ?? '';
const GIT_SERVER_URL = process.env.GIT_SERVER_URL ?? '';
const BRANCH = 'gh-pages';
const API = '/api/exports/github-pages';
const ADMIN_CONFIG = '/api/admin/configuration';
const ONLY_PUBLIC = { public: 'all', publicList: [], local: 'none', localList: [] };

interface ExportResult {
  lastExportStatus: string | null;
  lastExportError: string | null;
}

interface TriggerResult {
  ok: boolean;
  requiresConfirmation: boolean;
  warnings: { kind: string; name: string }[];
  confirmationToken: string | null;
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
    const seed = fs.mkdtempSync(path.join(os.tmpdir(), 'export-seed-'));
    try {
      git(seed, 'init', '-b', BRANCH);
      fs.writeFileSync(path.join(seed, 'old.html'), 'old');
      populate(seed);
      git(seed, 'add', '-A');
      git(seed, 'commit', '-m', 'seed');
      git(seed, 'push', this.dir, BRANCH);
    } finally {
      fs.rmSync(seed, { recursive: true, force: true });
    }
  }

  head(): string {
    return git(this.dir, 'rev-parse', BRANCH).trim();
  }

  /** Paths on the export branch, with their Git file modes. */
  files(): Map<string, string> {
    const lines = git(this.dir, 'ls-tree', '-r', BRANCH).trim().split('\n');
    return new Map(lines.map((line) => [line.split('\t')[1], line.split(' ')[0]]));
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
if (process.env.TARGET === 'rust-yew') {
  test.describe('@api-github-export GitHub Pages export', () => {
    let client: ApiClient;
    let admin: ApiClient;
    let collectionId: string;
    let itemId: string;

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

    async function connectionResult(): Promise<{ ok: boolean; message: string }> {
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
        imageMode: 'full',
        interactiveJs: true,
        debounceSeconds: 5,
      });
      expect(res.status(), await res.text()).toBe(200);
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
      expect([...repo.files().keys()]).not.toContain('old.html');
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
      expect([...repo.files().values()]).not.toContain('120000');
      // Files outside the target folder stay
      expect([...repo.files().keys()]).toContain('old.html');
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
  });
}

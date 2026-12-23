import { Pool } from 'pg';
import crypto from 'crypto';
import fs from 'fs';
import path from 'path';

const DATABASE_URL =
  process.env.DATABASE_URL ?? 'postgresql://postgres:password@localhost:5432/koillection';
const UPLOADS_DIR = process.env.UPLOADS_DIR ?? '';

let pool: Pool | null = null;

export function getPool(): Pool {
  if (!pool) {
    pool = new Pool({ connectionString: DATABASE_URL });
  }
  return pool;
}

export async function closePool(): Promise<void> {
  if (pool) {
    await pool.end();
    pool = null;
  }
}

export function uuidv7(): string {
  const now = BigInt(Date.now());
  const bytes = crypto.randomBytes(16);
  bytes[0] = Number((now >> 40n) & 0xffn);
  bytes[1] = Number((now >> 32n) & 0xffn);
  bytes[2] = Number((now >> 24n) & 0xffn);
  bytes[3] = Number((now >> 16n) & 0xffn);
  bytes[4] = Number((now >> 8n) & 0xffn);
  bytes[5] = Number(now & 0xffn);
  bytes[6] = (bytes[6] & 0x0f) | 0x70;
  bytes[8] = (bytes[8] & 0x3f) | 0x80;
  const hex = bytes.toString('hex');
  return `${hex.slice(0, 8)}-${hex.slice(8, 12)}-${hex.slice(12, 16)}-${hex.slice(16, 20)}-${hex.slice(20)}`;
}

// Standard bcrypt ($2y$10$) hash of "Password123!" (compatible with PHP password_verify & Rust bcrypt)
export const DEFAULT_PASSWORD = 'Password123!';
export const DEFAULT_PASSWORD_HASH =
  '$2y$10$92IXUNpkjO0rOQ5byMi.Ye4oKoEa3Ro9llC/.og/at2.uheWG/igi'; // replaced dynamically if needed; see seedPasswordHash

const USER_TABLES = [
  'koi_item_tag',
  'koi_item_related_item',
  'koi_datum',
  'koi_loan',
  'koi_item',
  'koi_import',
  'koi_collection',
  'koi_tag',
  'koi_tag_category',
  'koi_field',
  'koi_template',
  'koi_choice_list',
  'koi_wish',
  'koi_wishlist',
  'koi_photo',
  'koi_album',
  'koi_inventory',
  'koi_log',
  'koi_path',
  'koi_scraper',
  'koi_search_filter',
  'koi_search_block',
  'koi_search',
  'koi_error',
  'koi_display_configuration',
  'koi_user',
];

export async function resetDatabase(): Promise<void> {
  const client = await getPool().connect();
  try {
    await client.query('BEGIN');
    // Null circular FKs on koi_user before truncating
    await client.query(`
      UPDATE koi_user
      SET collections_display_configuration_id = NULL,
          wishlists_display_configuration_id = NULL,
          albums_display_configuration_id = NULL
    `);
    await client.query(`TRUNCATE TABLE ${USER_TABLES.join(', ')} CASCADE`);

    // Reset koi_configuration to default Koillection v1.9.1 state
    await client.query(`UPDATE koi_configuration SET value = NULL`);
    await client.query(
      `UPDATE koi_configuration SET value = '1' WHERE label IN ('enable-scraping', 'enable-import')`
    );

    // Clear messenger queue if present
    await client.query(`
      DO $$ BEGIN
        IF EXISTS (SELECT 1 FROM information_schema.tables WHERE table_name = 'doctrine_messenger_message') THEN
          TRUNCATE TABLE doctrine_messenger_message;
        END IF;
      END $$;
    `);
    await client.query('COMMIT');
  } catch (err) {
    await client.query('ROLLBACK');
    throw err;
  } finally {
    client.release();
  }

  // Clean uploaded files if uploads volume is mounted
  if (UPLOADS_DIR && fs.existsSync(UPLOADS_DIR)) {
    for (const entry of fs.readdirSync(UPLOADS_DIR)) {
      if (entry === '.gitkeep') continue;
      fs.rmSync(path.join(UPLOADS_DIR, entry), { recursive: true, force: true });
    }
  }
}

export interface SeedUserOptions {
  username: string;
  email?: string;
  passwordHash?: string;
  roles?: string[];
  enabled?: boolean;
  visibility?: 'public' | 'internal' | 'private';
  diskSpaceAllowed?: number;
}

export interface SeededUser {
  id: string;
  username: string;
  email: string;
  password: string;
}

// Pre-generated verified PHP bcrypt ($2y$10$) hash for "Password123!"
let cachedPasswordHash =
  '$2y$10$9DxLbrCAxYdK3k82uj5T8eM24emT.8sRnw6chEgzu88QfqWcebeVS';

export function setDefaultPasswordHash(hash: string): void {
  cachedPasswordHash = hash;
}

export async function seedUser(opts: SeedUserOptions): Promise<SeededUser> {
  const id = uuidv7();
  const colDcId = uuidv7();
  const wishDcId = uuidv7();
  const albumDcId = uuidv7();
  const email = opts.email ?? `${opts.username}@example.com`;
  const roles = JSON.stringify(opts.roles ?? ['ROLE_USER']);
  const enabled = opts.enabled ?? true;
  const visibility = opts.visibility ?? 'private';
  const diskSpaceAllowed = opts.diskSpaceAllowed ?? 536870912;
  const passwordHash = opts.passwordHash ?? cachedPasswordHash;
  const now = new Date().toISOString();

  const client = await getPool().connect();
  try {
    await client.query('BEGIN');
    await client.query(
      `INSERT INTO koi_user (
        id, username, email, password, enabled, roles, currency, locale, timezone,
        date_format, first_day_of_week, disk_space_allowed, visibility, theme,
        wishlists_feature_enabled, tags_feature_enabled, signs_feature_enabled,
        albums_feature_enabled, loans_feature_enabled, templates_feature_enabled,
        history_feature_enabled, statistics_feature_enabled, scraping_feature_enabled,
        import_feature_enabled, search_in_data_by_default_enabled,
        display_items_name_in_grid_view, search_results_display_mode, created_at
      ) VALUES (
        $1, $2, $3, $4, $5, $6, 'EUR', 'en', 'UTC',
        'Y-m-d', 1, $7, $8, 'browser',
        true, true, true,
        true, true, true,
        true, true, true,
        true, false,
        false, 'grid', $9
      )`,
      [id, opts.username, email, passwordHash, enabled, roles, diskSpaceAllowed, visibility, now]
    );

    for (const dcId of [colDcId, wishDcId, albumDcId]) {
      await client.query(
        `INSERT INTO koi_display_configuration (
          id, owner_id, display_mode, sorting_direction,
          show_visibility, show_actions, show_number_of_children,
          show_number_of_items, show_item_quantities, columns, created_at
        ) VALUES ($1, $2, 'grid', 'ASC', true, true, true, true, false, '[]', $3)`,
        [dcId, id, now]
      );
    }

    await client.query(
      `UPDATE koi_user
       SET collections_display_configuration_id = $1,
           wishlists_display_configuration_id = $2,
           albums_display_configuration_id = $3
       WHERE id = $4`,
      [colDcId, wishDcId, albumDcId, id]
    );
    await client.query('COMMIT');
  } catch (err) {
    await client.query('ROLLBACK');
    throw err;
  } finally {
    client.release();
  }

  return { id, username: opts.username, email, password: DEFAULT_PASSWORD };
}

export async function setConfiguration(label: string, value: string | null): Promise<void> {
  await getPool().query(`UPDATE koi_configuration SET value = $1 WHERE label = $2`, [value, label]);
}

export async function setUserVisibility(
  username: string,
  visibility: 'public' | 'internal' | 'private'
): Promise<void> {
  await getPool().query(`UPDATE koi_user SET visibility = $1 WHERE username = $2`, [
    visibility,
    username,
  ]);
}

export type UserFeature =
  | 'wishlists'
  | 'tags'
  | 'signs'
  | 'albums'
  | 'loans'
  | 'templates'
  | 'history'
  | 'statistics'
  | 'scraping'
  | 'import';

/** Switches the given features of a user on or off, as their settings page does. */
export async function setUserFeatures(
  username: string,
  features: UserFeature[],
  enabled: boolean
): Promise<void> {
  const columns = features.map((feature) => `${feature}_feature_enabled = $1`).join(', ');
  await getPool().query(`UPDATE koi_user SET ${columns} WHERE username = $2`, [enabled, username]);
}

export async function setUserEnabled(username: string, enabled: boolean): Promise<void> {
  await getPool().query(`UPDATE koi_user SET enabled = $1 WHERE username = $2`, [
    enabled,
    username,
  ]);
}

export async function seedInventory(
  ownerId: string,
  name: string,
  content: unknown[] = []
): Promise<string> {
  const id = uuidv7();
  await getPool().query(
    `INSERT INTO koi_inventory (id, owner_id, name, content, created_at) VALUES ($1, $2, $3, $4, $5)`,
    [id, ownerId, name, JSON.stringify(content), new Date().toISOString()]
  );
  return id;
}

export async function getUserPasswordHash(username: string): Promise<string> {
  const res = await getPool().query(`SELECT password FROM koi_user WHERE username = $1`, [
    username,
  ]);
  if (!res.rows[0]) {
    throw new Error(`User not found: ${username}`);
  }
  return res.rows[0].password as string;
}

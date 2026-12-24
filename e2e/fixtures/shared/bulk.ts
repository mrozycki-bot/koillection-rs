import { getPool, uuidv7 } from './db';

type Row = Record<string, unknown>;

const COUNTERS = { counters: {}, prices: {} };
const VISIBLE = { visibility: 'public', final_visibility: 'public' };

/** Values of the required columns, so that tests only name what matters to them. */
const DEFAULTS: Record<string, Row> = {
  koi_collection: { ...VISIBLE, color: '3366ff', seen_counter: 0, cached_values: COUNTERS },
  koi_item: { ...VISIBLE, quantity: 1, seen_counter: 0 },
  koi_tag: { visibility: 'public', seen_counter: 0 },
  koi_tag_category: { color: '3366ff' },
  koi_wishlist: { ...VISIBLE, color: '3366ff', seen_counter: 0, cached_values: COUNTERS },
  koi_wish: { ...VISIBLE, position: 0 },
  koi_album: { ...VISIBLE, color: '3366ff', seen_counter: 0, cached_values: COUNTERS },
  koi_photo: VISIBLE,
  koi_inventory: { content: [] },
  koi_choice_list: { choices: ['a'] },
  koi_log: { type: 'create', object_class: 'App\\Entity\\Item', object_deleted: false },
};

const NORMALIZED: Record<string, string> = {
  title: 'normalized_title',
  name: 'normalized_name',
  label: 'normalized_label',
};

const CREATED_AT = '2026-01-15T12:00:00';

/** Inserts all rows with one statement and returns their ids. Much faster than the API. */
export async function insertMany(
  table: string,
  ownerId: string,
  count: number,
  row: (index: number) => Row
): Promise<string[]> {
  const rows = Array.from({ length: count }, (_, i) => {
    const values: Row = {
      id: uuidv7(),
      owner_id: ownerId,
      created_at: CREATED_AT,
      ...DEFAULTS[table],
      ...row(i),
    };
    for (const [column, normalized] of Object.entries(NORMALIZED)) {
      if (typeof values[column] === 'string') {
        values[normalized] = (values[column] as string).toLowerCase();
      }
    }
    return values;
  });
  await insertRows(table, rows);
  return rows.map((r) => r.id as string);
}

/** Inserts rows as they are. Columns that a row does not name are NULL. */
export async function insertRows(table: string, rows: Row[]): Promise<void> {
  await getPool().query(
    `INSERT INTO ${table} SELECT * FROM jsonb_populate_recordset(NULL::${table}, $1::jsonb)`,
    [JSON.stringify(rows)]
  );
}

/** `Name 007`: sorts by number in every collation. */
export const numbered = (name: string, index: number) =>
  `${name} ${String(index).padStart(3, '0')}`;

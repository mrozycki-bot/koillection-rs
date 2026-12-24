import { getPool } from '../shared/db';

export async function getUserPasswordHash(username: string): Promise<string> {
  const res = await getPool().query(`SELECT password FROM koi_user WHERE username = $1`, [
    username,
  ]);
  if (!res.rows[0]) {
    throw new Error(`User not found: ${username}`);
  }
  return res.rows[0].password as string;
}

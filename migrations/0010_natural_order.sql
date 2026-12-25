-- Sorts names as people expect and as Legacy PHP does (ArraySorter): numbers in them by value
-- ("Volume 2" before "Volume 10"), and accents and upper case only if there is no other difference.
-- No table, column or index uses this collation, so it does not matter to Legacy PHP, and an update
-- of the ICU library cannot damage anything.
DO $$
BEGIN
    CREATE COLLATION IF NOT EXISTS koi_natural (provider = icu, locale = 'und-u-kn');
    PERFORM 'a' < 'b' COLLATE koi_natural;
EXCEPTION WHEN feature_not_supported OR undefined_object THEN
    -- PostgreSQL was built without ICU, or the encoding of the database does not support it
    RAISE WARNING 'Names are sorted without regard to numbers, because ICU is not available: %', SQLERRM;
    EXECUTE format(
        'CREATE COLLATION IF NOT EXISTS koi_natural (provider = libc, locale = %L)',
        (SELECT datcollate FROM pg_database WHERE datname = current_database())
    );
END
$$;

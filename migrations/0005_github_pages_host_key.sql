-- The key of the SSH server that the owner has confirmed for the export, as one line of a
-- known_hosts file. It names the server, so it does not count for another one. Empty for existing
-- rows: exports over SSH to servers other than GitHub wait until the owner confirms the key.
ALTER TABLE koi_github_pages_config
    ADD COLUMN IF NOT EXISTS ssh_host_key TEXT DEFAULT NULL;

ALTER TABLE narinfo_cache
ADD COLUMN storage TEXT NOT NULL DEFAULT 'local' CHECK (
  storage IN ('local', 's3', 'nix_store')
);

UPDATE narinfo_cache SET storage = 's3' WHERE file_hash IS NOT NULL;

ALTER TABLE narinfo_cache ALTER COLUMN storage DROP DEFAULT;

-- Slot n is the GC root `<gc_roots_dir>/slot-n` on the cache's Nix store
-- host. A free slot's root points at a path that never exists.
CREATE TABLE IF NOT EXISTS nix_store_roots (
  slot INTEGER PRIMARY KEY,
  store_path TEXT UNIQUE,
  claimed_at TIMESTAMPTZ NOT NULL DEFAULT NOW()
);

--: NixStoreRootRow(store_path?)

--! find_slot
UPDATE nix_store_roots
SET claimed_at = NOW()
WHERE store_path = :store_path
RETURNING slot;

--! claim_free_slot
UPDATE nix_store_roots
SET store_path = :store_path, claimed_at = NOW()
WHERE slot = (
  SELECT slot
  FROM nix_store_roots
  WHERE store_path IS NULL
  ORDER BY slot
  LIMIT 1
  FOR UPDATE SKIP LOCKED
)
RETURNING slot;

--! add_slot
INSERT INTO nix_store_roots (slot, store_path)
SELECT COALESCE(MAX(slot) + 1, 0), :store_path FROM nix_store_roots
RETURNING slot;

--! release_slot
UPDATE nix_store_roots
SET store_path = NULL
WHERE slot = :slot AND store_path = :store_path;

--! list_slots : NixStoreRootRow
SELECT slot, store_path FROM nix_store_roots ORDER BY slot;

--! list_slots_for : NixStoreRootRow
SELECT slot, store_path
FROM nix_store_roots
WHERE store_path = ANY(:store_paths)
ORDER BY slot;

-- Rooted for an upload that was never published.
--! list_orphaned_slots : NixStoreRootRow
SELECT r.slot, r.store_path
FROM nix_store_roots r
WHERE r.store_path IS NOT NULL
  AND r.claimed_at < :cutoff
  AND NOT EXISTS (
    SELECT 1 FROM narinfo_cache n WHERE n.store_path = r.store_path
  )
ORDER BY r.slot;

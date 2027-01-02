-- Project visibility includes direct and shared ownership.
--: NarinfoCacheRow(file_hash?, file_size?, deriver?, sig?, ca?, build_id?, project_id?, last_fetched_at?)
--: DeletedNarRow()
--: CacheGcCandidateRow()

--! upsert (file_hash?, file_size?, deriver?, sig?, ca?, build_id?, project_id?)
INSERT INTO
  narinfo_cache (
    store_path, nar_hash, nar_size, file_hash, file_size, compression, url,
    deriver, "references", sig, ca, build_id, project_id, storage, updated_at
  )
VALUES
  (
    :store_path, :nar_hash, :nar_size, :file_hash, :file_size, :compression,
    :url, :deriver, :references, :sig, :ca, :build_id, :project_id, :storage,
    NOW()
  )
ON CONFLICT (store_path) DO UPDATE
SET
  nar_hash = EXCLUDED.nar_hash,
  nar_size = EXCLUDED.nar_size,
  file_hash = EXCLUDED.file_hash,
  file_size = EXCLUDED.file_size,
  compression = EXCLUDED.compression,
  url = EXCLUDED.url,
  deriver = EXCLUDED.deriver,
  "references" = EXCLUDED."references",
  sig = EXCLUDED.sig,
  ca = EXCLUDED.ca,
  build_id = COALESCE(narinfo_cache.build_id, EXCLUDED.build_id),
  project_id = COALESCE(narinfo_cache.project_id, EXCLUDED.project_id),
  storage = EXCLUDED.storage,
  updated_at = NOW()
WHERE narinfo_cache.storage = 'local' OR EXCLUDED.storage <> 'local';

--! upsert_project_owner (build_id?)
INSERT INTO
  narinfo_cache_projects (store_path, project_id, build_id, updated_at)
VALUES
  (:store_path, :project_id, :build_id, NOW())
ON CONFLICT (store_path, project_id) DO UPDATE
SET
  build_id = COALESCE(EXCLUDED.build_id, narinfo_cache_projects.build_id),
  updated_at = NOW();

--! get : NarinfoCacheRow
SELECT * FROM narinfo_cache WHERE store_path = :store_path;

--! get_by_hash_part (project_id?) : NarinfoCacheRow
SELECT *
FROM narinfo_cache n
WHERE n.store_path LIKE :hash_part_pattern
  AND (:project_id::uuid IS NULL OR n.project_id = :project_id
    OR EXISTS (SELECT 1 FROM narinfo_cache_projects ncp
      WHERE ncp.store_path = n.store_path AND ncp.project_id = :project_id))
ORDER BY n.updated_at DESC
LIMIT 1;

--! get_by_url (project_id?) : NarinfoCacheRow
SELECT *
FROM narinfo_cache n
WHERE n.url = :url
  AND (:project_id::uuid IS NULL OR n.project_id = :project_id
    OR EXISTS (SELECT 1 FROM narinfo_cache_projects ncp
      WHERE ncp.store_path = n.store_path AND ncp.project_id = :project_id))
ORDER BY n.updated_at DESC
LIMIT 1;

--! count
SELECT COUNT(*) FROM narinfo_cache;

-- Include signed local outputs that were never uploaded, without double-counting.
--! storage_summary (project_id?) : (nar_count, uncompressed_bytes, compressed_bytes)
WITH uploaded AS (
  SELECT store_path, nar_size, file_size
  FROM narinfo_cache n
  WHERE (:project_id::uuid IS NULL OR n.project_id = :project_id
    OR EXISTS (SELECT 1 FROM narinfo_cache_projects ncp
      WHERE ncp.store_path = n.store_path AND ncp.project_id = :project_id))
),
local AS (
  SELECT DISTINCT ON (path)
    path AS store_path, COALESCE(file_size, 0) AS nar_size,
    NULL::bigint AS file_size
  FROM (
    SELECT bp.path, bp.file_size, bp.created_at
    FROM build_products bp
    JOIN builds b ON b.id = bp.build_id
    JOIN evaluations e ON e.id = b.evaluation_id
    JOIN jobsets j ON j.id = e.jobset_id
    WHERE b.status = 'succeeded' AND b.signed = true
      AND (:project_id::uuid IS NULL OR j.project_id = :project_id)
    UNION ALL
    SELECT b.build_output_path AS path, NULL::bigint AS file_size,
      COALESCE(b.completed_at, b.created_at) AS created_at
    FROM builds b
    JOIN evaluations e ON e.id = b.evaluation_id
    JOIN jobsets j ON j.id = e.jobset_id
    WHERE b.status = 'succeeded' AND b.signed = true
      AND b.build_output_path IS NOT NULL
      AND (:project_id::uuid IS NULL OR j.project_id = :project_id)
  ) candidates
  WHERE NOT EXISTS (
    SELECT 1 FROM narinfo_cache n
    WHERE n.store_path = candidates.path
      AND (:project_id::uuid IS NULL OR n.project_id = :project_id
        OR EXISTS (SELECT 1 FROM narinfo_cache_projects ncp
          WHERE ncp.store_path = n.store_path AND ncp.project_id = :project_id))
  )
  ORDER BY path, created_at DESC
),
inventory AS (SELECT * FROM uploaded UNION ALL SELECT * FROM local)
SELECT
  COUNT(*) AS nar_count,
  COALESCE(SUM(nar_size), 0)::bigint AS uncompressed_bytes,
  COALESCE(SUM(COALESCE(file_size, nar_size)), 0)::bigint AS compressed_bytes
FROM inventory;

--! storage_extremes (project_id?) : (last_uploaded?, oldest_fetched?)
WITH uploaded AS (
  SELECT store_path, created_at, last_fetched_at
  FROM narinfo_cache n
  WHERE (:project_id::uuid IS NULL OR n.project_id = :project_id
    OR EXISTS (SELECT 1 FROM narinfo_cache_projects ncp
      WHERE ncp.store_path = n.store_path AND ncp.project_id = :project_id))
),
local AS (
  SELECT DISTINCT ON (path)
    path AS store_path, created_at, NULL::timestamptz AS last_fetched_at
  FROM (
    SELECT bp.path, bp.created_at
    FROM build_products bp
    JOIN builds b ON b.id = bp.build_id
    JOIN evaluations e ON e.id = b.evaluation_id
    JOIN jobsets j ON j.id = e.jobset_id
    WHERE b.status = 'succeeded' AND b.signed = true
      AND (:project_id::uuid IS NULL OR j.project_id = :project_id)
    UNION ALL
    SELECT b.build_output_path AS path,
      COALESCE(b.completed_at, b.created_at) AS created_at
    FROM builds b
    JOIN evaluations e ON e.id = b.evaluation_id
    JOIN jobsets j ON j.id = e.jobset_id
    WHERE b.status = 'succeeded' AND b.signed = true
      AND b.build_output_path IS NOT NULL
      AND (:project_id::uuid IS NULL OR j.project_id = :project_id)
  ) candidates
  WHERE NOT EXISTS (
    SELECT 1 FROM narinfo_cache n
    WHERE n.store_path = candidates.path
      AND (:project_id::uuid IS NULL OR n.project_id = :project_id
        OR EXISTS (SELECT 1 FROM narinfo_cache_projects ncp
          WHERE ncp.store_path = n.store_path AND ncp.project_id = :project_id))
  )
  ORDER BY path, created_at DESC
),
inventory AS (SELECT * FROM uploaded UNION ALL SELECT * FROM local)
SELECT
  MAX(created_at) AS last_uploaded,
  MIN(last_fetched_at) AS oldest_fetched
FROM inventory;

--! list_filtered (project_id?, hash_prefix?, package_query?, sort?) : (file_size?, last_fetched_at?)
WITH uploaded AS (
  SELECT store_path, nar_size, file_size, compression, created_at,
    last_fetched_at
  FROM narinfo_cache n
  WHERE (:project_id::uuid IS NULL OR n.project_id = :project_id
    OR EXISTS (SELECT 1 FROM narinfo_cache_projects ncp
      WHERE ncp.store_path = n.store_path AND ncp.project_id = :project_id))
),
local AS (
  SELECT DISTINCT ON (path)
    path AS store_path, COALESCE(file_size, 0) AS nar_size,
    NULL::bigint AS file_size, 'none' AS compression, created_at,
    NULL::timestamptz AS last_fetched_at
  FROM (
    SELECT bp.path, bp.file_size, bp.created_at
    FROM build_products bp
    JOIN builds b ON b.id = bp.build_id
    JOIN evaluations e ON e.id = b.evaluation_id
    JOIN jobsets j ON j.id = e.jobset_id
    WHERE b.status = 'succeeded' AND b.signed = true
      AND (:project_id::uuid IS NULL OR j.project_id = :project_id)
    UNION ALL
    SELECT b.build_output_path AS path, NULL::bigint AS file_size,
      COALESCE(b.completed_at, b.created_at) AS created_at
    FROM builds b
    JOIN evaluations e ON e.id = b.evaluation_id
    JOIN jobsets j ON j.id = e.jobset_id
    WHERE b.status = 'succeeded' AND b.signed = true
      AND b.build_output_path IS NOT NULL
      AND (:project_id::uuid IS NULL OR j.project_id = :project_id)
  ) candidates
  WHERE NOT EXISTS (
    SELECT 1 FROM narinfo_cache n
    WHERE n.store_path = candidates.path
      AND (:project_id::uuid IS NULL OR n.project_id = :project_id
        OR EXISTS (SELECT 1 FROM narinfo_cache_projects ncp
          WHERE ncp.store_path = n.store_path AND ncp.project_id = :project_id))
  )
  ORDER BY path, created_at DESC
),
inventory AS (SELECT * FROM uploaded UNION ALL SELECT * FROM local),
listed AS (
  SELECT
    store_path,
    COALESCE(substring(store_path FROM '^/nix/store/[^-]+-(.*)$'), store_path)
      AS package_name,
    nar_size, file_size, compression, created_at, last_fetched_at
  FROM inventory
  WHERE (:hash_prefix::text IS NULL
      OR store_path LIKE '/nix/store/' || :hash_prefix || '%')
    AND (:package_query::text IS NULL
      OR store_path LIKE '%-%' || :package_query || '%')
)
SELECT * FROM listed
ORDER BY
  CASE WHEN :sort::text = 'hash_asc'          THEN store_path      END ASC,
  CASE WHEN :sort::text = 'hash_desc'         THEN store_path      END DESC,
  CASE WHEN :sort::text = 'package_asc'       THEN package_name    END ASC,
  CASE WHEN :sort::text = 'package_desc'      THEN package_name    END DESC,
  CASE WHEN :sort::text = 'nar_size_asc'      THEN nar_size        END ASC,
  CASE WHEN :sort::text = 'nar_size_desc'     THEN nar_size        END DESC,
  CASE WHEN :sort::text = 'compressed_asc'    THEN file_size       END ASC  NULLS LAST,
  CASE WHEN :sort::text = 'compressed_desc'   THEN file_size       END DESC NULLS LAST,
  CASE WHEN :sort::text = 'created_asc'       THEN created_at      END ASC,
  CASE WHEN :sort::text = 'created_desc'      THEN created_at      END DESC,
  CASE WHEN :sort::text = 'last_fetched_asc'  THEN last_fetched_at END ASC  NULLS LAST,
  CASE WHEN :sort::text = 'last_fetched_desc' THEN last_fetched_at END DESC NULLS LAST,
  created_at DESC,
  store_path
LIMIT :limit
OFFSET :offset;

--! count_filtered (project_id?, hash_prefix?, package_query?)
WITH uploaded AS (
  SELECT store_path
  FROM narinfo_cache n
  WHERE (:project_id::uuid IS NULL OR n.project_id = :project_id
    OR EXISTS (SELECT 1 FROM narinfo_cache_projects ncp
      WHERE ncp.store_path = n.store_path AND ncp.project_id = :project_id))
),
local AS (
  SELECT DISTINCT ON (path) path AS store_path
  FROM (
    SELECT bp.path, bp.created_at
    FROM build_products bp
    JOIN builds b ON b.id = bp.build_id
    JOIN evaluations e ON e.id = b.evaluation_id
    JOIN jobsets j ON j.id = e.jobset_id
    WHERE b.status = 'succeeded' AND b.signed = true
      AND (:project_id::uuid IS NULL OR j.project_id = :project_id)
    UNION ALL
    SELECT b.build_output_path AS path,
      COALESCE(b.completed_at, b.created_at) AS created_at
    FROM builds b
    JOIN evaluations e ON e.id = b.evaluation_id
    JOIN jobsets j ON j.id = e.jobset_id
    WHERE b.status = 'succeeded' AND b.signed = true
      AND b.build_output_path IS NOT NULL
      AND (:project_id::uuid IS NULL OR j.project_id = :project_id)
  ) candidates
  WHERE NOT EXISTS (
    SELECT 1 FROM narinfo_cache n
    WHERE n.store_path = candidates.path
      AND (:project_id::uuid IS NULL OR n.project_id = :project_id
        OR EXISTS (SELECT 1 FROM narinfo_cache_projects ncp
          WHERE ncp.store_path = n.store_path AND ncp.project_id = :project_id))
  )
  ORDER BY path, created_at DESC
),
inventory AS (SELECT * FROM uploaded UNION ALL SELECT * FROM local)
SELECT COUNT(*)
FROM inventory
WHERE (:hash_prefix::text IS NULL
    OR store_path LIKE '/nix/store/' || :hash_prefix || '%')
  AND (:package_query::text IS NULL
    OR store_path LIKE '%-%' || :package_query || '%');

--! touch_last_fetched
UPDATE narinfo_cache SET last_fetched_at = NOW() WHERE store_path = :store_path;

-- Select remotely uploaded NAR objects eligible for automatic cleanup. Age
-- candidates are removed from the size calculation first, then least-recently
-- used entries are selected until the configured target would be reached.
-- Outputs of pinned builds and dependency outputs of builds still queued or
-- running are never candidates.
--! list_gc_candidates (cutoff?, max_size_bytes?, target_size_bytes?) : CacheGcCandidateRow
WITH uploaded AS (
  SELECT
    store_path,
    url,
    GREATEST(COALESCE(file_size, nar_size), 0)::bigint AS bytes,
    COALESCE(last_fetched_at, created_at) AS last_used_at
  FROM narinfo_cache n
  WHERE n.storage = :storage
    AND NOT EXISTS (
      SELECT 1
      FROM build_products bp
      JOIN builds b ON b.id = bp.build_id
      WHERE b.keep AND bp.path = n.store_path
    )
    AND NOT EXISTS (
      SELECT 1
      FROM build_dependencies d
      JOIN builds w ON w.id = d.build_id
      JOIN build_outputs o ON o.build = d.dependency_build_id
      WHERE w.status IN ('pending', 'running') AND o.path = n.store_path
    )
),
aged AS (
  SELECT *
  FROM uploaded
  WHERE :cutoff::timestamptz IS NOT NULL
    AND last_used_at < :cutoff
),
remaining AS (
  SELECT uploaded.*
  FROM uploaded
  WHERE NOT EXISTS (
    SELECT 1 FROM aged WHERE aged.store_path = uploaded.store_path
  )
),
remaining_total AS (
  SELECT COALESCE(SUM(bytes), 0)::bigint AS bytes FROM remaining
),
ranked AS (
  SELECT
    remaining.*,
    remaining_total.bytes AS total_bytes,
    (SUM(remaining.bytes) OVER (
      ORDER BY remaining.last_used_at, remaining.store_path
    ))::bigint AS reclaimed_bytes
  FROM remaining
  CROSS JOIN remaining_total
),
quota AS (
  SELECT store_path, url, bytes, last_used_at
  FROM ranked
  WHERE :max_size_bytes::bigint IS NOT NULL
    AND total_bytes > :max_size_bytes
    AND reclaimed_bytes - bytes
      < total_bytes - COALESCE(:target_size_bytes, :max_size_bytes)
),
selected AS (
  SELECT store_path, url, bytes, last_used_at FROM aged
  UNION ALL
  SELECT store_path, url, bytes, last_used_at FROM quota
)
SELECT store_path, url, bytes
FROM selected
ORDER BY last_used_at, store_path;

--! delete_gc_candidates
DELETE FROM narinfo_cache
WHERE storage = :storage
  AND store_path = ANY(:store_paths);

--! list_existing
SELECT store_path FROM narinfo_cache WHERE store_path = ANY(:store_paths);

--! delete_stale_project_owners (cutoff?)
DELETE FROM narinfo_cache_projects ncp
USING narinfo_cache n
WHERE ncp.project_id = :project_id
  AND n.store_path = ncp.store_path
  AND (:cutoff::timestamptz IS NULL
    OR COALESCE(n.last_fetched_at, n.created_at) < :cutoff);

--! delete_stale_for_project (cutoff?) : DeletedNarRow
DELETE FROM narinfo_cache n
WHERE n.project_id = :project_id
  AND (:cutoff::timestamptz IS NULL
    OR COALESCE(n.last_fetched_at, n.created_at) < :cutoff)
  AND NOT EXISTS (
    SELECT 1 FROM narinfo_cache_projects ncp
    WHERE ncp.store_path = n.store_path
  )
RETURNING store_path, url, COALESCE(file_size, nar_size)::bigint AS bytes;

--! delete_stale_global (cutoff?) : DeletedNarRow
DELETE FROM narinfo_cache
WHERE :cutoff::timestamptz IS NULL
  OR COALESCE(last_fetched_at, created_at) < :cutoff
RETURNING store_path, url, COALESCE(file_size, nar_size)::bigint AS bytes;

--! list_migration_candidates (limit)
SELECT path AS store_path FROM (
  SELECT bp.path FROM build_products bp
  JOIN builds b ON b.id = bp.build_id
  WHERE b.status = 'succeeded' AND b.signed = true
  UNION
  SELECT b.build_output_path FROM builds b
  WHERE b.status = 'succeeded' AND b.signed = true
    AND b.build_output_path IS NOT NULL
) candidates
WHERE NOT EXISTS (
  SELECT 1 FROM narinfo_cache n WHERE n.store_path = candidates.path
)
UNION
SELECT store_path FROM narinfo_cache WHERE storage = 'local'
ORDER BY 1
LIMIT :limit;

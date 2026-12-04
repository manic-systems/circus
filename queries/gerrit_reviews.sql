--: GerritVerdictRow()
--! list_due : GerritVerdictRow
WITH
  latest AS (
    SELECT DISTINCT
      ON (e.jobset_id, e.pr_head_branch) e.id,
      j.project_id,
      e.pr_head_branch,
      e.commit_hash,
      e.status
    FROM
      evaluations e
      JOIN jobsets j ON j.id = e.jobset_id
      JOIN notification_configs nc ON nc.project_id = j.project_id
      AND nc.notification_type = 'gerrit_review'
      AND nc.enabled
    WHERE
      e.pr_head_branch LIKE 'refs/changes/%'
      AND e.evaluation_time > NOW() - INTERVAL '7 days'
    ORDER BY
      e.jobset_id,
      e.pr_head_branch,
      e.evaluation_time DESC
  ),
  graded AS (
    SELECT
      l.*,
      l.status IN ('pending', 'running')
      OR EXISTS (
        SELECT
          1
        FROM
          builds b
        WHERE
          b.evaluation_id = l.id
          AND b.status IN ('pending', 'running')
      ) AS unfinished,
      l.status IN ('failed', 'timed_out')
      OR EXISTS (
        SELECT
          1
        FROM
          builds b
        WHERE
          b.evaluation_id = l.id
          AND b.status NOT IN ('succeeded', 'unsupported_system')
          AND b.job_name NOT LIKE 'drv:%'
      ) AS failed,
      EXISTS (
        SELECT
          1
        FROM
          builds b
        WHERE
          b.evaluation_id = l.id
          AND b.status <> 'unsupported_system'
          AND b.job_name NOT LIKE 'drv:%'
      ) AS ran
    FROM
      latest l
  ),
  verdicts AS (
    SELECT
      project_id,
      pr_head_branch AS change_ref,
      commit_hash,
      ARRAY_AGG(
        id
        ORDER BY
          id
      ) AS evaluation_ids,
      CASE
        WHEN BOOL_OR(failed) THEN -1
        ELSE 1
      END::SMALLINT AS verified
    FROM
      graded
    GROUP BY
      project_id,
      pr_head_branch,
      commit_hash
    HAVING
      NOT BOOL_OR(unfinished)
      AND NOT BOOL_OR(status = 'cancelled')
      AND (
        BOOL_OR(failed)
        OR BOOL_OR(ran)
      )
  )
SELECT
  v.project_id,
  v.change_ref,
  v.commit_hash,
  v.evaluation_ids,
  v.verified
FROM
  verdicts v
WHERE
  NOT EXISTS (
    SELECT
      1
    FROM
      gerrit_reviews r
    WHERE
      r.project_id = v.project_id
      AND r.change_ref = v.change_ref
      AND r.verified = v.verified
  );

--! claim
INSERT INTO
  gerrit_reviews (project_id, change_ref, verified)
VALUES
  (:project_id,:change_ref,:verified)
ON CONFLICT DO NOTHING
RETURNING
  project_id;

--! mark_posted
UPDATE gerrit_reviews
SET
  posted_at = NOW()
WHERE
  project_id =:project_id
  AND change_ref =:change_ref
  AND verified =:verified;

--! mark_failed
UPDATE gerrit_reviews
SET
  error =:error
WHERE
  project_id =:project_id
  AND change_ref =:change_ref
  AND verified =:verified;

--! release
DELETE FROM gerrit_reviews
WHERE
  project_id =:project_id
  AND change_ref =:change_ref
  AND verified =:verified
  AND posted_at IS NULL;

--! posted_verdict
SELECT
  verified
FROM
  gerrit_reviews
WHERE
  project_id =:project_id
  AND change_ref =:change_ref
  AND posted_at IS NOT NULL
ORDER BY
  posted_at DESC
LIMIT
  1;

--! forget
DELETE FROM gerrit_reviews
WHERE
  project_id =:project_id
  AND change_ref =:change_ref;

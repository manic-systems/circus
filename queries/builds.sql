--: BuildRow(started_at?, completed_at?, log_path?, build_output_path?, error_message?, system?, notification_pending_since?, outputs?, constituents?, builder_id?, agent_machine_id?, fod_hash?, meta_description?, meta_license?, meta_homepage?, meta_maintainers?, started_notified_at?, effective_features?, closure_size?, created_notified_at?)

--! create (system?, outputs?, constituents?, fod_hash?, meta_description?, meta_license?, meta_homepage?, meta_maintainers?) : BuildRow
INSERT INTO builds (
  evaluation_id, job_name, drv_path, status, system, outputs, is_aggregate,
  constituents, is_fod, fod_hash, meta_description, meta_license,
  meta_homepage, meta_maintainers, required_features, kind
)
VALUES (
  :evaluation_id, :job_name, :drv_path, 'pending', :system, :outputs,
  :is_aggregate, :constituents, :is_fod, :fod_hash, :meta_description,
  :meta_license, :meta_homepage, :meta_maintainers, :required_features, :kind
)
RETURNING *;

--! adopt_dependency (meta_description?, meta_license?, meta_homepage?, meta_maintainers?) : BuildRow
UPDATE builds
SET job_name = :job_name, meta_description = :meta_description,
    meta_license = :meta_license, meta_homepage = :meta_homepage,
    meta_maintainers = :meta_maintainers, created_notified_at = NULL
WHERE id = :id
RETURNING *;

--! claim_unnotified_created : BuildRow
WITH claimed AS (
  SELECT id
  FROM builds
  WHERE created_notified_at IS NULL
    AND NOT is_aggregate
    AND NOT starts_with(job_name, :dependency_prefix)
  ORDER BY created_at ASC, id ASC
  LIMIT :limit
  FOR UPDATE SKIP LOCKED
)
UPDATE builds
SET created_notified_at = NOW()
FROM claimed
WHERE builds.id = claimed.id
RETURNING builds.*;

--! get_completed_by_drv_path : BuildRow
SELECT * FROM builds
WHERE drv_path = :drv_path
  AND status = 'succeeded'
  AND kind = 'build'
LIMIT 1;

--! get : BuildRow
SELECT * FROM builds WHERE id = :id;

--! project_id_for_build
SELECT j.project_id
FROM builds b
JOIN evaluations e ON e.id = b.evaluation_id
JOIN jobsets j ON j.id = e.jobset_id
WHERE b.id = :id;

--! jobset_build_timeout_for_build : (build_timeout?)
SELECT j.build_timeout
FROM builds b
JOIN evaluations e ON e.id = b.evaluation_id
JOIN jobsets j ON j.id = e.jobset_id
WHERE b.id = :id;

--! list_for_evaluation : BuildRow
SELECT * FROM builds
WHERE evaluation_id = :evaluation_id
ORDER BY created_at DESC;

--! has_active_for_evaluation
SELECT EXISTS (
  SELECT 1 FROM builds
  WHERE evaluation_id = :evaluation_id AND status IN ('pending', 'running')
);

--! list_for_jobset_evaluations : BuildRow
SELECT b.*
FROM builds b
JOIN evaluations e ON b.evaluation_id = e.id
WHERE e.jobset_id = :jobset_id AND b.evaluation_id = ANY(:evaluation_ids)
ORDER BY b.job_name ASC, e.evaluation_time DESC;

--! list_pending (unsupported_before?) : BuildRow
WITH venues AS MATERIALIZED (
  SELECT *
  FROM jsonb_to_recordset(:venues::jsonb) AS v(
    systems text[],
    supported_features text[],
    mandatory_features text[],
    runs_systemless bool
  )
),
eligible_pending AS (
  SELECT b.*
  FROM builds b
  WHERE b.status = 'pending'
    AND (
      b.is_aggregate
      OR b.created_at < :unsupported_before::timestamptz
      OR EXISTS (
        SELECT 1
        FROM venues v
        WHERE (
            b.system = 'builtin'
            OR b.system = ANY(v.systems)
            OR (b.system IS NULL AND v.runs_systemless)
          )
          AND COALESCE(b.effective_features, b.required_features) <@ v.supported_features
          AND v.mandatory_features <@ COALESCE(b.effective_features, b.required_features)
      )
    )
    AND NOT EXISTS (
      SELECT 1
      FROM build_dependencies bd
      JOIN builds dep ON dep.id = bd.dependency_build_id
      WHERE bd.build_id = b.id AND dep.status != 'succeeded'
    )
    AND NOT EXISTS (
      SELECT 1 FROM builds active
      WHERE active.drv_path = b.drv_path AND active.status = 'running'
    )
),
running_counts AS (
  SELECT e.jobset_id, COUNT(*) AS running
  FROM builds b
  JOIN evaluations e ON b.evaluation_id = e.id
  WHERE b.status = 'running'
  GROUP BY e.jobset_id
),
active_shares AS (
  SELECT
    j.id AS jobset_id,
    j.scheduling_shares,
    COALESCE(rc.running, 0) AS running,
    SUM(j.scheduling_shares) OVER () AS total_shares
  FROM jobsets j
  JOIN evaluations e2 ON e2.jobset_id = j.id
  JOIN eligible_pending b2 ON b2.evaluation_id = e2.id
  LEFT JOIN running_counts rc ON rc.jobset_id = j.id
  WHERE j.scheduling_shares > 0
  GROUP BY j.id, j.scheduling_shares, rc.running
)
SELECT b.*
FROM eligible_pending b
JOIN evaluations e ON b.evaluation_id = e.id
JOIN active_shares ash ON ash.jobset_id = e.jobset_id
ORDER BY
  b.priority DESC,
  cardinality(COALESCE(b.effective_features, b.required_features)) DESC,
  (ash.scheduling_shares::float / GREATEST(ash.total_shares, 1)
    - ash.running::float / GREATEST(:schedulable_capacity, 1)) DESC,
  b.created_at ASC,
  b.id ASC
LIMIT :limit;

--! start : BuildRow
WITH candidate AS (
  SELECT b.id
  FROM builds b
  JOIN evaluations e ON e.id = b.evaluation_id
  JOIN jobsets j ON j.id = e.jobset_id
  WHERE b.id = :id AND b.status = 'pending'
    AND pg_try_advisory_xact_lock(hashtextextended(b.drv_path, 0))
    AND NOT EXISTS (
      SELECT 1 FROM builds active
      WHERE active.drv_path = b.drv_path AND active.status = 'running'
    )
    AND CASE
      WHEN b.kind = 'effect' THEN
        pg_try_advisory_xact_lock(
          hashtextextended('circus-effect-project:' || j.project_id::text, 0)
        )
        AND NOT EXISTS (
          SELECT 1
          FROM builds active
          JOIN evaluations active_e ON active_e.id = active.evaluation_id
          JOIN jobsets active_j ON active_j.id = active_e.jobset_id
            WHERE active_j.project_id = j.project_id
              AND active.kind = 'effect'
              AND (
                active.status = 'running'
                OR (
                  active.status = 'cancelled'
                  AND active.effect_execution_active
                )
              )
              AND active.evaluation_id != b.evaluation_id
        )
      ELSE true
    END
  FOR UPDATE SKIP LOCKED
)
UPDATE builds
SET status = 'running',
    started_at = NOW(),
    agent_machine_id = COALESCE(
      NULLIF(:agent_machine_id::uuid, '00000000-0000-0000-0000-000000000000'),
      builds.agent_machine_id
    ),
    effect_execution_active = (
      builds.kind = 'effect'
      AND NULLIF(
        :agent_machine_id::uuid,
        '00000000-0000-0000-0000-000000000000'
      ) IS NOT NULL
    )
FROM candidate
WHERE builds.id = candidate.id
RETURNING builds.*;

--! mark_started_notified
UPDATE builds
SET started_notified_at = NOW(),
    created_notified_at = COALESCE(created_notified_at, NOW())
WHERE id = :id AND started_notified_at IS NULL
RETURNING id;

--! requeue : BuildRow
WITH bumped AS (
  UPDATE builds
  SET status = 'pending',
      started_at = NULL,
      completed_at = NULL,
      effective_features = NULL,
      agent_machine_id = NULL,
      effect_execution_active = FALSE
  WHERE id = :id AND status = 'running'
  RETURNING *
)
SELECT * FROM bumped;

--! record_agent_loss
UPDATE builds SET agent_losses = agent_losses + 1
WHERE id = :id AND status = 'running'
RETURNING agent_losses;

--! quarantine_effect
UPDATE builds
SET status = 'running',
    completed_at = NULL,
    error_message = :error_message,
    effect_execution_active = TRUE
WHERE id = :id
  AND kind = 'effect'
  AND status IN ('running', 'cancelled')
  AND effect_execution_active
  AND agent_machine_id = :machine_id
  AND retry_count = :attempt
RETURNING id;

--! retry
UPDATE builds
SET status = 'pending',
    started_at = NULL,
    retry_count = retry_count + 1,
    completed_at = NULL,
    effective_features = NULL
WHERE id = :id AND status = 'running'
  AND kind = 'build';

--! complete (log_path?, build_output_path?, error_message?) : BuildRow
UPDATE builds
SET status = :status, completed_at = NOW(), log_path = :log_path,
    build_output_path = :build_output_path, error_message = :error_message,
    created_notified_at = COALESCE(created_notified_at, NOW())
WHERE id = :id AND status IN ('pending', 'running')
  AND kind = 'build'
RETURNING *;

--! complete_pending (log_path?, build_output_path?, error_message?) : BuildRow
UPDATE builds
SET status = :status,
    completed_at = NOW(),
    log_path = :log_path,
    build_output_path = :build_output_path,
    error_message = :error_message,
    created_notified_at = COALESCE(created_notified_at, NOW())
WHERE id = :id AND status = 'pending'
RETURNING *;

--! complete_dependency_failed (error_message?) : BuildRow
UPDATE builds
SET status = 'dependency_failed', completed_at = NOW(),
    error_message = :error_message,
    created_notified_at = COALESCE(created_notified_at, NOW())
WHERE id = :id
  AND status = 'pending'
  AND EXISTS (
    SELECT 1
    FROM build_dependencies bd
    JOIN builds dep ON dep.id = bd.dependency_build_id
    WHERE bd.build_id = builds.id
      AND dep.status NOT IN ('pending', 'running', 'succeeded')
  )
RETURNING *;

--! list_pending_in_scheduler_order (system?, job_name?) : BuildRow
SELECT *
FROM builds
WHERE status = 'pending'
  AND kind = 'build'
  AND (:system::text IS NULL OR system = :system)
  AND (:job_name::text IS NULL OR job_name ILIKE '%' || :job_name || '%')
ORDER BY
  priority DESC,
  cardinality(COALESCE(effective_features, required_features)) DESC,
  created_at ASC,
  id ASC
LIMIT :limit OFFSET :offset;

--! list_pending_for_systems : BuildRow
SELECT * FROM builds
WHERE status = 'pending' AND kind = 'build' AND system = ANY(:systems)
ORDER BY priority DESC, created_at ASC
LIMIT 512;

--! pending_feature_demand
SELECT feature, COUNT(*) AS builds
FROM builds, unnest(COALESCE(effective_features, required_features)) AS feature
WHERE status = 'pending' AND system = :system
GROUP BY feature;

--! bump_priority : BuildRow
UPDATE builds
SET priority = priority + :delta
WHERE id = :id AND status = 'pending'
RETURNING *;

--! list_recent : BuildRow
SELECT * FROM builds ORDER BY created_at DESC LIMIT :limit;

--! list_for_project : BuildRow
SELECT b.*
FROM builds b
JOIN evaluations e ON b.evaluation_id = e.id
JOIN jobsets j ON e.jobset_id = j.id
WHERE j.project_id = :project_id
ORDER BY b.created_at DESC
LIMIT :limit OFFSET :offset;

--! list_recent_jobs_for_project : BuildRow
SELECT b.*
FROM builds b
JOIN evaluations e ON b.evaluation_id = e.id
JOIN jobsets j ON e.jobset_id = j.id
WHERE j.project_id = :project_id
  AND NOT starts_with(b.job_name, :dependency_prefix)
  AND (:include_hidden::boolean OR e.hidden = false)
ORDER BY b.created_at DESC
LIMIT :limit;

--! project_build_summary : (failing, queued, systems)
SELECT
  COUNT(*) FILTER (WHERE b.status = ANY(:failed_statuses))::bigint AS failing,
  COUNT(*) FILTER (WHERE b.status = 'pending')::bigint AS queued,
  COALESCE(
    ARRAY_AGG(DISTINCT b.system ORDER BY b.system)
      FILTER (WHERE b.system IS NOT NULL),
    '{}'
  )::text[] AS systems
FROM builds b
JOIN evaluations e ON b.evaluation_id = e.id
JOIN jobsets j ON e.jobset_id = j.id
WHERE j.project_id = :project_id
  AND b.kind = 'build';

--! get_stats : (total_builds?, completed_builds?, failed_builds?, running_builds?, pending_builds?, avg_duration_seconds?)
SELECT * FROM build_stats;

--! reset_orphaned
UPDATE builds
SET status = 'pending', started_at = NULL, effective_features = NULL
WHERE status = 'running'
  AND kind != 'effect'
  AND started_at < NOW() - make_interval(secs => :older_than_secs::bigint)
  AND NOT (id = ANY(:excluded_ids))
  AND (agent_machine_id IS NULL OR :reset_agent_builds::bool);

--! list_running_on_agent
SELECT id FROM builds
WHERE id = ANY(:ids) AND status = 'running' AND agent_machine_id IS NOT NULL;

--! list_pending_with_failed_deps : BuildRow
SELECT DISTINCT b.*
FROM builds b
JOIN build_dependencies bd ON bd.build_id = b.id
JOIN builds dep ON dep.id = bd.dependency_build_id
WHERE b.status = 'pending'
  AND dep.status NOT IN ('pending', 'running', 'succeeded');

--! list_filtered (evaluation_id?, status?, system?, job_name?, kind?) : BuildRow
SELECT * FROM builds
WHERE (:evaluation_id::uuid IS NULL OR evaluation_id = :evaluation_id)
  AND (:status::text IS NULL OR status = :status)
  AND (:system::text IS NULL OR system = :system)
  AND (:job_name::text IS NULL OR job_name ILIKE '%' || :job_name || '%')
  AND (:kind::text IS NULL OR kind = :kind)
ORDER BY created_at DESC
LIMIT :limit OFFSET :offset;

--! count_filtered (evaluation_id?, status?, system?, job_name?, kind?)
SELECT COUNT(*) FROM builds
WHERE (:evaluation_id::uuid IS NULL OR evaluation_id = :evaluation_id)
  AND (:status::text IS NULL OR status = :status)
  AND (:system::text IS NULL OR system = :system)
  AND (:job_name::text IS NULL OR job_name ILIKE '%' || :job_name || '%')
  AND (:kind::text IS NULL OR kind = :kind);

--! get_cancelled_among
SELECT requested.id
FROM unnest(:build_ids::uuid[]) AS requested (id)
WHERE NOT EXISTS (
  SELECT 1 FROM builds b
  WHERE b.id = requested.id AND b.status <> 'cancelled'
);

--! cancel : BuildRow
UPDATE builds
SET status = 'cancelled', completed_at = NOW(),
    created_notified_at = COALESCE(created_notified_at, NOW())
WHERE id = :id AND status IN ('pending', 'running')
RETURNING *;

--! cancel_cascade_dependents
SELECT build_id FROM build_dependencies WHERE dependency_build_id = :dependency_build_id;

--! restart : BuildRow
UPDATE builds
SET status = 'pending', started_at = NULL, completed_at = NULL,
    log_path = NULL, build_output_path = NULL, error_message = NULL,
    started_notified_at = NULL, effective_features = NULL,
    retry_count = CASE WHEN kind = 'effect' THEN retry_count + 1 ELSE 0 END,
    agent_losses = 0, agent_machine_id = NULL,
    effect_execution_active = FALSE, attempt = attempt + 1
WHERE id = :id
  AND status NOT IN ('pending', 'running')
  AND NOT (kind = 'effect' AND effect_execution_active)
RETURNING *;

--! reset_dependency_failed_dependents : BuildRow
WITH RECURSIVE dependents AS (
  SELECT bd.build_id FROM build_dependencies bd
  WHERE bd.dependency_build_id = :id
  UNION
  SELECT bd.build_id FROM build_dependencies bd
  JOIN dependents d ON bd.dependency_build_id = d.build_id
)
UPDATE builds
SET status = 'pending', started_at = NULL, completed_at = NULL,
    log_path = NULL, build_output_path = NULL, error_message = NULL,
    started_notified_at = NULL, effective_features = NULL,
    attempt = attempt + 1
WHERE id IN (SELECT build_id FROM dependents)
  AND status = 'dependency_failed'
RETURNING *;

--! set_closure_size
UPDATE builds SET closure_size = :closure_size WHERE id = :id;

--! set_effective_features
UPDATE builds SET effective_features = :features WHERE id = :id;

--! mark_signed
UPDATE builds SET signed = true WHERE id = :id;

--! get_completed_by_drv_paths : BuildRow
SELECT DISTINCT ON (drv_path) *
FROM builds
WHERE drv_path = ANY(:drv_paths)
  AND status = 'succeeded'
  AND kind = 'build'
ORDER BY drv_path, completed_at DESC;

--! list_pinned_ids
SELECT id FROM builds WHERE keep = true;

--! successful_build_roots : (root_target?)
-- Count only complete, locally rooted output sets: a cached success with missing
-- outputs must not displace the last usable build. PRs, tags and implicit
-- dependency jobs do not keep permanent history of their own.
WITH project_limits AS (
  SELECT id, COALESCE((:project_limits::jsonb ->> name)::bigint, :default_limit::bigint) AS build_limit
  FROM projects
),
candidates AS (
  SELECT b.id, e.jobset_id, b.job_name, b.system,
    CASE WHEN j.branch_pattern IS NOT NULL OR j.tag_pattern IS NOT NULL
      THEN COALESCE(e.source_scope, 'branch:' || COALESCE(j.branch, 'HEAD'))
    END AS branch_scope,
    e.evaluation_time, b.completed_at, pl.build_limit,
    COALESCE(
      (SELECT array_agg(bp.path) FROM build_products bp WHERE bp.build_id = b.id),
      (SELECT array_agg(o.path) FROM build_outputs o WHERE o.build = b.id AND o.path IS NOT NULL),
      (SELECT array_agg(v #>> '{}') FROM jsonb_each(
        CASE WHEN jsonb_typeof(b.outputs) = 'object' THEN b.outputs ELSE '{}'::jsonb END
      ) AS output(k, v) WHERE jsonb_typeof(v) = 'string'),
      ARRAY[b.build_output_path]
    ) AS output_paths
  FROM builds b
  JOIN evaluations e ON e.id = b.evaluation_id
  JOIN jobsets j ON j.id = e.jobset_id
  JOIN project_limits pl ON pl.id = j.project_id
  WHERE pl.build_limit > 0
    AND b.status = 'succeeded'
    AND NOT b.is_aggregate
    AND NOT starts_with(b.job_name, :dependency_prefix::text)
    AND e.pr_number IS NULL
    AND (e.source_scope IS NULL OR e.source_scope LIKE 'branch:%')
),
ranked AS (
  SELECT id, output_paths,
    row_number() OVER (
      PARTITION BY jobset_id, job_name, system, branch_scope
      ORDER BY evaluation_time DESC, completed_at DESC NULLS LAST, id DESC
    ) <= build_limit AS keep
  FROM candidates
  WHERE output_paths <@ :rooted_paths::text[]
)
SELECT unnest(output_paths) AS path, NULL::text AS root_target
FROM ranked WHERE keep
UNION
SELECT bp.gc_root_path AS path, bp.path AS root_target
FROM ranked r
JOIN build_products bp ON bp.build_id = r.id
WHERE NOT r.keep AND bp.gc_root_path IS NOT NULL;

--! list_rooted_drv_paths
SELECT DISTINCT drv_path FROM builds
WHERE status IN ('pending', 'running')
  OR (status != 'succeeded'
    AND completed_at > NOW() - make_interval(secs => :max_age_secs::bigint));

--! set_keep : BuildRow
UPDATE builds SET keep = :keep WHERE id = :id RETURNING *;

--! set_builder
UPDATE builds SET builder_id = :builder_id WHERE id = :id;

--! set_agent
UPDATE builds
SET agent_machine_id = :machine_id,
    effect_execution_active = (
      kind = 'effect'
      AND :machine_id::uuid != '00000000-0000-0000-0000-000000000000'
    )
WHERE id = :id AND status = 'running';

--! acknowledge_effect_stopped
UPDATE builds
SET agent_machine_id = NULL,
    effect_execution_active = FALSE
WHERE id = :id
  AND kind = 'effect'
  AND status = 'cancelled'
  AND effect_execution_active
  AND agent_machine_id = :machine_id
  AND retry_count = :attempt
RETURNING id;

--! release_unhanded_effect
UPDATE builds
SET agent_machine_id = NULL,
    effect_execution_active = FALSE
WHERE id = :id
  AND kind = 'effect'
  AND status = 'cancelled'
  AND effect_execution_active
  AND agent_machine_id IS NOT NULL
RETURNING id;

--! record_assigned_effect_outcome (error_message?)
UPDATE builds
SET status = :status,
    completed_at = NOW(),
    error_message = :error_message,
    created_notified_at = COALESCE(created_notified_at, NOW())
WHERE id = :id
  AND kind = 'effect'
  AND status IN ('running', 'cancelled')
  AND effect_execution_active
  AND agent_machine_id = :machine_id
  AND retry_count = :attempt
RETURNING id;

--! finalize_assigned_effect_attempt (log_path?, build_output_path?)
UPDATE builds
SET log_path = :log_path,
    build_output_path = :build_output_path,
    effect_execution_active = FALSE
WHERE id = :id
  AND kind = 'effect'
  AND status = :status
  AND effect_execution_active
  AND agent_machine_id = :machine_id
  AND retry_count = :attempt
RETURNING id;

--! release_terminal_effect_attempt
UPDATE builds
SET effect_execution_active = FALSE
WHERE id = :id
  AND kind = 'effect'
  AND status NOT IN ('pending', 'running', 'cancelled')
  AND effect_execution_active
  AND retry_count = :attempt
RETURNING id;

--! force_release_effect : BuildRow
UPDATE builds
SET status = 'cancelled',
    completed_at = NOW(),
    agent_machine_id = NULL,
    effect_execution_active = FALSE,
    created_notified_at = COALESCE(created_notified_at, NOW())
WHERE id = :id
  AND kind = 'effect'
  AND status IN ('running', 'cancelled')
  AND effect_execution_active
  AND agent_machine_id IS NOT NULL
  AND error_message = :outcome_unknown_error
RETURNING *;

--! quarantine_orphaned_effects
UPDATE builds
SET error_message = :outcome_unknown_error
WHERE kind = 'effect'
  AND status IN ('running', 'cancelled')
  AND effect_execution_active
  AND agent_machine_id IS NOT NULL
  AND NOT (id = ANY(:active_build_ids))
  AND error_message IS DISTINCT FROM :outcome_unknown_error;

--! release_orphaned_terminal_effects
UPDATE builds
SET effect_execution_active = FALSE
WHERE kind = 'effect'
  AND status NOT IN ('pending', 'running', 'cancelled')
  AND effect_execution_active;

--! list_constituents : BuildRow
SELECT b.*
FROM builds b
JOIN build_dependencies bd ON b.id = bd.dependency_build_id
WHERE bd.build_id = :build_id
ORDER BY b.created_at;

--! delete
DELETE FROM builds WHERE id = :id;

--! delete_unreached
WITH RECURSIVE reached (id) AS (
  SELECT unnest(:kept::uuid[])
  UNION
  SELECT bd.dependency_build_id
  FROM build_dependencies bd
  JOIN reached r ON bd.build_id = r.id
)
DELETE FROM builds
WHERE evaluation_id = :evaluation_id
  AND id NOT IN (SELECT id FROM reached);

--! broke_in : (build_id, commit_hash, commit_subject?, last_success_build_id, last_success_commit)
-- Only multi-ref jobsets keep separate branch histories. Manual, interval, and
-- restarted evaluations carry no scope and count toward every branch.
WITH current_build AS (
  SELECT
    b.job_name, b.system, e.jobset_id, e.source_scope, e.evaluation_time,
    j.branch_pattern IS NOT NULL OR j.tag_pattern IS NOT NULL AS multi_ref
  FROM builds b
  JOIN evaluations e ON e.id = b.evaluation_id
  JOIN jobsets j ON j.id = e.jobset_id
  WHERE b.id = :id AND e.pr_number IS NULL
),
history AS (
  SELECT b.id, b.status, e.commit_hash, e.commit_subject, e.evaluation_time
  FROM current_build c
  JOIN evaluations e ON e.jobset_id = c.jobset_id
    AND e.pr_number IS NULL
    AND (NOT c.multi_ref
      OR e.source_scope = c.source_scope
      OR e.source_scope IS NULL
      OR c.source_scope IS NULL)
    AND e.evaluation_time <= c.evaluation_time
  JOIN builds b ON b.evaluation_id = e.id
    AND b.job_name = c.job_name
    AND b.system IS NOT DISTINCT FROM c.system
),
last_success AS (
  SELECT * FROM history
  WHERE status = 'succeeded'
  ORDER BY evaluation_time DESC
  LIMIT 1
)
SELECT
  red.id AS build_id,
  red.commit_hash,
  red.commit_subject,
  green.id AS last_success_build_id,
  green.commit_hash AS last_success_commit
FROM last_success green
JOIN LATERAL (
  SELECT * FROM history
  WHERE history.evaluation_time > green.evaluation_time
    AND history.status NOT IN ('pending', 'running', 'succeeded', 'cancelled', 'aborted')
  ORDER BY history.evaluation_time
  LIMIT 1
) red ON TRUE;

--! job_history : (build_id, status, commit_hash, evaluation_time, started_at?, completed_at?, closure_size?)
WITH current_build AS (
  SELECT
    b.job_name, b.system, e.jobset_id, e.source_scope, e.evaluation_time,
    j.branch_pattern IS NOT NULL OR j.tag_pattern IS NOT NULL AS multi_ref
  FROM builds b
  JOIN evaluations e ON e.id = b.evaluation_id
  JOIN jobsets j ON j.id = e.jobset_id
  WHERE b.id = :id AND e.pr_number IS NULL
)
SELECT
  b.id AS build_id, b.status, e.commit_hash, e.evaluation_time,
  b.started_at, b.completed_at, b.closure_size
FROM current_build c
JOIN evaluations e ON e.jobset_id = c.jobset_id
  AND e.pr_number IS NULL
  AND (NOT c.multi_ref
    OR e.source_scope = c.source_scope
    OR e.source_scope IS NULL
    OR c.source_scope IS NULL)
  AND e.evaluation_time < c.evaluation_time
JOIN builds b ON b.evaluation_id = e.id
  AND b.job_name = c.job_name
  AND b.system IS NOT DISTINCT FROM c.system
  AND b.status NOT IN ('pending', 'running')
ORDER BY e.evaluation_time DESC
LIMIT :limit;

--! expected_durations : (build_id, expected_secs)
SELECT
  cur.id AS build_id,
  (percentile_cont(0.5) WITHIN GROUP (ORDER BY past.secs))::bigint AS expected_secs
FROM builds cur
JOIN evaluations ce ON ce.id = cur.evaluation_id
CROSS JOIN LATERAL (
  SELECT EXTRACT(EPOCH FROM b.completed_at - b.started_at) AS secs
  FROM (
    SELECT id, evaluation_time
    FROM evaluations
    WHERE jobset_id = ce.jobset_id
    ORDER BY evaluation_time DESC
    LIMIT 200
  ) e
  JOIN builds b ON b.evaluation_id = e.id AND b.job_name = cur.job_name
  WHERE b.status = 'succeeded'
    AND b.started_at IS NOT NULL
    AND b.completed_at IS NOT NULL
    AND b.system IS NOT DISTINCT FROM cur.system
    AND b.id <> cur.id
    AND NOT EXISTS (
      SELECT 1
      FROM builds earlier
      WHERE earlier.drv_path = b.drv_path
        AND earlier.status = 'succeeded'
        AND earlier.completed_at < b.started_at
    )
  ORDER BY e.evaluation_time DESC
  LIMIT 10
) past
WHERE cur.id = ANY(:ids)
GROUP BY cur.id
HAVING percentile_cont(0.5) WITHIN GROUP (ORDER BY past.secs) >= 1;

--! project_has_running_effect
SELECT EXISTS (
  SELECT 1 FROM builds b
  JOIN evaluations e ON e.id = b.evaluation_id
  JOIN jobsets j ON j.id = e.jobset_id
  WHERE j.project_id = :project_id
    AND b.kind = 'effect'
    AND (
      b.status = 'running'
      OR (b.status = 'cancelled' AND b.effect_execution_active)
    )
    AND b.evaluation_id != :evaluation_id
) AS running;

--! project_has_active_effect_among
SELECT EXISTS (
  SELECT 1 FROM builds b
  JOIN evaluations e ON e.id = b.evaluation_id
  JOIN jobsets j ON j.id = e.jobset_id
  WHERE b.id = ANY(:active_build_ids)
    AND j.project_id = :project_id
    AND b.kind = 'effect'
    AND b.evaluation_id != :evaluation_id
) AS active;

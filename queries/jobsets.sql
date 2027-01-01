--: JobsetRow(branch?, branch_pattern?, tag_pattern?, last_checked_at?, systems?, build_timeout?)
--: ActiveJobsetRow(branch?, branch_pattern?, tag_pattern?, last_checked_at?, systems?)

--! create (branch?, branch_pattern?, tag_pattern?, systems?, build_timeout?) : JobsetRow
INSERT INTO jobsets (project_id, name, nix_expression, enabled, flake_mode, check_interval, trigger_mode, branch, branch_pattern, tag_pattern, scheduling_shares, state, keep_nr, systems, only_build_latest, path_filters, build_timeout)
VALUES (:project_id, :name, :nix_expression, :enabled, :flake_mode, :check_interval, :trigger_mode, :branch, :branch_pattern, :tag_pattern, :scheduling_shares, :state, :keep_nr, :systems, :only_build_latest, :path_filters, :build_timeout)
RETURNING *;

--! get : JobsetRow
SELECT * FROM jobsets WHERE id = :id;

--! list_for_project : JobsetRow
SELECT * FROM jobsets WHERE project_id = :project_id ORDER BY created_at DESC LIMIT :limit OFFSET :offset;

--! list_all_for_project : JobsetRow
SELECT * FROM jobsets WHERE project_id = :project_id ORDER BY created_at DESC;

--! count_for_project
SELECT COUNT(*) FROM jobsets WHERE project_id = :project_id;

--! count
SELECT COUNT(*) FROM jobsets;

--! update (branch?, branch_pattern?, tag_pattern?, systems?, build_timeout?) : JobsetRow
UPDATE jobsets
SET name = :name, nix_expression = :nix_expression, enabled = :enabled, flake_mode = :flake_mode, check_interval = :check_interval, trigger_mode = :trigger_mode, branch = :branch, branch_pattern = :branch_pattern, tag_pattern = :tag_pattern, scheduling_shares = :scheduling_shares, state = :state, keep_nr = :keep_nr, systems = :systems, only_build_latest = :only_build_latest, path_filters = :path_filters, build_timeout = :build_timeout
WHERE id = :id
RETURNING *;

--! delete
DELETE FROM jobsets WHERE id = :id;

--! delete_except
DELETE FROM jobsets
WHERE project_id = :project_id
  AND NOT (name = ANY(:names));

--! upsert (branch?, branch_pattern?, tag_pattern?, systems?, build_timeout?) : JobsetRow
INSERT INTO jobsets (project_id, name, nix_expression, enabled, flake_mode, check_interval, trigger_mode, branch, branch_pattern, tag_pattern, scheduling_shares, state, keep_nr, systems, only_build_latest, path_filters, build_timeout)
VALUES (:project_id, :name, :nix_expression, :enabled, :flake_mode, :check_interval, :trigger_mode, :branch, :branch_pattern, :tag_pattern, :scheduling_shares, :state, :keep_nr, :systems, :only_build_latest, :path_filters, :build_timeout)
ON CONFLICT (project_id, name) DO UPDATE
SET nix_expression = EXCLUDED.nix_expression, enabled = EXCLUDED.enabled, flake_mode = EXCLUDED.flake_mode, check_interval = EXCLUDED.check_interval, trigger_mode = EXCLUDED.trigger_mode, branch = EXCLUDED.branch, branch_pattern = EXCLUDED.branch_pattern, tag_pattern = EXCLUDED.tag_pattern, scheduling_shares = EXCLUDED.scheduling_shares, state = EXCLUDED.state, keep_nr = EXCLUDED.keep_nr, systems = EXCLUDED.systems, only_build_latest = EXCLUDED.only_build_latest, path_filters = EXCLUDED.path_filters, build_timeout = EXCLUDED.build_timeout
RETURNING *;

--! list_active : ActiveJobsetRow
SELECT * FROM active_jobsets;

--! lock_latest_policy
SELECT only_build_latest FROM jobsets WHERE id = :id FOR UPDATE;

--! mark_one_shot_complete
UPDATE jobsets SET enabled = false WHERE id = :id AND state = 'one_shot';

--! update_last_checked
UPDATE jobsets SET last_checked_at = NOW() WHERE id = :id;

--! try_claim_poll
UPDATE jobsets j
SET last_checked_at = NOW()
WHERE j.id = :id
  AND j.enabled = true
  AND j.state IN ('enabled', 'one_shot', 'one_at_a_time')
  AND (
    j.last_checked_at IS NULL
    OR j.last_checked_at < NOW() - make_interval(secs => GREATEST(j.check_interval, 1))
  )
  AND (
    j.trigger_mode <> 'interval'
    OR NOT EXISTS (
      SELECT 1
      FROM evaluations e
      LEFT JOIN builds b ON b.evaluation_id = e.id
      WHERE e.jobset_id = j.id
        AND (e.status IN ('pending', 'running') OR b.status IN ('pending', 'running'))
    )
  );

--! has_running_builds
SELECT COUNT(*) FROM builds b JOIN evaluations e ON b.evaluation_id = e.id WHERE e.jobset_id = :jobset_id AND b.status = 'running';

--! has_unfinished_work
SELECT COUNT(*) FROM evaluations e LEFT JOIN builds b ON b.evaluation_id = e.id WHERE e.jobset_id = :jobset_id AND (e.status IN ('pending', 'running') OR b.status IN ('pending', 'running'));

--! list_due_for_eval : ActiveJobsetRow
SELECT * FROM active_jobsets WHERE last_checked_at IS NULL OR last_checked_at < NOW() - (check_interval || ' seconds')::interval ORDER BY last_checked_at NULLS FIRST LIMIT :limit;

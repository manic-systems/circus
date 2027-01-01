ALTER TABLE builds
ADD COLUMN IF NOT EXISTS created_notified_at TIMESTAMPTZ DEFAULT NOW();

ALTER TABLE builds
ALTER COLUMN created_notified_at
DROP DEFAULT;

CREATE INDEX IF NOT EXISTS idx_builds_unnotified_created ON builds (created_at, id)
WHERE
  created_notified_at IS NULL
  AND NOT is_aggregate;

CREATE TRIGGER trg_builds_adopted_notify
AFTER
UPDATE ON builds FOR EACH ROW WHEN (
  OLD.job_name IS DISTINCT FROM NEW.job_name
  AND NEW.created_notified_at IS NULL
)
EXECUTE FUNCTION notify_builds_changed ();

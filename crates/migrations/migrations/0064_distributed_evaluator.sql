ALTER TABLE evaluations
ADD COLUMN IF NOT EXISTS claim_token UUID;

ALTER TABLE evaluations
ADD COLUMN IF NOT EXISTS claimed_by TEXT;

ALTER TABLE evaluations
ADD COLUMN IF NOT EXISTS lease_expires_at TIMESTAMPTZ;

CREATE INDEX IF NOT EXISTS idx_evaluations_running_lease ON evaluations (lease_expires_at)
WHERE
  status = 'running';

CREATE TRIGGER trg_evaluations_pending_notify
AFTER
UPDATE ON evaluations FOR EACH ROW WHEN (
  OLD.status IS DISTINCT FROM NEW.status
  AND NEW.status = 'pending'
)
EXECUTE FUNCTION notify_evaluations_changed ();

ALTER TABLE projects
ADD COLUMN IF NOT EXISTS last_discovered_at TIMESTAMPTZ;

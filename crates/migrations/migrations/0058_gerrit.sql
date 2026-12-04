ALTER TABLE webhook_configs
DROP CONSTRAINT IF EXISTS webhook_configs_forge_type_check;

ALTER TABLE webhook_configs
ADD CONSTRAINT webhook_configs_forge_type_check CHECK (
  forge_type IN ('github', 'gitea', 'forgejo', 'gitlab', 'gerrit')
);

ALTER TABLE notification_configs
DROP CONSTRAINT IF EXISTS notification_configs_notification_type_check;

ALTER TABLE notification_configs
ADD CONSTRAINT notification_configs_notification_type_check CHECK (
  notification_type IN (
    'github_status',
    'gitea_status',
    'forgejo_status',
    'gitlab_status',
    'webhook',
    'email',
    'slack',
    'gerrit_review'
  )
);

-- Every review is a permanent entry in the change log, so a row is claimed
-- before posting and the same verdict is never posted twice for one patchset.
CREATE TABLE gerrit_reviews (
  project_id UUID NOT NULL REFERENCES projects (id) ON DELETE CASCADE,
  change_ref TEXT NOT NULL,
  verified SMALLINT NOT NULL CHECK (verified IN (-1, 1)),
  posted_at TIMESTAMP WITH TIME ZONE,
  error TEXT,
  created_at TIMESTAMP WITH TIME ZONE NOT NULL DEFAULT NOW(),
  PRIMARY KEY (project_id, change_ref, verified)
);

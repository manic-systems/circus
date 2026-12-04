ALTER TABLE webhook_configs
DROP CONSTRAINT IF EXISTS webhook_configs_forge_type_check;

ALTER TABLE webhook_configs
ADD CONSTRAINT webhook_configs_forge_type_check CHECK (
  forge_type IN ('github', 'gitea', 'forgejo', 'gitlab', 'brewery', 'gerrit')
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
    'brewery_check',
    'gerrit_review'
  )
);

ALTER TABLE notification_tasks
DROP CONSTRAINT IF EXISTS notification_tasks_notification_type_check;

ALTER TABLE notification_tasks
ADD CONSTRAINT notification_tasks_notification_type_check CHECK (
  notification_type IN (
    'webhook',
    'github_status',
    'gitea_status',
    'forgejo_status',
    'gitlab_status',
    'email',
    'slack',
    'brewery_check',
    'gerrit_review'
  )
);

ALTER TABLE builds ADD COLUMN attempt INTEGER NOT NULL DEFAULT 0;

ALTER TABLE evaluation_source_heads ADD COLUMN revision BIGINT;

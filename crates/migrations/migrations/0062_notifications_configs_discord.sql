-- Align the notification_type CHECKs with the channel kinds the application
-- supports. Both constraints omitted 'discord' even though the dashboard and
-- declarative config offer it, so a Discord notification could not be persisted.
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
    'discord',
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
    'discord',
    'gerrit_review'
  )
);

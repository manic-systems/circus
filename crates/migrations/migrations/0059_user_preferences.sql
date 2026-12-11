CREATE TABLE IF NOT EXISTS user_preferences (
  user_id UUID PRIMARY KEY REFERENCES users (id) ON DELETE CASCADE,
  time_zone TEXT,
  clock TEXT NOT NULL DEFAULT 'auto' CHECK (clock IN ('auto', '12h', '24h'))
);

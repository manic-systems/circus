--! get_time : (time_zone?)
SELECT time_zone, clock FROM user_preferences WHERE user_id = :user_id;

--! set_time (time_zone?)
INSERT INTO user_preferences (user_id, time_zone, clock)
VALUES (:user_id, :time_zone, :clock)
ON CONFLICT (user_id) DO UPDATE SET time_zone = EXCLUDED.time_zone, clock = EXCLUDED.clock;

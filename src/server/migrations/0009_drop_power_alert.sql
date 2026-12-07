-- Under-voltage is no longer a Discord alert (still shown on /admin/system/);
-- close an alert that was open for it.
DELETE FROM server_alert WHERE key = 'power';

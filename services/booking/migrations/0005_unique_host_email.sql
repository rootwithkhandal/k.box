-- Prevent unverified duplicate host rows from shadowing recovery lookups (lower(email)).
CREATE UNIQUE INDEX IF NOT EXISTS hosts_email_unique ON hosts (lower(email));

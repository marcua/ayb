-- created_at is set by application code when creating entities and
-- databases. It's nullable because we don't know when rows that predate
-- this migration were created.
ALTER TABLE entity ADD COLUMN created_at TIMESTAMP;
ALTER TABLE database ADD COLUMN created_at TIMESTAMP;

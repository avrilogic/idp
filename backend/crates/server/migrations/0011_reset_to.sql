-- Which address of the account stays when a planned reset is done: a thief may
-- have added others.
ALTER TABLE accounts ADD COLUMN reset_to uuid;

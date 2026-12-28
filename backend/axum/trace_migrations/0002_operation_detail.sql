-- What an operation said when it ended, such as the files copied or the reason of a failure.
ALTER TABLE operations ADD COLUMN detail TEXT NOT NULL DEFAULT '';

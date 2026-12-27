-- A link made on the machine that signs an administrator in (FR-074). It is
-- kept like one that is sent by mail.
ALTER TABLE mail_codes
    DROP CONSTRAINT mail_codes_purpose_check,
    ADD CONSTRAINT mail_codes_purpose_check
        CHECK (purpose IN ('join', 'address', 'recovery', 'emergency'));

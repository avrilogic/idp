-- idp's own CA for the internal address (inside.rs). Services get the
-- certificate by hand; the key is sealed.
ALTER TABLE installation
    ADD COLUMN ca_cert text,
    ADD COLUMN ca_key  bytea,
    ADD CHECK ((ca_cert IS NULL) = (ca_key IS NULL));

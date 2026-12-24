-- What an approval of a plugin's connection was given for, beside the address and the key
-- (RC-130-30): `signed_slots`, a JSON array of the slots the plugin's `sign` named when the person
-- approved it. The values of those slots are used for the host's signature alone, and the approval
-- counts only for a version of the plugin that leaves it at that.
--
-- NULL: not approved, or approved before this column was there. For the latter the next start
-- writes down what the version that ran until then signs with, so no approval is lost.
ALTER TABLE plugin_connections ADD COLUMN signed_slots TEXT
    CHECK (signed_slots IS NULL OR (json_valid(signed_slots) AND length(signed_slots) <= 4096));

-- The address an inventory sync holds back (RC-130-84): a sync that runs without the person takes
-- over a host's name and folder, and keeps the address and the port of a connection that holds a
-- stored secret or is a jump host on the way to one. What the inventory names instead stands here
-- until the person takes it over.
--
-- `inventory_held_host` and `inventory_held_port` are that address, `inventory_held_since` when a
-- sync first named it; all three NULL when nothing is held. At most one per connection. The next
-- sync that names the stored address again clears it. The trigger clears it whenever the
-- connection's own address changes (the person's change, or the address taken over), when the
-- connection no longer belongs to the source (the source was deleted), and when the host left the
-- inventory.
ALTER TABLE connections ADD COLUMN inventory_held_host TEXT
    CHECK (inventory_held_host IS NULL OR length(inventory_held_host) > 0);
ALTER TABLE connections ADD COLUMN inventory_held_port INTEGER
    CHECK ((inventory_held_port IS NULL) = (inventory_held_host IS NULL)
           AND (inventory_held_port IS NULL OR inventory_held_port BETWEEN 1 AND 65535));
ALTER TABLE connections ADD COLUMN inventory_held_since TEXT
    CHECK ((inventory_held_since IS NULL) = (inventory_held_host IS NULL));

CREATE TRIGGER connections_held_address_done
AFTER UPDATE OF host, port, import_source, import_key, inventory_missing_since ON connections
WHEN NEW.inventory_held_host IS NOT NULL
     AND (NEW.host IS NOT OLD.host
          OR NEW.port IS NOT OLD.port
          OR NEW.import_source IS NOT OLD.import_source
          OR NEW.import_key IS NOT OLD.import_key
          OR NEW.inventory_missing_since IS NOT NULL)
BEGIN
    UPDATE connections
       SET inventory_held_host = NULL, inventory_held_port = NULL, inventory_held_since = NULL
     WHERE id = NEW.id;
END;

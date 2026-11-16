-- Bots M009: a wake lease that a long run extends and a stale owner cannot
-- settle (ADR-0019).
--
-- Invariants encoded here:
--   * `lease_token` fences every settle: only the claim that holds the current
--     token can finish the wake, so a run that lost its lease is recorded as a
--     stale settle and changes nothing;
--   * `heartbeat_at_ms` is the newest proof of life from the run that holds the
--     lease. The watchdog reclaims a `running` wake whose heartbeat is older
--     than the lease TTL, so a stalled run is reclaimed and a live one is kept;
--   * the index answers the watchdog's "expired lease" scan without reading
--     every wake row;
--   * the upgrade is additive and never fails an in-flight wake: claimed and
--     running rows get their heartbeat seeded from the start they already
--     recorded, so the first watchdog pass after the upgrade does not treat a
--     live wake as expired.
--
-- A claimed wake has no `started_at_ms` yet; its heartbeat stays NULL and the
-- watchdog falls back to `claimed_at_ms` for that row until `start_bot_wake`
-- records the start.
ALTER TABLE bot_wakes ADD COLUMN heartbeat_at_ms INTEGER;
ALTER TABLE bot_wakes ADD COLUMN lease_token INTEGER NOT NULL DEFAULT 0
    CHECK(lease_token >= 0);
CREATE INDEX bot_wakes_lease ON bot_wakes(state, heartbeat_at_ms);
UPDATE bot_wakes SET heartbeat_at_ms=started_at_ms
    WHERE state IN ('claimed','running') AND started_at_ms IS NOT NULL;

PRAGMA user_version=31;

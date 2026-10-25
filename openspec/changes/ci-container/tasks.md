# Tasks
- [ ] 1. Decisions from the user: how the container takes the docker-host lock (design 3), the CI host's ssh user and whether the new key may be authorised on Node3 (design 4)
- [ ] 2. `ci/container/Dockerfile`, `docker-compose.yml`, entrypoint loop; `ci/test_container.sh` (config checks, forced-command key, loop timing with a fake runner)
- [ ] 3. `ci/install.sh --container` (builds the image, creates the key and the authorized_keys line, writes the compose env); old mode unchanged
- [ ] 4. Rehearsal on Node2 with a scratch tree: smoke ticket, the real `ven-unit-test` service through the container, lock contention with a session
- [ ] 5. Documentation: `ci/README.md`, "CI on Node3" in `docs/guidelines/TESTING.md`; journal and key learnings
- [ ] 6. Hand the branch over (it reaches `main` only through the CI), then the cutover on Node3 at an idle moment and a month of rollback readiness

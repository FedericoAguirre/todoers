# Run Redis Locally in Docker for Development

As a developer working on the Todos app, I want development to use a local Redis running in Docker instead of the remote Redis on the Raspberry Pi (192.168.100.254), so that I can develop and test offline, stop depending on the Pi being reachable, and keep development data separate from the data on the Pi.

Estimated Development Time: 60 minutes (15 Docker setup + 15 verification + 15 tests + 15 documentation).

Acceptance Criteria
- A single command (docker compose up -d redis) starts a local Redis ready for development, with no manual installation or configuration.
- The app connects to the local Redis with REDIS_URL pointing at localhost:6379 and REDIS_DB=1, and all existing behavior is unchanged (same commands, same results, same ordering).
- Development data persists across container restarts through a named Docker volume, matching the way data persists on the Pi.
- The existing test suite stays green, including the tests that run against a real Redis instance.
- The Raspberry Pi deployment is untouched: it keeps its own local Redis 6.2.6 on Database 0, and nothing in the Pi workflow changes.
- No repository code changes: switching between the local Docker Redis and the Pi Redis is done only through the REDIS_URL and REDIS_DB environment variables.
- The development setup is documented in the README and the AGENTS.md (command to start/stop Redis, connection values, and how to reset the local data).

Architectural Notes
- Add a docker-compose.yml at the repository root with a single redis service: pin the image tag explicitly (redis:6.2-alpine, the same major version as the Pi's Redis 6.2.6, so behavior does not drift between development and the Pi), map the port only on localhost (127.0.0.1:6379:6379), and attach a named volume for the data directory.
- Bind the port to localhost only: this Redis is unauthenticated by design, so it must never be exposed on the local network (no 0.0.0.0 binding).
- The environment-variable configuration decided earlier (REDIS_URL / REDIS_DB: Database 1 in development, Database 0 on the Raspberry Pi) is what makes this switch possible with zero code changes; this story only changes where the development Redis runs, not how it is configured.
- Docker is a development-only dependency: it is not part of the deployed artifact and it does not run on the Raspberry Pi in this story. The Pi keeps its system Redis.
- The image must run on the development machine (MacBook Pro M3, Apple Silicon): use the official multi-arch redis image so the same tag works on arm64 and x86_64.
- Provide a documented way to reset local development data (docker compose down -v for the redis service) and warn that it deletes all local TODOs and categories.
- Out of scope: changing the CI pipeline, Dockerizing the app itself, Redis Sentinel or Cluster, authentication for Redis, and any change to the repository traits or the MemoryTodoRepository.

# The UI unit tier of the CI quick tier (ci/runner.sh, suite `ui`; R-126): eslint, tsc and vitest
# for both UIs, the checks a developer runs with `npm run lint`, `tsc --noEmit` and `npm test`.
# Building the image IS the test run: a failing check fails the build, and `docker build
# --progress=plain` puts every line in the ticket's quick.log. The build context is the repo root,
# for the same reason as VEN/ui/Dockerfile's: both UIs are workspaces of the root npm workspace and
# import the shared source at lab-ui/.
FROM node:24-alpine
WORKDIR /repo

# Manifests first, so a source-only change reuses the install layer.
COPY package.json package-lock.json ./
COPY VEN/ui/package.json VEN/ui/
COPY VTN/ui/package.json VTN/ui/
RUN --mount=type=cache,id=npm-cache,target=/root/.npm npm ci --prefer-offline --no-audit --no-fund

COPY lab-ui/ lab-ui/
COPY VEN/ui/ VEN/ui/
COPY VTN/ui/ VTN/ui/

# --testTimeout: vitest's default 5 s per test is a laptop's budget. On the CI hosts (Raspberry Pis)
# the render-heavy page tests take longer: with 5 s fifteen of them timed out on Node2 (no assertion
# failed). 30 s still fails a genuinely hung test.
RUN set -e; for ui in VEN/ui VTN/ui; do \
        echo "== $ui: eslint"; (cd "$ui" && npx eslint src); \
        echo "== $ui: tsc";    (cd "$ui" && npx tsc --noEmit); \
        echo "== $ui: vitest"; (cd "$ui" && npx vitest run --testTimeout=30000); \
    done

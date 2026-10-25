# The tools of the CI runner and the web board. No runner code and no key: the scripts are the host's
# /srv/ci/bin/ci (installed by ci/install.sh), the keys are in the mounted /srv/ci/ssh.
# Build context: the repository root (see docker-compose.yml).
FROM docker:27-cli AS docker-cli

FROM python:3.12-slim-bookworm
ARG CI_UID=1000
ARG CI_GID=1000

# bash, git and ssh for the runner; flock (util-linux), free (procps), hostname, diff and awk for its scripts.
RUN apt-get update \
    && apt-get install -y --no-install-recommends \
        bash git openssh-client util-linux procps hostname diffutils gawk ca-certificates tzdata \
    && rm -rf /var/lib/apt/lists/*

# The Docker client and the Compose plugin only: the daemon is the host's, reached over ssh.
COPY --from=docker-cli /usr/local/bin/docker /usr/local/bin/docker
COPY --from=docker-cli /usr/local/libexec/docker/cli-plugins/docker-compose /usr/local/libexec/docker/cli-plugins/docker-compose

# The step-definition audit dry-runs behave: the same packages as the venv that install.sh builds.
COPY tests/requirements.txt tests/requirements-browser.txt /tmp/req/
RUN pip install --no-cache-dir -r /tmp/req/requirements.txt && rm -rf /tmp/req

# The user matches the host user that owns /srv/ci and the checkout (bind mounts keep ownership).
RUN groupadd -g "$CI_GID" ci && useradd -m -u "$CI_UID" -g "$CI_GID" -s /bin/bash ci

COPY ci/container/entrypoint.sh /usr/local/bin/ci-entrypoint
USER ci
WORKDIR /srv/ci
ENTRYPOINT ["/usr/local/bin/ci-entrypoint"]

# SSH Git server that stands in for GitHub in the export tests. The tests create the repositories
# and `authorized_keys` in the /srv/git volume.
FROM debian:trixie-slim

RUN apt-get update && \
    apt-get install -y --no-install-recommends git openssh-server && \
    rm -rf /var/lib/apt/lists/* && \
    mkdir -p /run/sshd /srv/git && \
    useradd --create-home --shell /usr/bin/git-shell git && \
    usermod --password '*' git && \
    git config --system safe.directory '*'

EXPOSE 22

# StrictModes is off because the test runner, not the git user, owns authorized_keys
CMD ["/usr/sbin/sshd", "-D", "-e", "-o", "StrictModes=no", "-o", "PasswordAuthentication=no", "-o", "AuthorizedKeysFile=/srv/git/authorized_keys"]

#!/bin/sh
# Starts coturn with secrets taken from the environment. The secret is written to a private
# config file rather than passed on the command line (where it would show up in `ps`).
set -eu

if [ -z "${TURN_SHARED_SECRET:-}" ]; then
  echo "TURN_SHARED_SECRET is required" >&2
  exit 1
fi

umask 077
config=/tmp/turnserver.conf
cp /etc/coturn/turnserver.base.conf "$config"
printf 'static-auth-secret=%s\n' "$TURN_SHARED_SECRET" >> "$config"
printf 'realm=%s\n' "${TURN_REALM:-together}" >> "$config"
if [ -n "${TURN_EXTERNAL_IP:-}" ]; then
  printf 'external-ip=%s\n' "$TURN_EXTERNAL_IP" >> "$config"
fi

exec turnserver -c "$config"

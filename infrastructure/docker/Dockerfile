# syntax=docker/dockerfile:1.7
# Together: the web app and the signaling server in one image, served on one port.
# Build from the repository root:
#   docker build -f infrastructure/docker/Dockerfile -t together .
#
# The web app listens on PORT (default 3000) and proxies `/socket.io` to the signaling server,
# which only listens on 127.0.0.1:4000 inside the container. Configuration is read at runtime
# (PUBLIC_WEB_URL, SESSION_SECRET, ...), so the same image works in every environment.
ARG NODE_IMAGE=node:22-alpine

FROM ${NODE_IMAGE} AS build
WORKDIR /repo
RUN corepack enable
# Workspace manifests first, for a cached dependency layer.
COPY package.json pnpm-lock.yaml pnpm-workspace.yaml ./
COPY apps/server/package.json apps/server/
COPY apps/web/package.json apps/web/
COPY apps/extension/package.json apps/extension/
COPY packages/shared/package.json packages/shared/
COPY packages/socket-client/package.json packages/socket-client/
COPY packages/ui/package.json packages/ui/
COPY packages/webrtc/package.json packages/webrtc/
RUN pnpm install --frozen-lockfile --filter "@together/server..." --filter "@together/web..."
COPY tsconfig.base.json ./
COPY packages packages
COPY apps/server apps/server
# A self-contained bundle (dist/index.js): the runtime image needs no node_modules for it.
RUN pnpm --filter @together/server build
COPY apps/web apps/web
ENV NEXT_TELEMETRY_DISABLED=1
RUN pnpm --filter @together/web build

FROM ${NODE_IMAGE} AS runtime
WORKDIR /app
ENV NODE_ENV=production \
    NEXT_TELEMETRY_DISABLED=1 \
    PORT=3000
# Next.js standalone server, its static assets and public files.
COPY --from=build --chown=node:node /repo/apps/web/.next/standalone ./
COPY --from=build --chown=node:node /repo/apps/web/.next/static ./apps/web/.next/static
COPY --from=build --chown=node:node /repo/apps/web/public ./apps/web/public
# Signaling server bundle; its package.json marks the bundle as an ES module.
COPY --from=build /repo/apps/server/dist ./signaling
COPY --from=build /repo/apps/server/package.json ./signaling/package.json
COPY infrastructure/docker/start.mjs ./start.mjs
USER node
EXPOSE 3000
HEALTHCHECK --interval=15s --timeout=3s --start-period=20s \
  CMD wget -qO- http://127.0.0.1:4000/health >/dev/null \
   && wget -qO- "http://127.0.0.1:${PORT:-3000}/robots.txt" >/dev/null || exit 1
CMD ["node", "start.mjs"]

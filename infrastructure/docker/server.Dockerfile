# syntax=docker/dockerfile:1.7
# Together signaling server. Build from the repository root:
#   docker build -f infrastructure/docker/server.Dockerfile -t together-server .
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
RUN pnpm install --frozen-lockfile --filter "@together/server..."
COPY tsconfig.base.json ./
COPY packages/shared packages/shared
COPY packages/socket-client packages/socket-client
COPY apps/server apps/server
# Produces a self-contained bundle (dist/index.js): the runtime image needs no node_modules.
RUN pnpm --filter @together/server build

FROM ${NODE_IMAGE} AS runtime
WORKDIR /app
ENV NODE_ENV=production \
    SERVER_HOST=0.0.0.0 \
    SERVER_PORT=4000
COPY --from=build --chown=node:node /repo/apps/server/dist ./dist
USER node
EXPOSE 4000
HEALTHCHECK --interval=15s --timeout=3s --start-period=10s CMD wget -qO- http://127.0.0.1:4000/health >/dev/null || exit 1
CMD ["node", "--enable-source-maps", "dist/index.js"]

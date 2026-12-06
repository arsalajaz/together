# syntax=docker/dockerfile:1.7
# Together web app (Next.js standalone output). Build from the repository root:
#   docker build -f infrastructure/docker/web.Dockerfile -t together-web .
# Configuration (PUBLIC_WEB_URL, PUBLIC_SOCKET_URL) is read at runtime, not baked into the image.
ARG NODE_IMAGE=node:22-alpine

FROM ${NODE_IMAGE} AS build
WORKDIR /repo
RUN corepack enable
COPY package.json pnpm-lock.yaml pnpm-workspace.yaml ./
COPY apps/server/package.json apps/server/
COPY apps/web/package.json apps/web/
COPY apps/extension/package.json apps/extension/
COPY packages/shared/package.json packages/shared/
COPY packages/socket-client/package.json packages/socket-client/
COPY packages/ui/package.json packages/ui/
COPY packages/webrtc/package.json packages/webrtc/
RUN pnpm install --frozen-lockfile --filter "@together/web..."
COPY tsconfig.base.json eslint.config.mjs ./
COPY packages packages
COPY apps/web apps/web
ENV NEXT_TELEMETRY_DISABLED=1
RUN pnpm --filter @together/web build

FROM ${NODE_IMAGE} AS runtime
WORKDIR /app
ENV NODE_ENV=production \
    NEXT_TELEMETRY_DISABLED=1 \
    HOSTNAME=0.0.0.0 \
    PORT=3000
COPY --from=build --chown=node:node /repo/apps/web/.next/standalone ./
COPY --from=build --chown=node:node /repo/apps/web/.next/static ./apps/web/.next/static
COPY --from=build --chown=node:node /repo/apps/web/public ./apps/web/public
USER node
EXPOSE 3000
HEALTHCHECK --interval=15s --timeout=3s --start-period=15s CMD wget -qO- http://127.0.0.1:3000/robots.txt >/dev/null || exit 1
CMD ["node", "apps/web/server.js"]

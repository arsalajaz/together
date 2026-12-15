import { buildApp } from "./app";
import { loadConfig } from "./config/env";

async function main(): Promise<void> {
  const config = loadConfig();
  const app = await buildApp({ config, prettyLogs: config.env === "development" });
  const log = app.fastify.log;

  if (config.session.ephemeralSecret) {
    log.warn(
      "SESSION_SECRET is not set; using a random secret. Sessions will not survive a restart.",
    );
  }
  if (config.ice.turnUrls.length === 0) {
    log.warn("TURN is not configured; peers behind restrictive NATs may fail to connect.");
  }
  if (config.livekit) {
    log.info(
      { e2ee: config.livekit.e2ee },
      "LiveKit is configured; calls of three or more people use it",
    );
  } else {
    log.info("LiveKit is not configured; every call stays peer to peer");
  }

  let shuttingDown = false;
  const shutdown = async (signal: string) => {
    if (shuttingDown) return;
    shuttingDown = true;
    log.info({ signal }, "shutting down");
    const force = setTimeout(() => process.exit(1), 10_000);
    force.unref();
    try {
      await app.close();
      process.exit(0);
    } catch (error) {
      log.error({ err: error }, "error during shutdown");
      process.exit(1);
    }
  };
  process.on("SIGTERM", () => void shutdown("SIGTERM"));
  process.on("SIGINT", () => void shutdown("SIGINT"));

  await app.listen();
  log.info(
    { origins: config.allowedOrigins, maxParticipants: config.rooms.defaultMaxParticipants },
    "Vibe server ready",
  );
}

main().catch((error: unknown) => {
  console.error(error instanceof Error ? error.message : error);
  process.exit(1);
});

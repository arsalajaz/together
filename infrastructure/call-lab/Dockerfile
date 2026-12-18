FROM node:22-bookworm-slim
WORKDIR /lab
RUN apt-get update && apt-get install -y --no-install-recommends \
    ca-certificates chromium iproute2 espeak-ng ffmpeg fonts-liberation \
    && rm -rf /var/lib/apt/lists/*
RUN npm install --no-audit --no-fund --ignore-scripts playwright-core@1.65.2
# Deterministic motion and speech. Chromium loops both fixtures.
RUN ffmpeg -loglevel error -f lavfi -i testsrc2=size=1280x720:rate=30 -t 4 -pix_fmt yuv420p camera.y4m \
    && espeak-ng -s 155 -w voice.wav 'Can you hear me clearly? The trees are moving in the wind. We should meet on Friday morning at the train station. One, two, three, four, five.' \
    && ffmpeg -loglevel error -i voice.wav -ar 48000 speech.wav
USER node

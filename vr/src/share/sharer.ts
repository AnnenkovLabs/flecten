import { openSignal, type Signal, type SignalMessage } from "./signal";

export type Hint = "detail" | "motion";

export interface Sharer {
  share(stream: MediaStream, hint: Hint): void;
  stop(): void;
  setHint(hint: Hint): void;
}

/** The computer's side: offers the captured window to the headset whenever one is there. */
export function createSharer(
  state: (state: "waiting" | "live" | "unreachable") => void,
  connect = openSignal,
): Sharer {
  let stream: MediaStream | undefined;
  let hint: Hint = "detail";
  let peer: RTCPeerConnection | undefined;
  let waiting: RTCIceCandidateInit[] = [];

  async function tune(): Promise<void> {
    for (const sender of peer?.getSenders() ?? []) {
      if (sender.track?.kind !== "video") continue;
      sender.track.contentHint = hint;
      const parameters = sender.getParameters();
      parameters.degradationPreference =
        hint === "motion" ? "maintain-framerate" : "maintain-resolution";
      for (const encoding of parameters.encodings) encoding.maxBitrate = 16_000_000;
      await sender.setParameters(parameters).catch(() => {});
    }
  }

  async function offer(): Promise<void> {
    if (!stream) return;
    peer?.close();
    const next = new RTCPeerConnection({ iceServers: [] });
    peer = next;
    waiting = [];
    for (const track of stream.getTracks()) next.addTrack(track, stream);
    next.onicecandidate = (event) => {
      if (event.candidate)
        signal.send({
          type: "candidate",
          candidate: { ...event.candidate.toJSON(), candidate: event.candidate.candidate },
        });
    };
    next.onconnectionstatechange = () => {
      if (next.connectionState === "connected") state("live");
      if (next.connectionState === "failed") state("unreachable");
      if (next.connectionState === "disconnected" || next.connectionState === "closed")
        state("waiting");
    };
    await next.setLocalDescription();
    await tune();
    signal.send({ type: "offer", sdp: next.localDescription!.sdp });
  }

  const signal: Signal = connect((message: SignalMessage) => {
    if (message.type === "hello" && message.role === "viewer")
      void offer().catch(() => state("unreachable"));
    if (message.type === "answer" && peer)
      void peer
        .setRemoteDescription({ type: "answer", sdp: message.sdp })
        .then(async () => {
          for (const candidate of waiting.splice(0)) await peer!.addIceCandidate(candidate);
        })
        .catch(() => state("unreachable"));
    if (message.type === "candidate") {
      const candidate = message.candidate as RTCIceCandidateInit;
      if (peer?.remoteDescription) void peer.addIceCandidate(candidate).catch(() => {});
      else waiting.push(candidate);
    }
  });

  return {
    share(next, nextHint) {
      stream = next;
      hint = nextHint;
      state("waiting");
      void offer().catch(() => state("unreachable"));
    },
    stop() {
      for (const track of stream?.getTracks() ?? []) track.stop();
      stream = undefined;
      peer?.close();
      peer = undefined;
      signal.send({ type: "stop" });
    },
    setHint(next) {
      hint = next;
      void tune();
    },
  };
}

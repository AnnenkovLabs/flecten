import { openSignal, type Signal, type SignalMessage } from "./signal";

/** The headset's side: asks for the shared window and receives it. No outside server is contacted. */
export function createViewer(
  show: (stream: MediaStream | undefined) => void,
  unreachable: () => void,
  connect = openSignal,
): { close(): void } {
  let peer: RTCPeerConnection | undefined;
  let waiting: RTCIceCandidateInit[] = [];

  function drop(): void {
    peer?.close();
    peer = undefined;
    waiting = [];
    show(undefined);
  }

  async function answer(sdp: string): Promise<void> {
    peer?.close();
    const next = new RTCPeerConnection({ iceServers: [] });
    peer = next;
    next.onicecandidate = (event) => {
      if (event.candidate)
        signal.send({
          type: "candidate",
          candidate: { ...event.candidate.toJSON(), candidate: event.candidate.candidate },
        });
    };
    next.ontrack = (event) => show(event.streams[0]);
    next.onconnectionstatechange = () => {
      if (next.connectionState === "failed") unreachable();
    };
    await next.setRemoteDescription({ type: "offer", sdp });
    for (const candidate of waiting.splice(0)) await next.addIceCandidate(candidate);
    await next.setLocalDescription();
    signal.send({ type: "answer", sdp: next.localDescription!.sdp });
  }

  const signal: Signal = connect((message: SignalMessage) => {
    if (message.type === "peers" && message.count > 1)
      signal.send({ type: "hello", role: "viewer" });
    if (message.type === "offer") void answer(message.sdp).catch(unreachable);
    if (message.type === "stop") drop();
    if (message.type === "candidate") {
      const candidate = message.candidate as RTCIceCandidateInit;
      if (peer?.remoteDescription) void peer.addIceCandidate(candidate).catch(() => {});
      else waiting.push(candidate);
    }
  });
  return {
    close() {
      drop();
      signal.close();
    },
  };
}

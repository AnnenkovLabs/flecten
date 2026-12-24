// Runs in the page's own world, before its scripts: passkey requests go to Flecten's vault.
(name) => {
  const container = globalThis.CredentialsContainer?.prototype;
  const Credential = globalThis.PublicKeyCredential;
  // Without them the page is not a secure context and has no passkeys anyway.
  if (!container || !Credential) return;

  const waiting = new Map();
  globalThis.addEventListener(`${name}:answer`, ({ detail }) => {
    const answer = JSON.parse(detail);
    waiting.get(answer.id)?.(answer);
    waiting.delete(answer.id);
  });
  const send = (message) =>
    new Promise((resolve) => {
      if (message.id) waiting.set(message.id, resolve);
      globalThis.dispatchEvent(new CustomEvent(`${name}:ask`, { detail: JSON.stringify(message) }));
    });

  const toText = (buffer) => {
    const bytes = ArrayBuffer.isView(buffer)
      ? new Uint8Array(buffer.buffer, buffer.byteOffset, buffer.byteLength)
      : new Uint8Array(buffer);
    let text = "";
    for (const byte of bytes) text += String.fromCharCode(byte);
    return btoa(text).replaceAll("+", "-").replaceAll("/", "_").replaceAll("=", "");
  };
  const toBuffer = (text) =>
    Uint8Array.from(atob(text.replaceAll("-", "+").replaceAll("_", "/")), (char) =>
      char.charCodeAt(0),
    ).buffer;
  const ids = (list) => list?.map(({ id, type }) => ({ id: toText(id), type }));

  const serialize = (kind, options) =>
    kind === "create"
      ? {
          rp: { id: options.rp?.id, name: options.rp?.name },
          user: {
            id: toText(options.user.id),
            name: options.user.name,
            displayName: options.user.displayName,
          },
          challenge: toText(options.challenge),
          pubKeyCredParams: (options.pubKeyCredParams ?? []).map(({ type, alg }) => ({
            type,
            alg,
          })),
          excludeCredentials: ids(options.excludeCredentials),
        }
      : {
          rpId: options.rpId,
          challenge: toText(options.challenge),
          allowCredentials: ids(options.allowCredentials),
        };

  const fixed = (target, values) =>
    Object.defineProperties(
      target,
      Object.fromEntries(
        Object.entries(values).map(([name, value]) => [name, { value, enumerable: true }]),
      ),
    );

  const credential = (json) => {
    const from = json.response;
    const made = from.attestationObject !== undefined;
    const Response =
      globalThis[made ? "AuthenticatorAttestationResponse" : "AuthenticatorAssertionResponse"];
    const response = fixed(
      Object.create(Response.prototype),
      made
        ? {
            clientDataJSON: toBuffer(from.clientDataJSON),
            attestationObject: toBuffer(from.attestationObject),
            getTransports: () => [...from.transports],
            getAuthenticatorData: () => toBuffer(from.authenticatorData),
            getPublicKey: () => toBuffer(from.publicKey),
            getPublicKeyAlgorithm: () => from.publicKeyAlgorithm,
          }
        : {
            clientDataJSON: toBuffer(from.clientDataJSON),
            authenticatorData: toBuffer(from.authenticatorData),
            signature: toBuffer(from.signature),
            userHandle: from.userHandle ? toBuffer(from.userHandle) : null,
          },
    );
    return fixed(Object.create(Credential.prototype), {
      id: json.id,
      rawId: toBuffer(json.rawId),
      type: json.type,
      authenticatorAttachment: json.authenticatorAttachment,
      response,
      getClientExtensionResults: () => structuredClone(json.clientExtensionResults),
      toJSON: () => structuredClone(json),
    });
  };

  const ask = async (kind, request) => {
    const { signal, publicKey } = request;
    signal?.throwIfAborted();
    const conditional = request.mediation === "conditional";
    // A site may not make a passkey quietly beside another sign-in.
    if (conditional && kind === "create")
      throw new DOMException("The request was not allowed.", "NotAllowedError");
    const id = crypto.randomUUID();
    let abort;
    const aborted = new Promise((_, reject) => {
      abort = () => {
        send({ abort: id });
        reject(signal.reason);
      };
      signal?.addEventListener("abort", abort, { once: true });
    });
    try {
      const options = serialize(kind, publicKey);
      const answer = await Promise.race([send({ id, kind, conditional, options }), aborted]);
      if (answer.error) throw new DOMException("The request was not allowed.", answer.error);
      const json = answer.credential;
      if (kind === "create" && publicKey.extensions?.credProps)
        json.clientExtensionResults = { credProps: { rk: true } };
      return credential(json);
    } finally {
      signal?.removeEventListener("abort", abort);
    }
  };

  for (const kind of ["create", "get"]) {
    const own = container[kind];
    container[kind] = function (request) {
      return request?.publicKey ? ask(kind, request) : own.call(this, request);
    };
  }
  Credential.isUserVerifyingPlatformAuthenticatorAvailable = async () => true;
  Credential.isConditionalMediationAvailable = async () => true;
  const capabilities = Credential.getClientCapabilities;
  if (capabilities)
    Credential.getClientCapabilities = async () => ({
      ...(await capabilities.call(Credential)),
      conditionalGet: true,
      passkeyPlatformAuthenticator: true,
      userVerifyingPlatformAuthenticator: true,
    });
};

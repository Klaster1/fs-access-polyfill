import { once } from 'node:events';
import { connect, createServer, type Socket } from 'node:net';
import { setTimeout as sleep } from 'node:timers/promises';

export const freePort = async (): Promise<number> => {
  const server = createServer().listen(0, '127.0.0.1');
  await once(server, 'listening');
  const address = server.address();
  server.close();
  return typeof address === 'object' && address ? address.port : 0;
};

const connectTo = async (port: number): Promise<Socket> => {
  for (let attempt = 0; ; attempt++) {
    const socket = connect(port, '127.0.0.1');
    try {
      await once(socket, 'connect');
      return socket;
    } catch (error) {
      if (attempt === 50) throw error;
      await sleep(100);
    }
  }
};

/**
 * Installs an unsigned add-on through Firefox's remote debugging protocol, as `about:debugging` does. Playwright's
 * Firefox refuses unsigned add-ons in a profile, and Playwright has no call for this.
 */
export const installAddon = async (port: number, addonPath: string): Promise<void> => {
  const socket = await connectTo(port);
  let received = Buffer.alloc(0);

  // A packet is "<length in bytes>:<JSON>".
  const readPacket = async (): Promise<Record<string, unknown>> => {
    for (;;) {
      const colon = received.indexOf(':');
      const end = colon + 1 + Number(received.subarray(0, Math.max(colon, 0)));
      if (colon > 0 && received.length >= end) {
        const packet = JSON.parse(received.subarray(colon + 1, end).toString());
        received = received.subarray(end);
        return packet;
      }
      const [chunk] = (await once(socket, 'data')) as [Buffer];
      received = Buffer.concat([received, chunk]);
    }
  };
  const request = async (packet: { to: string; type: string; [field: string]: unknown }) => {
    const json = JSON.stringify(packet);
    socket.write(`${Buffer.byteLength(json)}:${json}`);
    for (;;) {
      const reply = await readPacket();
      if (reply.from !== packet.to || 'type' in reply) continue; // An event, not the reply.
      if (reply.error) throw new Error(`${reply.error}: ${reply.message}`);
      return reply;
    }
  };

  try {
    await readPacket(); // The greeting.
    const { addonsActor } = await request({ to: 'root', type: 'getRoot' });
    await request({ to: String(addonsActor), type: 'installTemporaryAddon', addonPath, openDevTools: false });
  } finally {
    socket.destroy();
  }
};

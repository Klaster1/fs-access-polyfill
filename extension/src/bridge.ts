import { type BackgroundRequest, CONNECT_EVENT, type PageRequest, READY_EVENT, type Reply } from './messages.ts';

// A page may ask for write access right after the user picked a file. The dialog can stay open for longer than
// the browser remembers the click that opened it, so the pick counts as a click too.
const GESTURE_MS = 5_000;
let pickedAt = -Infinity;

const hasGesture = () => navigator.userActivation.isActive || performance.now() - pickedAt < GESTURE_MS;

const forward = async ({ op, args }: PageRequest): Promise<Reply> => {
  const isPicker = op === 'pickOpen' || op === 'pickSave';
  const userGesture = isPicker ? navigator.userActivation.isActive : hasGesture();
  const request: BackgroundRequest = { op, args, userGesture };
  try {
    const reply: Reply = await browser.runtime.sendMessage(request);
    if (isPicker && 'ok' in reply) pickedAt = performance.now();
    return reply;
  } catch {
    // An update or a removal of the extension cuts off the scripts in open pages.
    return { error: { name: 'InvalidStateError', message: 'FS Access Polyfill was updated. Reload the page.' } };
  }
};

window.addEventListener(CONNECT_EVENT, (event) => {
  const port = (event as MessageEvent).ports[0];
  if (!port) return;
  port.onmessage = async ({ data }: MessageEvent<PageRequest & { id: number }>) => {
    port.postMessage({ id: data.id, reply: await forward(data) });
  };
});
window.dispatchEvent(new Event(READY_EVENT));

import { registerHost, unregisterHost } from './host.ts';

export default async () => {
  await registerHost();
  return unregisterHost;
};

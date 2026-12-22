// Programs in links. The program is in the part after `#`, which browsers never
// send to a server.

const PREFIX = '#program=';

export function programToLink(source) {
  const binary = Array.from(new TextEncoder().encode(source), (byte) => String.fromCharCode(byte)).join('');
  return PREFIX + btoa(binary).replaceAll('+', '-').replaceAll('/', '_').replaceAll('=', '');
}

/** The program in a link, or null when there is none that can be read. */
export function programFromLink(hash) {
  if (!hash.startsWith(PREFIX)) return null;
  try {
    const binary = atob(hash.slice(PREFIX.length).replaceAll('-', '+').replaceAll('_', '/'));
    return new TextDecoder('utf-8', { fatal: true }).decode(Uint8Array.from(binary, (c) => c.charCodeAt(0)));
  } catch {
    return null;
  }
}
